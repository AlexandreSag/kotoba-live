//! Private, short-lived llama.cpp server shared by Studio translation and Qwen3-ASR.

use crate::{audio::hidden_command, KotobaError, Result};
use serde_json::Value;
use std::{
    io::Read,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Translation,
    Asr,
}

pub(crate) struct Config<'a> {
    pub model: &'a Path,
    pub mmproj: Option<&'a Path>,
    pub device: &'a str,
    pub context: u32,
    pub threads: u32,
    pub flash_attention: bool,
    pub timeout: Duration,
    pub kind: Kind,
}

fn fail(kind: Kind, msg: impl ToString) -> KotobaError {
    match kind {
        Kind::Translation => KotobaError::Translation(format!("Studio: {}", msg.to_string())),
        Kind::Asr => KotobaError::Asr(format!("Qwen3-ASR: {}", msg.to_string())),
    }
}

pub(crate) fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(KotobaError::Cancelled)
    } else {
        Ok(())
    }
}

/// Validate a local GGUF file by extension, absolute path and magic header.
pub(crate) fn is_gguf(path: &Path) -> bool {
    let mut magic = [0; 4];
    path.is_absolute()
        && path.is_file()
        && path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("gguf"))
        && std::fs::File::open(path)
            .and_then(|mut file| file.read_exact(&mut magic))
            .is_ok()
        && &magic == b"GGUF"
}

pub(crate) struct Server {
    child: Child,
    agent: ureq::Agent,
    url: String,
    auth: String,
    kind: Kind,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    pub(crate) fn start(cfg: Config<'_>, cancel: &AtomicBool) -> Result<Self> {
        check(cancel)?;
        if !is_gguf(cfg.model) {
            return Err(fail(cfg.kind, "expected a local GGUF file"));
        }
        if let Some(mmproj) = cfg.mmproj {
            if !is_gguf(mmproj) {
                return Err(fail(cfg.kind, "expected a local GGUF mmproj file"));
            }
        }
        let exe = std::env::var_os("KOTOBA_LLAMA_SERVER")
            .map(PathBuf::from)
            .unwrap_or_else(|| "llama-server".into());
        let addr = TcpListener::bind("127.0.0.1:0")?.local_addr()?;
        let key = uuid::Uuid::new_v4().to_string();
        let mut cmd = hidden_command(&exe);
        cmd.arg("-m").arg(cfg.model);
        if let Some(mmproj) = cfg.mmproj {
            cmd.arg("--mmproj").arg(mmproj);
        }
        cmd.args([
            "--host",
            "127.0.0.1",
            "--port",
            &addr.port().to_string(),
            "--offline",
            "--no-webui",
            "--no-agent",
            "--reasoning",
            "off",
            "-c",
            &cfg.context.to_string(),
            "-np",
            "1",
            "--api-key",
            &key,
        ]);
        if cfg.flash_attention {
            cmd.args(["-fa", "on"]);
        }
        if cfg.threads > 0 {
            cmd.args(["-t", &cfg.threads.to_string()]);
        }
        match cfg.device {
            "cpu" => {
                cmd.args(["-ngl", "0"]);
            }
            "gpu" => {
                cmd.args(["-ngl", "all"]);
            }
            _ => {
                cmd.args(["--fit", "on"]);
            }
        }
        let child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| fail(cfg.kind, format!("llama-server: {e}")))?;
        let mut server = Self {
            child,
            url: format!("http://{addr}"),
            auth: format!("Bearer {key}"),
            agent: ureq::AgentBuilder::new()
                .try_proxy_from_env(false)
                .redirects(0)
                .timeout(cfg.timeout)
                .build(),
            kind: cfg.kind,
        };
        let start = Instant::now();
        loop {
            check(cancel)?;
            if let Some(status) = server.child.try_wait()? {
                return Err(fail(cfg.kind, format!("llama-server exited {status}")));
            }
            if server
                .agent
                .get(&format!("{}/health", server.url))
                .set("Authorization", &server.auth)
                .timeout(Duration::from_secs(1))
                .call()
                .is_ok()
            {
                return Ok(server);
            }
            if start.elapsed() > Duration::from_secs(120) {
                return Err(fail(cfg.kind, "model load timeout"));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    /// POST a JSON body and wait for the JSON reply, killing the server on cancellation.
    pub(crate) fn post(&mut self, path: &str, body: Value, cancel: &AtomicBool) -> Result<Value> {
        check(cancel)?;
        let req = self
            .agent
            .post(&format!("{}{}", self.url, path))
            .set("Authorization", &self.auth);
        let handle = thread::spawn(move || -> std::result::Result<Value, String> {
            req.send_json(body)
                .map_err(|e| e.to_string())?
                .into_json::<Value>()
                .map_err(|e| e.to_string())
        });
        while !handle.is_finished() {
            if cancel.load(Ordering::Relaxed) {
                let _ = self.child.kill();
                let _ = handle.join();
                return Err(KotobaError::Cancelled);
            }
            thread::sleep(Duration::from_millis(40));
        }
        let kind = self.kind;
        handle
            .join()
            .map_err(|_| fail(kind, "inference thread failed"))?
            .map_err(|message| fail(kind, message))
    }
}

#[test]
fn validates_gguf_magic_and_extension() {
    let dir = tempfile::tempdir().unwrap();
    let good = dir.path().join("model.gguf");
    std::fs::write(&good, b"GGUFrest").unwrap();
    assert!(is_gguf(&good));
    let bad = dir.path().join("bad.gguf");
    std::fs::write(&bad, b"nope").unwrap();
    assert!(!is_gguf(&bad));
    let wrong_ext = dir.path().join("model.bin");
    std::fs::write(&wrong_ext, b"GGUFrest").unwrap();
    assert!(!is_gguf(&wrong_ext));
    assert!(!is_gguf(Path::new("relative.gguf")));
}
