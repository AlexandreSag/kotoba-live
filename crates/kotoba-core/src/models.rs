//! On-demand model catalog and download manager.
//!
//! The catalog is embedded in the binary (`models_manifest.json`) and pins every file
//! to an immutable URL plus its SHA-256 digest. Nothing is fetched from the network
//! until the user explicitly installs a pack; after installation the app is fully offline.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{KotobaError, Result};
use crate::languages::{asr_code, base_language, translation_code};

const MANIFEST_JSON: &str = include_str!("../models_manifest.json");

/// Category of a downloadable pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
#[serde(rename_all = "lowercase")]
pub enum ModelCategory {
    Engine,
    Asr,
    Translation,
}

/// One file belonging to a pack.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFile {
    /// Immutable download URL.
    pub url: String,
    /// Destination path relative to the pack directory (after decompression when `gzip`).
    pub path: String,
    /// Whether the downloaded bytes are gzip-compressed before being stored at `path`.
    pub gzip: bool,
    /// SHA-256 of the downloaded bytes (lowercase hex).
    pub sha256: String,
    /// Expected size in bytes of the downloaded payload.
    pub size_bytes: u64,
}

/// A logical model pack shown in the model manager.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPack {
    pub id: String,
    pub category: ModelCategory,
    /// Short English label (UI localizes using category + language codes).
    pub name: String,
    /// English description (tooltips, CLI).
    pub description: String,
    /// ASR language codes provided by this pack (exact TinyASR codes, e.g. `ja`, `ja-Hira`).
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub source_language: Option<String>,
    #[serde(default)]
    pub target_language: Option<String>,
    /// Translation engine family: `marian` or `m2m100`.
    #[serde(default)]
    pub engine: Option<String>,
    /// Extra tweak: `source_spm` when a SentencePiece source model is required.
    #[serde(default)]
    pub note: Option<String>,
    pub files: Vec<ModelFile>,
    /// Files that must exist for the pack to be considered installed.
    pub runtime_files: Vec<String>,
    #[serde(default)]
    pub recommended: bool,
    pub license: String,
    pub homepage: String,
    #[serde(default)]
    pub approx_ram_mb: u32,
    #[serde(default)]
    pub tags: Vec<String>,
}

impl ModelPack {
    /// Total download size in bytes.
    pub fn download_size(&self) -> u64 {
        self.files.iter().map(|f| f.size_bytes).sum()
    }

    /// Language codes as they should be shown for ASR packs.
    pub fn base_languages(&self) -> Vec<String> {
        let mut seen = Vec::new();
        for code in &self.languages {
            let base = base_language(code);
            if !seen.contains(&base) {
                seen.push(base);
            }
        }
        seen
    }
}

/// Embedded catalog document.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelManifest {
    pub version: u32,
    pub generated_at: String,
    pub packs: Vec<ModelPack>,
}

impl ModelManifest {
    pub fn embedded() -> Self {
        serde_json::from_str(MANIFEST_JSON).expect("embedded models_manifest.json is valid")
    }
}

/// Download state of a pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DownloadState {
    Downloading,
    Verifying,
    Extracting,
    Installed,
    Failed,
    Cancelled,
}

/// Progress event emitted while installing or updating a pack.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub pack_id: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f32,
    pub file_index: usize,
    pub file_count: usize,
    pub current_file: String,
    pub bytes_per_sec: u64,
    pub eta_secs: Option<u64>,
    pub state: DownloadState,
    pub error: Option<String>,
}

/// Pack metadata merged with its local installation status.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    pub pack: ModelPack,
    pub installed: bool,
    pub installed_bytes: u64,
    /// Directory size on disk (including auxiliary files), when installed.
    pub disk_bytes: u64,
    pub progress: Option<DownloadProgress>,
}

/// Local model repository rooted at a user-writable directory.
#[derive(Debug, Clone)]
pub struct ModelStore {
    models_dir: PathBuf,
    manifest: ModelManifest,
}

impl ModelStore {
    pub fn new(models_dir: impl Into<PathBuf>) -> Self {
        let manifest = ModelManifest::embedded();
        Self {
            models_dir: models_dir.into(),
            manifest,
        }
    }

    pub fn new_with_manifest(models_dir: impl Into<PathBuf>, manifest: ModelManifest) -> Self {
        Self {
            models_dir: models_dir.into(),
            manifest,
        }
    }

    pub fn models_dir(&self) -> &Path {
        &self.models_dir
    }

    pub fn manifest(&self) -> &ModelManifest {
        &self.manifest
    }

    pub fn packs(&self) -> &[ModelPack] {
        &self.manifest.packs
    }

    pub fn pack(&self, id: &str) -> Option<&ModelPack> {
        self.manifest.packs.iter().find(|p| p.id == id)
    }

    pub fn pack_dir(&self, id: &str) -> PathBuf {
        self.models_dir.join(id)
    }

    /// Absolute path of a file inside a pack.
    pub fn file_path(&self, pack: &ModelPack, relative: &str) -> PathBuf {
        self.pack_dir(&pack.id).join(relative)
    }

    /// True when all runtime files exist and are non-empty.
    pub fn is_installed(&self, pack: &ModelPack) -> bool {
        pack.runtime_files.iter().all(|f| {
            let p = self.file_path(pack, f);
            fs::metadata(&p)
                .map(|m| m.is_file() && m.len() > 0)
                .unwrap_or(false)
        })
    }

    pub fn is_pack_id_installed(&self, id: &str) -> bool {
        self.pack(id).map(|p| self.is_installed(p)).unwrap_or(false)
    }

    pub fn installed_bytes(&self, pack: &ModelPack) -> u64 {
        pack.files
            .iter()
            .map(|f| {
                fs::metadata(self.file_path(pack, &f.path))
                    .map(|m| m.len())
                    .unwrap_or(0)
            })
            .sum()
    }

    pub fn dir_size(&self, pack: &ModelPack) -> u64 {
        fn walk(dir: &Path) -> u64 {
            let mut total = 0;
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        total += walk(&p);
                    } else if let Ok(m) = entry.metadata() {
                        total += m.len();
                    }
                }
            }
            total
        }
        walk(&self.pack_dir(&pack.id))
    }

    pub fn total_installed_bytes(&self) -> u64 {
        self.manifest
            .packs
            .iter()
            .filter(|p| self.is_installed(p))
            .map(|p| self.dir_size(p))
            .sum()
    }

    /// Build the full catalog with statuses and optional in-flight progress.
    pub fn statuses(&self, progress: &HashMap<String, DownloadProgress>) -> Vec<ModelStatus> {
        self.manifest
            .packs
            .iter()
            .map(|pack| {
                let installed = self.is_installed(pack);
                ModelStatus {
                    pack: pack.clone(),
                    installed,
                    installed_bytes: if installed {
                        self.installed_bytes(pack)
                    } else {
                        0
                    },
                    disk_bytes: if installed { self.dir_size(pack) } else { 0 },
                    progress: progress.get(&pack.id).cloned(),
                }
            })
            .collect()
    }

    pub fn installed_asr_packs(&self) -> Vec<&ModelPack> {
        self.manifest
            .packs
            .iter()
            .filter(|p| p.category == ModelCategory::Asr && self.is_installed(p))
            .collect()
    }

    pub fn installed_translation_packs(&self) -> Vec<&ModelPack> {
        self.manifest
            .packs
            .iter()
            .filter(|p| p.category == ModelCategory::Translation && self.is_installed(p))
            .collect()
    }

    /// Union of ASR language codes provided by installed packs, in manifest order.
    pub fn candidate_languages(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for pack in self.installed_asr_packs() {
            for lang in &pack.languages {
                if !out.iter().any(|l| {
                    l.eq_ignore_ascii_case(lang)
                        || l.replace('_', "-")
                            .eq_ignore_ascii_case(&lang.replace('_', "-"))
                }) {
                    out.push(lang.clone());
                }
            }
        }
        out
    }

    /// Installed ASR pack able to recognize `lang` (TinyASR code, case-insensitive).
    pub fn asr_pack_for(&self, lang: &str) -> Option<&ModelPack> {
        let want = asr_code(lang);
        let want_key = normalize_key(&want);
        let packs = self.installed_asr_packs();
        // 1. exact language code match
        if let Some(p) = packs
            .iter()
            .find(|p| p.languages.iter().any(|c| normalize_key(c) == want_key))
        {
            return Some(p);
        }
        // 2. base language match (e.g. request "zh" → pack providing zh-Hans/zh-Hant)
        let want_base = base_language(&want);
        if want_base == want_key {
            if let Some(p) = packs
                .iter()
                .find(|p| p.languages.iter().any(|c| base_language(c) == want_base))
            {
                return Some(p);
            }
        }
        None
    }

    /// Language code to pass to TinyASR for the requested language, resolved through an
    /// installed pack (e.g. "zh" resolves to the pack's first Chinese variant).
    pub fn resolve_asr_language(&self, requested: &str) -> Option<(String, String)> {
        let pack = self.asr_pack_for(requested)?;
        let want = asr_code(requested);
        let want_key = normalize_key(&want);
        let exact = pack.languages.iter().find(|c| normalize_key(c) == want_key);
        let resolved = exact.cloned().or_else(|| {
            let base = base_language(&want);
            if base == want_key {
                pack.languages
                    .iter()
                    .find(|c| base_language(c) == base)
                    .cloned()
            } else {
                None
            }
        })?;
        Some((pack.id.clone(), resolved))
    }

    /// Absolute path of an engine file. `name` is `vad`, `lid`, `para` or the pack id itself.
    pub fn engine_file(&self, name: &str) -> Result<PathBuf> {
        let pack_id = match name {
            "vad" | "engine-vad" => "engine-vad",
            "lid" | "engine-lid" => "engine-lid",
            "para" | "engine-para" => "engine-para",
            other => other,
        };
        let pack = self
            .pack(pack_id)
            .ok_or_else(|| KotobaError::ModelNotInstalled(pack_id.into()))?;
        if !self.is_installed(pack) {
            return Err(KotobaError::ModelNotInstalled(pack_id.into()));
        }
        Ok(self.file_path(pack, &pack.runtime_files[0]))
    }

    /// Direct translation pack `tr-{src}-{tgt}` if installed.
    pub fn installed_translation_pack(&self, src: &str, tgt: &str) -> Option<&ModelPack> {
        let src = translation_code(src);
        let tgt = translation_code(tgt);
        let id = format!("tr-{src}-{tgt}");
        self.pack(&id).filter(|p| self.is_installed(p))
    }

    /// Translation route for `src → tgt`: direct if installed, else pivot through English.
    /// Returns `None` when `src` and `tgt` are the same language, or the list of missing
    /// pack ids otherwise.
    pub fn translation_route(
        &self,
        src: &str,
        tgt: &str,
    ) -> std::result::Result<Vec<String>, Vec<String>> {
        let src = translation_code(src);
        let tgt = translation_code(tgt);
        if src == tgt {
            return Ok(Vec::new());
        }
        let direct_id = format!("tr-{src}-{tgt}");
        if self.is_pack_id_installed(&direct_id) {
            return Ok(vec![direct_id]);
        }
        if src != "en" && tgt != "en" {
            let leg1 = format!("tr-{src}-en");
            let leg2 = format!("tr-en-{tgt}");
            if self.is_pack_id_installed(&leg1) && self.is_pack_id_installed(&leg2) {
                return Ok(vec![leg1, leg2]);
            }
            let mut missing = Vec::new();
            if self.pack(&leg1).is_some() && !self.is_pack_id_installed(&leg1) {
                missing.push(leg1);
            }
            if self.pack(&leg2).is_some() && !self.is_pack_id_installed(&leg2) {
                missing.push(leg2);
            }
            if missing.is_empty() {
                // Pivot unavailable in catalog: report the absent direct pack first.
                if self.pack(&direct_id).is_some() {
                    missing.push(direct_id);
                }
            }
            return Err(missing);
        }
        Err(if self.pack(&direct_id).is_some() {
            vec![direct_id]
        } else {
            Vec::new()
        })
    }

    /// All source/target language codes that have at least one translation pack in the catalog.
    pub fn translation_catalog_languages(&self) -> Vec<String> {
        let mut out = Vec::new();
        for pack in self
            .manifest
            .packs
            .iter()
            .filter(|p| p.category == ModelCategory::Translation)
        {
            for lang in [&pack.source_language, &pack.target_language]
                .into_iter()
                .flatten()
            {
                if !out.contains(lang) {
                    out.push(lang.clone());
                }
            }
        }
        out
    }

    /// Download and install a pack. Blocking; callers run it on a worker thread.
    /// Emits progress through `on_progress` (including a final `Installed` state).
    pub fn download<F>(&self, pack_id: &str, cancel: &AtomicBool, mut on_progress: F) -> Result<()>
    where
        F: FnMut(DownloadProgress),
    {
        let pack = self
            .pack(pack_id)
            .ok_or_else(|| KotobaError::ModelNotInstalled(format!("unknown pack {pack_id}")))?;
        let total_bytes: u64 = pack.download_size();
        let file_count = pack.files.len();
        if self.is_installed(pack) {
            on_progress(DownloadProgress {
                pack_id: pack.id.clone(),
                downloaded_bytes: total_bytes,
                total_bytes,
                percent: 1.0,
                file_index: file_count,
                file_count,
                current_file: String::new(),
                bytes_per_sec: 0,
                eta_secs: Some(0),
                state: DownloadState::Installed,
                error: None,
            });
            return Ok(());
        }
        let pack_dir = self.pack_dir(&pack.id);
        fs::create_dir_all(&pack_dir)?;

        // Count files already fully downloaded and valid (resume after an interruption).
        let mut downloaded: u64 = 0;
        for f in &pack.files {
            let dest = pack_dir.join(&f.path);
            if fs::metadata(&dest)
                .map(|m| m.len() == f.size_bytes)
                .unwrap_or(false)
            {
                if let Ok(hash) = sha256_file(&dest) {
                    if hash.eq_ignore_ascii_case(&f.sha256) {
                        downloaded += f.size_bytes;
                    }
                }
            }
        }

        let mut agent_builder = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(20))
            .timeout_read(Duration::from_secs(60))
            .user_agent(concat!("KotobaLive/", env!("CARGO_PKG_VERSION")));
        // Explicit proxy environment variables (ALL_PROXY / HTTPS_PROXY / HTTP_PROXY,
        // honoured by ureq's `proxy-from-env` feature) take precedence; otherwise use
        // the Windows system proxy when one is enabled.
        let has_env_proxy = [
            "ALL_PROXY",
            "all_proxy",
            "HTTPS_PROXY",
            "https_proxy",
            "HTTP_PROXY",
            "http_proxy",
        ]
        .iter()
        .any(|name| {
            std::env::var_os(name)
                .map(|value| !value.is_empty())
                .unwrap_or(false)
        });
        if !has_env_proxy {
            if let Some(proxy) = system_proxy_url() {
                if let Ok(proxy) = ureq::Proxy::new(proxy) {
                    agent_builder = agent_builder.proxy(proxy);
                }
            }
        }
        let agent = agent_builder.build();

        let started = Instant::now();
        let mut rate_mark = Instant::now();
        let mut rate_bytes = downloaded;

        for (index, f) in pack.files.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                on_progress(progress_update(
                    &pack.id,
                    downloaded,
                    total_bytes,
                    index,
                    file_count,
                    &f.path,
                    0,
                    None,
                    DownloadState::Cancelled,
                    None,
                ));
                return Err(KotobaError::Cancelled);
            }
            let dest = pack_dir.join(&f.path);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            // Skip already valid files.
            if fs::metadata(&dest)
                .map(|m| m.len() == f.size_bytes)
                .unwrap_or(false)
            {
                if let Ok(hash) = sha256_file(&dest) {
                    if hash.eq_ignore_ascii_case(&f.sha256) {
                        continue;
                    }
                }
            }
            let _ = fs::remove_file(&dest);
            let part = pack_dir.join(format!("dotfile-{}-{}.part", index, std::process::id()));
            let _ = fs::remove_file(&part);

            // ---- Download (official host first, then mirror / proxy fallback) ----------
            let candidates = download_candidates(&f.url);
            let base_downloaded = downloaded;
            let mut attempt_errors: Vec<String> = Vec::new();
            let mut fetched = false;
            for (attempt, candidate) in candidates.iter().enumerate() {
                if attempt > 0 {
                    // Reset the partial progress of the previous endpoint before retrying.
                    downloaded = base_downloaded;
                    rate_mark = Instant::now();
                    rate_bytes = downloaded;
                    on_progress(progress_update(
                        &pack.id,
                        downloaded,
                        total_bytes,
                        index,
                        file_count,
                        &f.path,
                        0,
                        None,
                        DownloadState::Downloading,
                        None,
                    ));
                }
                let _ = fs::remove_file(&part);
                let response = match agent.get(candidate).call() {
                    Ok(r) => r,
                    Err(ureq::Error::Status(code, _)) => {
                        attempt_errors.push(format!("HTTP {code} for {candidate}"));
                        continue;
                    }
                    Err(e) => {
                        attempt_errors.push(format!("{e}"));
                        continue;
                    }
                };
                let mut reader = response.into_reader();
                let mut out = BufWriter::new(File::create(&part)?);
                let mut hasher = Sha256::new();
                let mut buf = vec![0u8; 128 * 1024];
                let mut file_written: u64 = 0;
                let mut last_emit = Instant::now();
                let mut cancelled = false;
                let mut stream_error: Option<String> = None;
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        cancelled = true;
                        break;
                    }
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            hasher.update(&buf[..n]);
                            if let Err(e) = out.write_all(&buf[..n]) {
                                stream_error = Some(format!("{candidate}: {e}"));
                                break;
                            }
                            file_written += n as u64;
                            downloaded = base_downloaded + file_written;
                            if last_emit.elapsed() >= Duration::from_millis(120) {
                                if rate_mark.elapsed() >= Duration::from_millis(500) {
                                    let elapsed = rate_mark.elapsed().as_secs_f64().max(0.001);
                                    let bps = ((downloaded.saturating_sub(rate_bytes)) as f64
                                        / elapsed)
                                        as u64;
                                    rate_mark = Instant::now();
                                    rate_bytes = downloaded;
                                    let remaining = total_bytes.saturating_sub(downloaded);
                                    let eta = remaining.checked_div(bps);
                                    on_progress(progress_update(
                                        &pack.id,
                                        downloaded,
                                        total_bytes,
                                        index,
                                        file_count,
                                        &f.path,
                                        bps,
                                        eta,
                                        DownloadState::Downloading,
                                        None,
                                    ));
                                } else {
                                    on_progress(progress_update(
                                        &pack.id,
                                        downloaded,
                                        total_bytes,
                                        index,
                                        file_count,
                                        &f.path,
                                        0,
                                        None,
                                        DownloadState::Downloading,
                                        None,
                                    ));
                                }
                                last_emit = Instant::now();
                            }
                        }
                        Err(e) => {
                            stream_error = Some(format!("{candidate}: {e}"));
                            break;
                        }
                    }
                }
                if !cancelled && stream_error.is_none() {
                    if let Err(e) = out.flush() {
                        stream_error = Some(format!("{candidate}: {e}"));
                    }
                }
                drop(out);
                if cancelled {
                    let _ = fs::remove_file(&part);
                    on_progress(progress_update(
                        &pack.id,
                        base_downloaded,
                        total_bytes,
                        index,
                        file_count,
                        &f.path,
                        0,
                        None,
                        DownloadState::Cancelled,
                        None,
                    ));
                    return Err(KotobaError::Cancelled);
                }
                if let Some(error) = stream_error {
                    let _ = fs::remove_file(&part);
                    attempt_errors.push(error);
                    continue;
                }
                if file_written != f.size_bytes {
                    let _ = fs::remove_file(&part);
                    attempt_errors.push(format!(
                        "size mismatch for {} from {candidate}: expected {} bytes, received {file_written}",
                        f.path, f.size_bytes
                    ));
                    continue;
                }

                // ---- Verify -----------------------------------------------------------
                on_progress(progress_update(
                    &pack.id,
                    downloaded,
                    total_bytes,
                    index,
                    file_count,
                    &f.path,
                    0,
                    None,
                    DownloadState::Verifying,
                    None,
                ));
                let actual = hex::encode(hasher.finalize());
                if !actual.eq_ignore_ascii_case(&f.sha256) {
                    let _ = fs::remove_file(&part);
                    let err = KotobaError::Checksum {
                        file: f.path.clone(),
                        expected: f.sha256.clone(),
                        actual,
                    };
                    return Err(fail_with(
                        &mut on_progress,
                        &pack.id,
                        downloaded,
                        total_bytes,
                        index,
                        file_count,
                        &f.path,
                        err,
                    ));
                }
                fetched = true;
                break;
            }
            if !fetched {
                let _ = fs::remove_file(&part);
                downloaded = base_downloaded;
                let err = KotobaError::Download(attempt_errors.join(" | "));
                return Err(fail_with(
                    &mut on_progress,
                    &pack.id,
                    downloaded,
                    total_bytes,
                    index,
                    file_count,
                    &f.path,
                    err,
                ));
            }

            // ---- Store (decompress or move) -------------------------------------------
            if f.gzip {
                on_progress(progress_update(
                    &pack.id,
                    downloaded,
                    total_bytes,
                    index,
                    file_count,
                    &f.path,
                    0,
                    None,
                    DownloadState::Extracting,
                    None,
                ));
                let input = BufReader::new(File::open(&part)?);
                let mut decoder = GzDecoder::new(input);
                let tmp_dest = dest.with_extension("extracting");
                let extract_result: std::io::Result<()> = (|| {
                    let mut writer = BufWriter::new(File::create(&tmp_dest)?);
                    std::io::copy(&mut decoder, &mut writer)?;
                    writer.flush()?;
                    Ok(())
                })();
                let _ = fs::remove_file(&part);
                if let Err(io) = extract_result {
                    let _ = fs::remove_file(&tmp_dest);
                    let err = KotobaError::Download(format!("cannot decompress {}: {io}", f.path));
                    return Err(fail_with(
                        &mut on_progress,
                        &pack.id,
                        downloaded,
                        total_bytes,
                        index,
                        file_count,
                        &f.path,
                        err,
                    ));
                }
                fs::rename(&tmp_dest, &dest)?;
            } else {
                fs::rename(&part, &dest)?;
            }
        }

        // Final sanity: every runtime file is present.
        if !self.is_installed(pack) {
            let missing: Vec<String> = pack
                .runtime_files
                .iter()
                .filter(|f| !pack_dir.join(f).exists())
                .cloned()
                .collect();
            let err = KotobaError::Download(format!(
                "installation incomplete, missing: {}",
                missing.join(", ")
            ));
            return Err(fail_with(
                &mut on_progress,
                &pack.id,
                downloaded,
                total_bytes,
                file_count,
                file_count,
                "",
                err,
            ));
        }
        let elapsed = started.elapsed().as_secs_f64().max(0.001);
        on_progress(DownloadProgress {
            pack_id: pack.id.clone(),
            downloaded_bytes: total_bytes,
            total_bytes,
            percent: 1.0,
            file_index: file_count,
            file_count,
            current_file: String::new(),
            bytes_per_sec: (total_bytes as f64 / elapsed) as u64,
            eta_secs: Some(0),
            state: DownloadState::Installed,
            error: None,
        });
        Ok(())
    }

    /// Remove an installed pack from disk. Idempotent.
    pub fn remove(&self, pack_id: &str) -> Result<()> {
        let Some(pack) = self.pack(pack_id) else {
            return Err(KotobaError::ModelNotInstalled(format!(
                "unknown pack {pack_id}"
            )));
        };
        let dir = self.pack_dir(&pack.id);
        if dir.exists() {
            // Safety: only ever delete a direct child of models_dir.
            if dir.parent() != Some(self.models_dir.as_path()) {
                return Err(KotobaError::InvalidInput(
                    "refusing to delete outside models directory".into(),
                ));
            }
            fs::remove_dir_all(&dir)?;
        }
        Ok(())
    }
}

const HF_ORIGIN: &str = "https://huggingface.co";
const HF_MIRROR_ORIGIN: &str = "https://hf-mirror.com";

/// Candidate URLs for a manifest file: the pinned URL first, then a Hugging Face
/// mirror for packs hosted on `huggingface.co`. Every downloaded file is verified
/// against the manifest SHA-256, so a mirror cannot substitute content.
///
/// `KOTOBA_HF_ENDPOINT` overrides the official origin and `KOTOBA_HF_MIRROR`
/// overrides the mirror origin (an empty value disables the mirror).
fn download_candidates_with(
    url: &str,
    endpoint: Option<&str>,
    mirror: Option<&str>,
) -> Vec<String> {
    let Some(rest) = url.strip_prefix(HF_ORIGIN) else {
        return vec![url.to_string()];
    };
    if !rest.starts_with('/') {
        return vec![url.to_string()];
    }
    let trim = |value: &str| value.trim().trim_end_matches('/').to_string();
    let primary = match endpoint.map(str::trim).filter(|value| !value.is_empty()) {
        Some(origin) => format!("{}{rest}", trim(origin)),
        None => url.to_string(),
    };
    let mut candidates = vec![primary];
    let mirror_origin = mirror.map(trim).filter(|value| !value.is_empty());
    if let Some(origin) = mirror_origin {
        let candidate = format!("{origin}{rest}");
        if !candidates.contains(&candidate) {
            candidates.push(candidate);
        }
    }
    candidates
}

/// Candidate URLs for a manifest file, reading mirror overrides from the environment.
fn download_candidates(url: &str) -> Vec<String> {
    let endpoint = std::env::var("KOTOBA_HF_ENDPOINT").ok();
    let mirror = std::env::var("KOTOBA_HF_MIRROR").ok();
    download_candidates_with(
        url,
        endpoint.as_deref(),
        mirror.as_deref().or(Some(HF_MIRROR_ORIGIN)),
    )
}

/// Read the Windows "Internet Settings" proxy (the setting VPN and proxy clients
/// toggle system-wide). Environment variables take precedence over this value.
#[cfg(windows)]
fn system_proxy_url() -> Option<String> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    use winreg::RegKey;

    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Internet Settings",
            KEY_READ,
        )
        .ok()?;
    let enabled: u32 = key.get_value("ProxyEnable").unwrap_or(0);
    if enabled == 0 {
        return None;
    }
    let raw: String = key.get_value("ProxyServer").ok()?;
    parse_windows_proxy(&raw)
}

#[cfg(not(windows))]
fn system_proxy_url() -> Option<String> {
    None
}

/// Normalise a Windows `ProxyServer` value: either `host:port` or a per-protocol
/// list such as `http=host:port;https=host:port;socks=host:port`.
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_windows_proxy(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let entry = |scheme: &str| -> Option<String> {
        raw.split(';').find_map(|part| {
            let (name, value) = part.split_once('=')?;
            if name.trim().eq_ignore_ascii_case(scheme) && !value.trim().is_empty() {
                Some(value.trim().to_string())
            } else {
                None
            }
        })
    };
    let (value, default_scheme) = if raw.contains('=') {
        if let Some(value) = entry("https") {
            (value, "http://")
        } else if let Some(value) = entry("http") {
            (value, "http://")
        } else {
            (entry("socks")?, "socks5://")
        }
    } else {
        (raw.to_string(), "http://")
    };
    if value.contains("://") {
        Some(value)
    } else {
        Some(format!("{default_scheme}{value}"))
    }
}

#[allow(clippy::too_many_arguments)]
fn progress_update(
    pack_id: &str,
    downloaded: u64,
    total: u64,
    file_index: usize,
    file_count: usize,
    current_file: &str,
    bytes_per_sec: u64,
    eta_secs: Option<u64>,
    state: DownloadState,
    error: Option<String>,
) -> DownloadProgress {
    let percent = if total > 0 {
        (downloaded as f64 / total as f64).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    DownloadProgress {
        pack_id: pack_id.to_string(),
        downloaded_bytes: downloaded.min(total),
        total_bytes: total,
        percent,
        file_index,
        file_count,
        current_file: current_file.to_string(),
        bytes_per_sec,
        eta_secs,
        state,
        error,
    }
}

#[allow(clippy::too_many_arguments)]
fn fail_with<F: FnMut(DownloadProgress)>(
    on_progress: &mut F,
    pack_id: &str,
    downloaded: u64,
    total: u64,
    file_index: usize,
    file_count: usize,
    current_file: &str,
    err: KotobaError,
) -> KotobaError {
    on_progress(progress_update(
        pack_id,
        downloaded,
        total,
        file_index,
        file_count,
        current_file,
        0,
        None,
        DownloadState::Failed,
        Some(err.to_string()),
    ));
    err
}

fn normalize_key(code: &str) -> String {
    code.trim().replace('_', "-").to_ascii_lowercase()
}

/// Streaming SHA-256 of a file (lowercase hex).
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_manifest_is_well_formed() {
        let store = ModelStore::new("/tmp/kotoba-test-models");
        let m = store.manifest();
        assert!(!m.packs.is_empty());
        let mut ids = std::collections::HashSet::new();
        for p in &m.packs {
            assert!(ids.insert(p.id.clone()), "duplicate pack id {}", p.id);
            assert!(!p.files.is_empty(), "pack {} has no files", p.id);
            assert!(
                !p.runtime_files.is_empty(),
                "pack {} has no runtime files",
                p.id
            );
            for f in &p.files {
                assert!(
                    f.url.starts_with("https://"),
                    "pack {} has non-https url",
                    p.id
                );
                assert_eq!(f.sha256.len(), 64, "pack {} file {} bad sha", p.id, f.path);
                assert!(f.size_bytes > 0);
            }
            for rf in &p.runtime_files {
                assert!(
                    p.files.iter().any(|f| &f.path == rf),
                    "pack {} runtime file {} not in files",
                    p.id,
                    rf
                );
            }
        }
        // Core packs must exist.
        for id in [
            "engine-vad",
            "engine-lid",
            "engine-para",
            "asr-fr-de",
            "asr-ja",
            "asr-en-es-it-pt",
            "tr-fr-en",
            "tr-en-fr",
            "tr-ja-en",
            "tr-en-ja",
        ] {
            assert!(store.pack(id).is_some(), "missing pack {id}");
        }
        // Japanese model exposes all three scripts.
        let ja = store.pack("asr-ja").unwrap();
        assert_eq!(ja.languages, vec!["ja", "ja-Hira", "ja-Kana"]);
    }

    #[test]
    fn catalog_covers_expected_languages() {
        let store = ModelStore::new("/tmp/kotoba-test-models");
        let mut langs: Vec<String> = store
            .packs()
            .iter()
            .filter(|p| p.category == ModelCategory::Asr)
            .flat_map(|p| p.languages.clone())
            .collect();
        langs.sort();
        langs.dedup();
        for code in [
            "fr", "en", "de", "ja", "ja-Hira", "ja-Kana", "zh-Hans", "zh-Hant", "es", "it", "pt",
            "ru", "uk", "ko", "ar", "hi", "tr", "vi", "id", "nl", "pl",
        ] {
            assert!(
                langs.iter().any(|l| l == code),
                "missing ASR language {code}"
            );
        }
        assert!(langs.len() >= 75, "only {} languages", langs.len());
    }

    #[test]
    fn pack_sizes_and_licenses() {
        let store = ModelStore::new("/tmp/kotoba-test-models");
        for p in store.packs() {
            assert!(p.download_size() > 0);
            if p.category == ModelCategory::Translation {
                assert!(p.source_language.is_some() && p.target_language.is_some());
                assert!(p.engine.is_some());
            }
            if p.category == ModelCategory::Asr {
                assert!(p.id.starts_with("asr-"));
                assert!(!p.languages.is_empty());
            }
        }
    }

    #[test]
    fn translation_packs_cover_core_pairs() {
        let store = ModelStore::new("/tmp/kotoba-test-models");
        let srcs = store.translation_catalog_languages();
        for l in ["fr", "en", "ja", "es", "de", "zh", "ru"] {
            assert!(
                srcs.contains(&l.to_string()),
                "missing translation language {l}"
            );
        }
    }

    #[test]
    fn routes_report_missing_packs() {
        // Nothing installed in a fresh temp dir.
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let route = store.translation_route("fr", "en").unwrap_err();
        assert_eq!(route, vec!["tr-fr-en".to_string()]);
        let route = store.translation_route("fr", "ja").unwrap_err();
        assert!(route.contains(&"tr-fr-en".to_string()));
        assert!(route.contains(&"tr-en-ja".to_string()));
        assert!(store.translation_route("fr", "fr").unwrap().is_empty());
        assert!(store.translation_route("xx", "yy").unwrap_err().is_empty());
    }

    #[test]
    fn install_detection_and_remove() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let pack = store.pack("engine-para").unwrap();
        assert!(!store.is_installed(pack));
        let pack_dir = store.pack_dir(&pack.id);
        fs::create_dir_all(&pack_dir).unwrap();
        fs::write(pack_dir.join(&pack.runtime_files[0]), b"dummy").unwrap();
        assert!(store.is_installed(pack));
        assert!(store.engine_file("para").is_ok());
        assert_eq!(store.candidate_languages().len(), 0);
        store.remove(&pack.id).unwrap();
        assert!(!pack_dir.exists());
        store.remove(&pack.id).unwrap(); // idempotent
    }

    #[test]
    fn asr_pack_lookup_prefers_exact_variants() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        // Fake-install the Japanese pack.
        let ja = store.pack("asr-ja").unwrap();
        let d = store.pack_dir(&ja.id);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(&ja.runtime_files[0]), b"fake").unwrap();
        assert_eq!(store.resolve_asr_language("ja-Hira").unwrap().1, "ja-Hira");
        assert_eq!(store.resolve_asr_language("ja").unwrap().1, "ja");
        assert!(store.resolve_asr_language("fr").is_none());
        assert_eq!(
            store.candidate_languages(),
            vec!["ja", "ja-Hira", "ja-Kana"]
        );
    }

    #[test]
    fn download_candidates_prefer_official_and_fall_back_to_mirror() {
        let url = "https://huggingface.co/onnx-community/opus-mt-en-fr/resolve/abc/tokenizer.json";
        let candidates = download_candidates_with(url, None, Some("https://hf-mirror.com/"));
        assert_eq!(
            candidates,
            vec![
                url.to_string(),
                "https://hf-mirror.com/onnx-community/opus-mt-en-fr/resolve/abc/tokenizer.json"
                    .to_string(),
            ]
        );
        // Non-Hugging Face URLs are never rewritten.
        let gh = "https://raw.githubusercontent.com/dkaraush/tinyasr/x/models/fr-de.tzf.gz";
        assert_eq!(
            download_candidates_with(gh, None, Some("https://hf-mirror.com")),
            vec![gh.to_string()]
        );
        // An empty mirror (or one identical to the primary) is skipped.
        assert_eq!(
            download_candidates_with(url, None, Some("")),
            vec![url.to_string()]
        );
        assert_eq!(
            download_candidates_with(url, Some("https://hf.example"), Some("https://hf.example/")),
            vec![
                "https://hf.example/onnx-community/opus-mt-en-fr/resolve/abc/tokenizer.json"
                    .to_string()
            ]
        );
        // Endpoint override rewrites the primary and keeps the mirror as fallback.
        let candidates = download_candidates_with(
            url,
            Some("http://127.0.0.1:1/"),
            Some("https://hf-mirror.com"),
        );
        assert_eq!(
            candidates[0],
            "http://127.0.0.1:1/onnx-community/opus-mt-en-fr/resolve/abc/tokenizer.json"
        );
        assert_eq!(
            candidates[1],
            "https://hf-mirror.com/onnx-community/opus-mt-en-fr/resolve/abc/tokenizer.json"
        );
    }

    #[test]
    fn parses_windows_system_proxy_values() {
        assert_eq!(
            parse_windows_proxy("127.0.0.1:7890").as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            parse_windows_proxy("http=127.0.0.1:8080;https=127.0.0.1:8443;socks=127.0.0.1:1080")
                .as_deref(),
            Some("http://127.0.0.1:8443")
        );
        assert_eq!(
            parse_windows_proxy("http=127.0.0.1:8080").as_deref(),
            Some("http://127.0.0.1:8080")
        );
        assert_eq!(
            parse_windows_proxy("socks=127.0.0.1:1080").as_deref(),
            Some("socks5://127.0.0.1:1080")
        );
        assert_eq!(
            parse_windows_proxy("https=http://proxy.local:3128").as_deref(),
            Some("http://proxy.local:3128")
        );
        assert_eq!(parse_windows_proxy("   "), None);
        assert_eq!(parse_windows_proxy("ftp=127.0.0.1:21"), None);
    }
}
