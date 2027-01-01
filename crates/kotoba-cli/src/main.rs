//! `kotoba` — command-line front-end for the Kotoba Live engine.
//!
//! It exposes model management, file transcription + translation, language
//! identification, subtitle burn-in, diagnostics and reproducible benchmarks.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

use kotoba_core::asr::{transcribe_pcm, AsrRuntime, LanguageMode, LidEngine, TranscribeOptions};
use kotoba_core::audio::{BurnOptions, Ffmpeg};
use kotoba_core::formats::{export_to_file, format_json};
use kotoba_core::history::HistoryStore;
use kotoba_core::models::{DownloadProgress, DownloadState, ModelCategory, ModelStore};
use kotoba_core::settings::{AppSettings, SubtitleStyle};
use kotoba_core::translate::{capabilities, TranslationConfig, TranslationEngine};
use kotoba_core::types::{
    ContentMode, ExportFormat, Segment, SourceKind, Transcript, VideoContainer,
};
use kotoba_core::{languages, KotobaError, Result, VERSION};

fn default_data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("KOTOBA_DATA_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("Kotoba Live");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = &home {
            return home.join("Library/Application Support/Kotoba Live");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("kotoba-live");
        }
    }
    home.unwrap_or_else(|| PathBuf::from("."))
        .join(".local/share/kotoba-live")
}

struct Ctx {
    data_dir: PathBuf,
    store: ModelStore,
}

impl Ctx {
    fn new() -> Self {
        let data_dir = default_data_dir();
        let store = ModelStore::new(data_dir.join("models"));
        Self { data_dir, store }
    }

    fn history(&self) -> Result<HistoryStore> {
        HistoryStore::open(&self.data_dir.join("history.sqlite"))
    }

    fn settings(&self) -> AppSettings {
        AppSettings::load(&self.data_dir.join("settings.json"))
    }
}

fn usage() -> &'static str {
    "kotoba — Kotoba Live engine CLI

USAGE:
    kotoba doctor
    kotoba models list [--json]
    kotoba models install <pack-id>...
    kotoba models remove <pack-id>...
    kotoba detect <audio-file> [--language auto]
    kotoba transcribe <media-file> [options]
    kotoba retranslate <transcript.json> --to <lang> [--studio <absolute.gguf>]
        [--device <auto|cpu|gpu>] [--context <phrase>]... [--quiet]
        Re-translate a Kotoba JSON transcript to stdout. Keeps source text, cue IDs,
        timing and words; replaces translations; no audio decoding, history or writes
        to the input file.
    kotoba translate <text> --from <lang> --to <lang>
    kotoba burn <video> <transcript.json> <output> [--mode bilingual|source|translation]
    kotoba bench <media-file>... [--language auto] [--to <lang>] [--repeat N]

TRANSCRIBE OPTIONS:
    --language <code|auto>   Recognition language (default: auto)
    --to <lang>              Translate the transcript to this language
    --bilingual              Keep source and translation (default when --to is set)
    --beam <1-5>             Decoder beam width (default: 4)
    --threads <n>            Recognition threads (0 = auto)
    --format <srt|vtt|txt|json>  Output format (default: srt)
    --out <path>             Output file (default: <media>.<ext> in current directory)
    --title <text>           Transcript title
    --whisper <absolute-dir> Use a local faster-whisper model instead of TinyASR
    --qwen <absolute.gguf>   Use a local Qwen3-ASR GGUF via llama-server
    --mmproj <absolute.gguf> Explicit matching mmproj GGUF for --qwen (auto-detected beside model)
    --studio <absolute.gguf> Direct contextual translation via local llama-server
    --device <auto|cpu|gpu>  Studio device (default: auto)
    --context <phrase>       Context/hotword phrase (repeatable)
    --no-history             Do not save to the local history
    --quiet                  Hide progress output
"
}

fn arg_value(args: &[String], i: &mut usize) -> Result<String> {
    *i += 1;
    args.get(*i)
        .cloned()
        .ok_or_else(|| KotobaError::InvalidInput("missing value for option".into()))
}

fn fmt_bytes(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.2} GB", bytes as f64 / 1e9)
    } else if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1e6)
    } else if bytes >= 1000 {
        format!("{:.0} kB", bytes as f64 / 1e3)
    } else {
        format!("{bytes} B")
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" || args[0] == "help" {
        println!("{}", usage());
        return ExitCode::SUCCESS;
    }
    if args[0] == "--version" || args[0] == "-V" {
        println!("kotoba {VERSION}");
        return ExitCode::SUCCESS;
    }
    let ctx = Ctx::new();
    let result = match args[0].as_str() {
        "doctor" => cmd_doctor(&ctx),
        "models" => cmd_models(&ctx, &args[1..]),
        "detect" => cmd_detect(&ctx, &args[1..]),
        "retranslate" => cmd_retranslate(&ctx, &args[1..]),
        "transcribe" => cmd_transcribe(&ctx, &args[1..]),
        "translate" => cmd_translate(&ctx, &args[1..]),
        "burn" => cmd_burn(&ctx, &args[1..]),
        "bench" => cmd_bench(&ctx, &args[1..]),
        other => Err(KotobaError::InvalidInput(format!(
            "unknown command '{other}'. Try `kotoba --help`"
        ))),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(KotobaError::Cancelled) => {
            eprintln!("cancelled");
            ExitCode::from(130)
        }
        Err(e) => {
            eprintln!("error [{}]: {e}", e.code());
            ExitCode::from(1)
        }
    }
}

fn cmd_doctor(ctx: &Ctx) -> Result<()> {
    println!("Kotoba Live engine {VERSION}");
    match Ffmpeg::discover() {
        Ok(ff) => println!(
            "FFmpeg     : {} ({})",
            ff.ffmpeg_path().display(),
            ff.version()
        ),
        Err(e) => println!("FFmpeg     : NOT FOUND ({e})"),
    }
    println!("Data dir   : {}", ctx.data_dir.display());
    println!("Models dir : {}", ctx.store.models_dir().display());
    let caps = capabilities();
    println!(
        "Translation: {} (GPU backend: {})",
        caps.runtime,
        caps.gpu_backend
            .as_deref()
            .unwrap_or("not compiled — CPU only")
    );
    let statuses = ctx.store.statuses(&Default::default());
    let installed: Vec<_> = statuses.iter().filter(|s| s.installed).collect();
    println!(
        "Installed  : {} packs, {}",
        installed.len(),
        fmt_bytes(ctx.store.total_installed_bytes())
    );
    for s in &installed {
        println!("  - {:<24} {}", s.pack.id, fmt_bytes(s.disk_bytes));
    }
    Ok(())
}

fn cmd_models(ctx: &Ctx, args: &[String]) -> Result<()> {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    match sub {
        "list" => {
            if args.iter().any(|a| a == "--json") {
                let statuses = ctx.store.statuses(&Default::default());
                println!("{}", serde_json::to_string_pretty(&statuses)?);
                return Ok(());
            }
            for cat in [
                ModelCategory::Engine,
                ModelCategory::Asr,
                ModelCategory::Translation,
            ] {
                println!(
                    "\n{}",
                    match cat {
                        ModelCategory::Engine => "ENGINE",
                        ModelCategory::Asr => "SPEECH RECOGNITION",
                        ModelCategory::Translation => "TRANSLATION",
                    }
                );
                for s in ctx
                    .store
                    .statuses(&Default::default())
                    .into_iter()
                    .filter(|s| s.pack.category == cat)
                {
                    let mark = if s.installed {
                        "installed"
                    } else {
                        "available"
                    };
                    let extra = if cat == ModelCategory::Asr {
                        format!("[{}]", s.pack.languages.join(", "))
                    } else if cat == ModelCategory::Translation {
                        format!(
                            "{} → {}",
                            s.pack.source_language.clone().unwrap_or_default(),
                            s.pack.target_language.clone().unwrap_or_default()
                        )
                    } else {
                        s.pack.tags.join(",")
                    };
                    println!(
                        "  {:<26} {:>9}  {:<9} {}",
                        s.pack.id,
                        fmt_bytes(s.pack.download_size()),
                        mark,
                        extra
                    );
                }
            }
            Ok(())
        }
        "install" => {
            let ids: Vec<&String> = args[1..].iter().filter(|a| !a.starts_with('-')).collect();
            if ids.is_empty() {
                return Err(KotobaError::InvalidInput(
                    "usage: kotoba models install <pack-id>...".into(),
                ));
            }
            for id in ids {
                println!("Installing {id}…");
                let cancel = AtomicBool::new(false);
                let mut last_line = String::new();
                ctx.store.download(id, &cancel, |p: DownloadProgress| {
                    let line = match p.state {
                        DownloadState::Downloading => format!(
                            "  {:>5.1}%  {} / {}  {}  {}",
                            p.percent * 100.0,
                            fmt_bytes(p.downloaded_bytes),
                            fmt_bytes(p.total_bytes),
                            if p.bytes_per_sec > 0 {
                                format!("{}/s", fmt_bytes(p.bytes_per_sec))
                            } else {
                                String::new()
                            },
                            p.current_file
                        ),
                        DownloadState::Verifying => format!("  verifying {}", p.current_file),
                        DownloadState::Extracting => format!("  extracting {}", p.current_file),
                        DownloadState::Installed => "  installed ✓".to_string(),
                        DownloadState::Failed => {
                            format!("  failed: {}", p.error.clone().unwrap_or_default())
                        }
                        DownloadState::Cancelled => "  cancelled".to_string(),
                    };
                    if line != last_line {
                        eprint!("\r{line}\x1b[K");
                        last_line = line;
                    }
                })?;
                eprintln!();
            }
            Ok(())
        }
        "remove" => {
            for id in args[1..].iter().filter(|a| !a.starts_with('-')) {
                ctx.store.remove(id)?;
                println!("Removed {id}");
            }
            Ok(())
        }
        "dir" => {
            println!("{}", ctx.store.models_dir().display());
            Ok(())
        }
        other => Err(KotobaError::InvalidInput(format!(
            "unknown models subcommand '{other}'"
        ))),
    }
}

fn cmd_detect(ctx: &Ctx, args: &[String]) -> Result<()> {
    let path = args
        .first()
        .ok_or_else(|| KotobaError::InvalidInput("usage: kotoba detect <audio-file>".into()))?;
    let ff = Ffmpeg::discover()?;
    let pcm = ff.decode_pcm(Path::new(path), None, |_| {})?;
    let lid = LidEngine::load(&ctx.store, 0)?;
    let candidates = ctx.store.candidate_languages();
    if candidates.is_empty() {
        return Err(KotobaError::NoAsrModel("auto".into()));
    }
    let ranked = lid.ranked(&pcm, &candidates);
    println!("Installed candidates: {}", candidates.join(", "));
    for g in ranked.iter().take(6) {
        println!(
            "  {:<12} {:>6.2}%  {}",
            g.language,
            g.confidence * 100.0,
            languages::display_language(&g.language, "en")
        );
    }
    match lid.detect(&pcm, &candidates) {
        Some(g) => println!("Detected: {} ({:.1}%)", g.language, g.confidence * 100.0),
        None => println!("Detected: no speech / unknown"),
    }
    Ok(())
}

#[derive(Debug)]
struct TranscribeArgs {
    input: String,
    language: String,
    translate_to: Option<String>,
    bilingual: bool,
    beam: u32,
    threads: u32,
    format: ExportFormat,
    out: Option<String>,
    title: Option<String>,
    context: Vec<String>,
    whisper: Option<String>,
    qwen: Option<String>,
    mmproj: Option<String>,
    studio: Option<String>,
    device: String,
    no_history: bool,
    quiet: bool,
}

fn parse_transcribe_args(args: &[String]) -> Result<TranscribeArgs> {
    let mut input = None;
    let mut language = "auto".to_string();
    let mut translate_to = None;
    let mut bilingual = false;
    let mut beam = 4;
    let mut threads = 0;
    let mut format = ExportFormat::Srt;
    let mut out = None;
    let mut title = None;
    let mut context = Vec::new();
    let mut whisper = None;
    let mut qwen = None;
    let mut mmproj = None;
    let mut studio = None;
    let mut device = String::from("auto");
    let mut no_history = false;
    let mut quiet = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--language" | "-l" => language = arg_value(args, &mut i)?,
            "--to" | "-t" => translate_to = Some(arg_value(args, &mut i)?),
            "--bilingual" => bilingual = true,
            "--beam" => {
                beam = arg_value(args, &mut i)?
                    .parse()
                    .map_err(|_| KotobaError::InvalidInput("invalid --beam".into()))?
            }
            "--threads" => {
                threads = arg_value(args, &mut i)?
                    .parse()
                    .map_err(|_| KotobaError::InvalidInput("invalid --threads".into()))?
            }
            "--format" | "-f" => {
                format = match arg_value(args, &mut i)?.to_lowercase().as_str() {
                    "srt" => ExportFormat::Srt,
                    "vtt" => ExportFormat::Vtt,
                    "txt" => ExportFormat::Txt,
                    "json" => ExportFormat::Json,
                    other => {
                        return Err(KotobaError::InvalidInput(format!(
                            "unknown format '{other}'"
                        )))
                    }
                }
            }
            "--out" | "-o" => out = Some(arg_value(args, &mut i)?),
            "--title" => title = Some(arg_value(args, &mut i)?),
            "--whisper" => whisper = Some(arg_value(args, &mut i)?),
            "--qwen" => qwen = Some(arg_value(args, &mut i)?),
            "--mmproj" => mmproj = Some(arg_value(args, &mut i)?),
            "--studio" => studio = Some(arg_value(args, &mut i)?),
            "--device" => device = arg_value(args, &mut i)?,
            "--context" => context.push(arg_value(args, &mut i)?),
            "--no-history" => no_history = true,
            "--quiet" | "-q" => quiet = true,
            other if other.starts_with('-') => {
                return Err(KotobaError::InvalidInput(format!(
                    "unknown option '{other}'"
                )))
            }
            other => {
                if input.is_some() {
                    return Err(KotobaError::InvalidInput(format!(
                        "unexpected argument '{other}'"
                    )));
                }
                input = Some(other.to_string());
            }
        }
        i += 1;
    }
    let input = input.ok_or_else(|| {
        KotobaError::InvalidInput("usage: kotoba transcribe <media-file> [options]".into())
    })?;
    if qwen.is_some() && whisper.is_some() {
        return Err(KotobaError::InvalidInput(
            "--qwen and --whisper cannot be combined".into(),
        ));
    }
    if mmproj.is_some() && qwen.is_none() {
        return Err(KotobaError::InvalidInput("--mmproj requires --qwen".into()));
    }
    Ok(TranscribeArgs {
        input,
        language,
        translate_to,
        bilingual,
        beam,
        threads,
        format,
        out,
        title,
        context,
        studio,
        whisper,
        qwen,
        mmproj,
        device,
        no_history,
        quiet,
    })
}

const RETRANSLATE_USAGE: &str = "usage: kotoba retranslate <transcript.json> --to <lang> [--studio <absolute.gguf>] [--device <auto|cpu|gpu>] [--context <phrase>]... [--quiet]";

#[derive(Debug)]
struct RetranslateArgs {
    input: String,
    target: String,
    studio: Option<String>,
    device: String,
    context: Vec<String>,
    quiet: bool,
}

fn parse_retranslate_args(args: &[String]) -> Result<RetranslateArgs> {
    let mut input = None;
    let mut target = None;
    let mut studio = None;
    let mut device = "auto".to_string();
    let mut context = Vec::new();
    let mut quiet = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--to" | "-t" => target = Some(arg_value(args, &mut i)?),
            "--studio" => studio = Some(arg_value(args, &mut i)?),
            "--device" => device = arg_value(args, &mut i)?,
            "--context" => context.push(arg_value(args, &mut i)?),
            "--quiet" | "-q" => quiet = true,
            other if other.starts_with('-') => {
                return Err(KotobaError::InvalidInput(format!(
                    "unknown option '{other}' for retranslate\n{RETRANSLATE_USAGE}"
                )))
            }
            other => {
                if input.is_some() {
                    return Err(KotobaError::InvalidInput(format!(
                        "unexpected argument '{other}'\n{RETRANSLATE_USAGE}"
                    )));
                }
                input = Some(other.to_string());
            }
        }
        i += 1;
    }
    let input = input.ok_or_else(|| KotobaError::InvalidInput(RETRANSLATE_USAGE.into()))?;
    let target = target
        .ok_or_else(|| KotobaError::InvalidInput(format!("missing --to\n{RETRANSLATE_USAGE}")))?;
    if !matches!(device.as_str(), "auto" | "cpu" | "gpu") {
        return Err(KotobaError::InvalidInput(format!(
            "invalid --device '{}' (expected auto, cpu or gpu)",
            device
        )));
    }
    if studio.is_none() && !context.is_empty() {
        return Err(KotobaError::InvalidInput(
            "--context requires --studio in retranslate".into(),
        ));
    }
    if studio.is_none() && device != "auto" {
        return Err(KotobaError::InvalidInput(
            "--device requires --studio in retranslate".into(),
        ));
    }
    Ok(RetranslateArgs {
        input,
        target,
        studio,
        device,
        context,
        quiet,
    })
}

fn validate_retranslate_target(transcript_language: &str, requested: &str) -> Result<String> {
    let target = languages::translation_code(requested);
    if target.is_empty() || target == "none" {
        return Err(KotobaError::InvalidInput(
            "specify a target language with --to".into(),
        ));
    }
    if target == languages::translation_code(transcript_language) {
        return Err(KotobaError::InvalidInput(format!(
            "target language '{requested}' matches the transcript language '{transcript_language}'"
        )));
    }
    Ok(target)
}

fn transcribe_pipeline(ctx: &Ctx, a: &TranscribeArgs) -> Result<Transcript> {
    let ff = Ffmpeg::discover()?;
    let path = Path::new(&a.input);
    let media = ff.probe(path)?;
    if !a.quiet {
        eprintln!(
            "Media: {} ({}, {}, audio {}, {} ms)",
            media.file_name,
            if media.has_video { "video" } else { "audio" },
            media.format,
            media.audio_codec.clone().unwrap_or_default(),
            media.duration_ms
        );
    }
    let options = TranscribeOptions {
        language: LanguageMode::parse(&a.language),
        beam: a.beam,
        threads: a.threads,
        context_phrases: if a.studio.is_some() {
            kotoba_core::studio::hotwords(&a.context)
        } else {
            a.context.clone()
        },
    };
    let cancel = AtomicBool::new(false);
    let started = Instant::now();
    let mut report = |frac: f32| {
        if !a.quiet {
            eprint!("\rTranscribing… {:.0}%", frac * 100.0);
        }
    };
    let blocks = ff.pcm_blocks(path)?;
    let outcome = if let Some(model) = &a.whisper {
        kotoba_core::whisper::transcribe(
            Path::new(model),
            &a.device,
            blocks,
            media.duration_ms,
            &options,
            &cancel,
            &mut report,
        )?
    } else if let Some(model) = &a.qwen {
        kotoba_core::qwen_asr::transcribe(
            Path::new(model),
            a.mmproj.as_deref().map(Path::new),
            &a.device,
            &ctx.store,
            blocks,
            media.duration_ms,
            &options,
            &cancel,
            &mut report,
        )?
    } else {
        kotoba_core::asr::transcribe_blocks(
            &ctx.store,
            blocks,
            media.duration_ms,
            &options,
            &cancel,
            &mut report,
        )?
    };
    if !a.quiet {
        eprintln!(
            "\rTranscribed {} segments in {:?} (RTF {:.3}, model load {} ms)",
            outcome.segments.len(),
            started.elapsed(),
            outcome.stats.real_time_factor,
            outcome.stats.model_load_ms.unwrap_or(0)
        );
    }
    let mut transcript = Transcript::new(
        a.title.clone().unwrap_or_else(|| media.file_name.clone()),
        SourceKind::File,
        outcome.language.clone(),
    );
    transcript.media_path = Some(media.path.clone());
    transcript.duration_ms = media.duration_ms.max(outcome.stats.audio_duration_ms);
    transcript.media = Some(media);
    transcript.detected_language = outcome.detected_language.clone();
    transcript.language_confidence = outcome.language_confidence;
    transcript.model_id = Some(outcome.model_id.clone());
    transcript.segments = outcome.segments;
    transcript.stats = Some(outcome.stats);

    if let Some(target) = &a.translate_to {
        let req = TranslationRequest {
            target,
            studio: a.studio.as_deref(),
            device: &a.device,
            context: &a.context,
            bilingual: a.bilingual,
            quiet: a.quiet,
        };
        translate_transcript(ctx, &mut transcript, &req, &cancel)?;
    }
    if !a.no_history {
        let history = ctx.history()?;
        history.save(&transcript)?;
    }
    Ok(transcript)
}

struct TranslationRequest<'a> {
    target: &'a str,
    studio: Option<&'a str>,
    device: &'a str,
    context: &'a [String],
    bilingual: bool,
    quiet: bool,
}

fn translate_transcript(
    ctx: &Ctx,
    transcript: &mut Transcript,
    req: &TranslationRequest<'_>,
    cancel: &AtomicBool,
) -> Result<()> {
    let target = kotoba_core::languages::translation_code(req.target);
    if target != kotoba_core::languages::translation_code(&transcript.language) {
        let t0 = Instant::now();
        let progress = |done: usize, total: usize| {
            if !req.quiet {
                eprint!("\rTranslating… {done}/{total}");
            }
        };
        let used = if let Some(model) = req.studio {
            kotoba_core::studio::Studio {
                model: Path::new(model),
                device: req.device,
                terms: req.context,
            }
            .translate(
                &mut transcript.segments,
                &transcript.language,
                &target,
                cancel,
                progress,
            )?
        } else {
            let engine = TranslationEngine::new(
                ctx.store.clone(),
                TranslationConfig::from(&ctx.settings().translation),
            );
            engine.check_route(&transcript.language, &target)?;
            engine.translate_segments(
                &mut transcript.segments,
                &transcript.language,
                &target,
                Some(cancel),
                progress,
            )?
        };
        if !req.quiet {
            eprintln!("\rTranslated in {:?} using {:?}", t0.elapsed(), used);
        }
        transcript.target_language = Some(target);
        transcript.translated = true;
        transcript.bilingual = req.bilingual;
        transcript.translation_models = used;
        if let Some(stats) = transcript.stats.as_mut() {
            stats.translation_ms = Some(t0.elapsed().as_millis() as u64);
        }
    }
    Ok(())
}

fn retranslate_transcript(
    ctx: &Ctx,
    a: &RetranslateArgs,
    mut transcript: Transcript,
    cancel: &AtomicBool,
) -> Result<Transcript> {
    let target = validate_retranslate_target(&transcript.language, &a.target)?;
    for segment in &mut transcript.segments {
        segment.translation = None;
    }
    let req = TranslationRequest {
        target: &target,
        studio: a.studio.as_deref(),
        device: &a.device,
        context: &a.context,
        bilingual: true,
        quiet: a.quiet,
    };
    translate_transcript(ctx, &mut transcript, &req, cancel)?;
    Ok(transcript)
}

fn cmd_retranslate(ctx: &Ctx, args: &[String]) -> Result<()> {
    let a = parse_retranslate_args(args)?;
    let data = std::fs::read(&a.input)?;
    let transcript: Transcript = serde_json::from_slice(&data)?;
    let transcript = retranslate_transcript(ctx, &a, transcript, &AtomicBool::new(false))?;
    println!("{}", format_json(&transcript, ContentMode::Bilingual)?);
    Ok(())
}

fn cmd_transcribe(ctx: &Ctx, args: &[String]) -> Result<()> {
    let a = parse_transcribe_args(args)?;
    let transcript = transcribe_pipeline(ctx, &a)?;
    let mode = if transcript.translated {
        if a.bilingual {
            ContentMode::Bilingual
        } else {
            ContentMode::Source
        }
    } else {
        ContentMode::Source
    };
    if a.format == ExportFormat::Json && a.out.is_none() {
        println!("{}", format_json(&transcript, mode)?);
        return Ok(());
    }
    let out_path = match &a.out {
        Some(p) => PathBuf::from(p),
        None => {
            let stem = Path::new(&a.input)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("transcript");
            PathBuf::from(format!("{stem}.{}", a.format.extension()))
        }
    };
    export_to_file(&transcript, a.format, mode, &out_path)?;
    println!(
        "Wrote {} ({} segments, language {}{})",
        out_path.display(),
        transcript.segments.len(),
        transcript.language,
        transcript
            .target_language
            .as_ref()
            .map(|t| format!(" → {t}"))
            .unwrap_or_default()
    );
    Ok(())
}

fn cmd_translate(ctx: &Ctx, args: &[String]) -> Result<()> {
    let mut text: Option<String> = None;
    let mut from: Option<String> = None;
    let mut to: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--from" => from = Some(arg_value(args, &mut i)?),
            "--to" => to = Some(arg_value(args, &mut i)?),
            other if other.starts_with('-') => {
                return Err(KotobaError::InvalidInput(format!(
                    "unknown option '{other}'"
                )))
            }
            other => text = Some(other.to_string()),
        }
        i += 1;
    }
    let text = text.ok_or_else(|| {
        KotobaError::InvalidInput("usage: kotoba translate <text> --from <lang> --to <lang>".into())
    })?;
    let from = from.ok_or_else(|| KotobaError::InvalidInput("missing --from".into()))?;
    let to = to.ok_or_else(|| KotobaError::InvalidInput("missing --to".into()))?;
    let settings = ctx.settings();
    let engine = TranslationEngine::new(
        ctx.store.clone(),
        TranslationConfig::from(&settings.translation),
    );
    let out = engine.translate(&text, &from, &to)?;
    println!("{}", out.text);
    eprintln!(
        "[{} ms{}; packs: {}]",
        out.elapsed_ms,
        if out.cached { ", cached" } else { "" },
        if out.packs_used.is_empty() {
            "none".into()
        } else {
            out.packs_used.join(", ")
        }
    );
    Ok(())
}

fn cmd_burn(ctx: &Ctx, args: &[String]) -> Result<()> {
    let positional: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    if positional.len() < 3 {
        return Err(KotobaError::InvalidInput("usage: kotoba burn <video> <transcript.json> <output> [--mode bilingual|source|translation]".into()));
    }
    let mode = match args
        .iter()
        .position(|a| a == "--mode")
        .and_then(|i| args.get(i + 1))
        .map(|s| s.as_str())
    {
        Some("source") => ContentMode::Source,
        Some("translation") => ContentMode::Translation,
        _ => ContentMode::Bilingual,
    };
    let input = Path::new(positional[0]);
    let transcript: Transcript = serde_json::from_str(&std::fs::read_to_string(positional[1])?)?;
    let output = Path::new(positional[2]);
    let _ = ctx;
    let ff = Ffmpeg::discover()?;
    let options = BurnOptions {
        container: VideoContainer::from_extension(positional[2]),
        content_mode: mode,
        ..BurnOptions::default()
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let started = Instant::now();
    let out = ff.burn_subtitles(
        input,
        output,
        &transcript,
        &SubtitleStyle::default(),
        &options,
        Some(cancel),
        |p| {
            eprint!("\rEncoding… {:.0}%", p * 100.0);
        },
    )?;
    eprintln!("\rWrote {} in {:?}", out.display(), started.elapsed());
    Ok(())
}

fn cmd_bench(ctx: &Ctx, args: &[String]) -> Result<()> {
    let mut files: Vec<String> = Vec::new();
    let mut language = "auto".to_string();
    let mut to: Option<String> = None;
    let mut repeat: usize = 1;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--language" | "-l" => language = arg_value(args, &mut i)?,
            "--to" => to = Some(arg_value(args, &mut i)?),
            "--repeat" => {
                repeat = arg_value(args, &mut i)?
                    .parse()
                    .map_err(|_| KotobaError::InvalidInput("invalid --repeat".into()))?
            }
            other if other.starts_with('-') => {
                return Err(KotobaError::InvalidInput(format!(
                    "unknown option '{other}'"
                )))
            }
            other => files.push(other.to_string()),
        }
        i += 1;
    }
    if files.is_empty() {
        return Err(KotobaError::InvalidInput(
            "usage: kotoba bench <media-file>... [--language auto] [--to <lang>] [--repeat N]"
                .into(),
        ));
    }
    let ff = Ffmpeg::discover()?;
    let settings = ctx.settings();
    let mut tcfg = TranslationConfig::from(&settings.translation);
    // Cached repeats would report ~0 ms; benchmarks measure cold translation.
    tcfg.cache_enabled = false;
    let engine = TranslationEngine::new(ctx.store.clone(), tcfg);
    println!(
        "file\taudio_s\tdecode_ms\tasr_ms\tload_ms\trtf\tsegments\twords\ttranslate_ms\tmodel"
    );
    for file in &files {
        let path = Path::new(file);
        let media = ff.probe(path)?;
        let t_decode = Instant::now();
        let pcm = ff.decode_pcm(path, None, |_| {})?;
        let decode_ms = t_decode.elapsed().as_millis();
        let audio_s = pcm.len() as f64 / 16000.0;
        let mut best_asr = u64::MAX;
        let mut load_ms = 0u64;
        let mut segments = 0usize;
        let mut words = 0usize;
        let mut language_used = String::new();
        let mut translation_ms: Option<u64> = None;
        let mut model_id = String::new();
        for _ in 0..repeat.max(1) {
            let options = TranscribeOptions {
                language: LanguageMode::parse(&language),
                beam: 4,
                threads: 0,
                context_phrases: Vec::new(),
            };
            let cancel = AtomicBool::new(false);
            let t0 = Instant::now();
            let outcome = transcribe_pcm(&ctx.store, &pcm, &options, &cancel, &mut |_| {})?;
            let ms = t0.elapsed().as_millis() as u64;
            best_asr = best_asr.min(ms);
            load_ms = outcome.stats.model_load_ms.unwrap_or(0);
            segments = outcome.segments.len();
            words = outcome.stats.words;
            language_used = outcome.language.clone();
            model_id = outcome.model_id.clone();
            if let Some(target) = &to {
                if kotoba_core::languages::translation_code(target)
                    != kotoba_core::languages::translation_code(&language_used)
                {
                    let mut segs: Vec<Segment> = outcome.segments.clone();
                    let t1 = Instant::now();
                    engine.translate_segments(
                        &mut segs,
                        &language_used,
                        target,
                        None,
                        |_, _| {},
                    )?;
                    translation_ms = Some(t1.elapsed().as_millis() as u64);
                }
            }
        }
        let rtf = best_asr as f64 / (audio_s * 1000.0).max(1.0);
        println!(
            "{}\t{:.2}\t{}\t{}\t{}\t{:.3}\t{}\t{}\t{}\t{}",
            media.file_name,
            audio_s,
            decode_ms,
            best_asr,
            load_ms,
            rtf,
            segments,
            words,
            translation_ms
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".into()),
            model_id
        );
        let _ = &language_used;
    }
    // Touch AsrRuntime to keep the symbol referenced in docs builds.
    let _ = std::mem::size_of::<AsrRuntime>();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn retranslate_parses_minimal_arguments() {
        let a = parse_retranslate_args(&args(&["in.json", "--to", "fr"])).unwrap();
        assert_eq!(a.input, "in.json");
        assert_eq!(a.target, "fr");
        assert_eq!(a.studio, None);
        assert_eq!(a.device, "auto");
        assert!(a.context.is_empty());
        assert!(!a.quiet);
    }

    #[test]
    fn retranslate_parses_studio_options() {
        let a = parse_retranslate_args(&args(&[
            "--studio",
            "/models/chat.gguf",
            "in.json",
            "--to",
            "fr",
            "--device",
            "cpu",
            "--context",
            "板取裕二=Yuji Itadori",
            "--context",
            "少な=Sukuna",
            "-q",
        ]))
        .unwrap();
        assert_eq!(a.input, "in.json");
        assert_eq!(a.target, "fr");
        assert_eq!(a.studio.as_deref(), Some("/models/chat.gguf"));
        assert_eq!(a.device, "cpu");
        assert_eq!(
            a.context,
            [
                "板取裕二=Yuji Itadori".to_string(),
                "少な=Sukuna".to_string()
            ]
        );
        assert!(a.quiet);
    }

    #[test]
    fn retranslate_requires_input_and_target() {
        for empty in [args(&[]), args(&["--to", "fr"]), args(&["in.json"])] {
            let err = parse_retranslate_args(&empty).unwrap_err();
            assert_eq!(err.code(), "invalid_input");
            assert!(err.to_string().contains("retranslate"));
            assert!(err.to_string().contains("usage: kotoba retranslate"));
        }
    }

    #[test]
    fn retranslate_rejects_asr_and_output_options() {
        for flag in [
            "--format",
            "--out",
            "--language",
            "--whisper",
            "--title",
            "--beam",
            "--threads",
            "--bilingual",
            "--no-history",
        ] {
            let err = parse_retranslate_args(&args(&["in.json", "--to", "fr", flag])).unwrap_err();
            assert_eq!(err.code(), "invalid_input");
            assert!(err
                .to_string()
                .contains(&format!("unknown option '{flag}'")));
        }
    }

    #[test]
    fn retranslate_scopes_studio_options() {
        let err = parse_retranslate_args(&args(&["in.json", "--to", "fr", "--context", "a=b"]))
            .unwrap_err();
        assert!(err.to_string().contains("--context requires --studio"));
        let err = parse_retranslate_args(&args(&["in.json", "--to", "fr", "--device", "cpu"]))
            .unwrap_err();
        assert!(err.to_string().contains("--device requires --studio"));
        let err = parse_retranslate_args(&args(&[
            "in.json",
            "--to",
            "fr",
            "--studio",
            "/models/chat.gguf",
            "--device",
            "tpu",
        ]))
        .unwrap_err();
        assert!(err.to_string().contains("invalid --device"));

        let ok = parse_retranslate_args(&args(&[
            "in.json",
            "--to",
            "fr",
            "--studio",
            "/models/chat.gguf",
            "--device",
            "gpu",
            "--context",
            "a=b",
        ]))
        .unwrap();
        assert_eq!(ok.device, "gpu");
        assert_eq!(ok.context, ["a=b"]);
    }

    #[test]
    fn retranslate_rejects_extra_positionals() {
        let err =
            parse_retranslate_args(&args(&["in.json", "other.json", "--to", "fr"])).unwrap_err();
        assert!(err.to_string().contains("unexpected argument 'other.json'"));
    }

    #[test]
    fn retranslate_validates_target_language() {
        assert_eq!(validate_retranslate_target("ja", "fr").unwrap(), "fr");
        assert_eq!(validate_retranslate_target("ja-Hira", "fr").unwrap(), "fr");
        assert_eq!(validate_retranslate_target("fr", "EN").unwrap(), "en");
        for requested in ["", "none", "ja"] {
            let err = validate_retranslate_target("ja", requested).unwrap_err();
            assert_eq!(err.code(), "invalid_input");
        }
        let err = validate_retranslate_target("ja-Hira", "ja").unwrap_err();
        assert!(err.to_string().contains("matches the transcript language"));
    }
    #[test]
    fn transcribe_parses_qwen_options_and_validates_conflicts() {
        let a = parse_transcribe_args(&args(&[
            "clip.wav",
            "--language",
            "ja",
            "--qwen",
            "/models/Qwen3-ASR-1.7B-Q8_0.gguf",
            "--mmproj",
            "/models/mmproj-Qwen3-ASR-1.7B-Q8_0.gguf",
            "--device",
            "gpu",
        ]))
        .unwrap();
        assert_eq!(a.qwen.as_deref(), Some("/models/Qwen3-ASR-1.7B-Q8_0.gguf"));
        assert_eq!(
            a.mmproj.as_deref(),
            Some("/models/mmproj-Qwen3-ASR-1.7B-Q8_0.gguf")
        );
        assert_eq!(a.device, "gpu");
        let err = parse_transcribe_args(&args(&["clip.wav", "--mmproj", "/m.gguf"])).unwrap_err();
        assert!(err.to_string().contains("--mmproj requires --qwen"));
        let err =
            parse_transcribe_args(&args(&["clip.wav", "--qwen", "/q.gguf", "--whisper", "/w"]))
                .unwrap_err();
        assert!(err.to_string().contains("cannot be combined"));
    }
}
