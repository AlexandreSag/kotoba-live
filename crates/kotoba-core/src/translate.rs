//! Local neural machine translation on ONNX Runtime.
//!
//! Two model families are supported, both run fully offline:
//!
//! * **Marian / OPUS-MT** (single language pair, encoder + merged KV-cache decoder),
//! * **M2M100** (multilingual, 100 source and target languages via forced target tokens).
//!
//! Direct packs are used when installed; otherwise a route pivots through English
//! (`fr → en → ja`). Translations are cached per chunk and can be scheduled on CPU or,
//! when the crate is built with `gpu-cuda` / `gpu-directml`, on a GPU execution provider.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use ort::session::builder::GraphOptimizationLevel;
use ort::session::{Session, SessionInputValue};
use ort::value::{DynValue, Tensor};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{KotobaError, Result};
use crate::languages::translation_code;
use crate::models::{ModelCategory, ModelPack, ModelStore};
use crate::text::{chunk_text, polish_translation};

/// Latency / quality trade-off of the local translation engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranslationProfile {
    /// Short cues, immediate partial updates, small decode budget.
    Fast,
    /// Default: balanced cue length and decode budget.
    Balanced,
    /// Wider chunks, larger decode budget, partial translations debounced until
    /// the live cue settles.
    Quality,
}

impl TranslationProfile {
    pub fn parse(value: &str) -> Self {
        match value {
            "fast" => Self::Fast,
            "quality" => Self::Quality,
            _ => Self::Balanced,
        }
    }

    /// Time a live partial translation waits for the cue to stop changing.
    pub fn partial_debounce_ms(self) -> u64 {
        match self {
            Self::Quality => 120,
            _ => 0,
        }
    }

    /// Shortest partial cue worth translating.
    pub fn min_partial_chars(self) -> usize {
        match self {
            Self::Fast => 3,
            Self::Balanced => 4,
            Self::Quality => 6,
        }
    }

    /// Scale applied to the subtitle cue character limit.
    pub fn cue_scale(self) -> f32 {
        match self {
            Self::Fast => 0.8,
            Self::Balanced => 1.0,
            Self::Quality => 1.15,
        }
    }

    fn max_new_factor(self) -> f32 {
        match self {
            Self::Fast => 1.5,
            Self::Balanced => 2.0,
            Self::Quality => 2.8,
        }
    }

    fn max_new_cap(self) -> usize {
        match self {
            Self::Fast => 160,
            Self::Balanced => 240,
            Self::Quality => 320,
        }
    }

    fn chunk_scale(self) -> f32 {
        match self {
            Self::Fast => 0.7,
            Self::Balanced => 1.0,
            Self::Quality => 1.4,
        }
    }
}

/// Translation engine configuration (mirrors `TranslationSettings`).
#[derive(Debug, Clone)]
pub struct TranslationConfig {
    /// `fast`, `balanced` or `quality`.
    pub profile: String,
    /// `auto`, `cpu` or `gpu`.
    pub device: String,
    /// Worker threads (0 = automatic).
    pub threads: u32,
    /// Maximum characters per translated chunk.
    pub max_chars_per_chunk: u32,
    pub cache_enabled: bool,
}

impl Default for TranslationConfig {
    fn default() -> Self {
        Self {
            profile: "balanced".into(),
            device: "auto".into(),
            threads: 0,
            max_chars_per_chunk: 180,
            cache_enabled: true,
        }
    }
}

impl TranslationConfig {
    pub fn profile(&self) -> TranslationProfile {
        TranslationProfile::parse(&self.profile)
    }
}

impl From<&crate::settings::TranslationSettings> for TranslationConfig {
    fn from(s: &crate::settings::TranslationSettings) -> Self {
        Self {
            profile: s.profile.clone(),
            device: s.device.clone(),
            threads: s.threads,
            max_chars_per_chunk: s.max_chars_per_chunk,
            cache_enabled: s.cache_enabled,
        }
    }
}

/// Static description of what the compiled engine can use.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationCapabilities {
    /// `Some("cuda")` / `Some("directml")` when GPU execution providers are compiled in.
    pub gpu_backend: Option<String>,
    pub cpu_threads: usize,
    /// Engine version of the linked ONNX Runtime.
    pub runtime: String,
}

/// A translated string with provenance and timing.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslatedText {
    pub text: String,
    pub packs_used: Vec<String>,
    pub cached: bool,
    pub elapsed_ms: u64,
}

enum EngineKind {
    Marian,
    M2M100,
}

struct ModelParams {
    start_id: i64,
    eos_id: i64,
    vocab_size: usize,
    heads: usize,
    head_dim: usize,
    n_layers: usize,
    max_positions: usize,
    /// Tokens forbidden during decoding (pad / start / bad_words_ids).
    bad_ids: Vec<i64>,
}

struct LoadedSession {
    engine: EngineKind,
    src_lang: String,
    tgt_lang: String,
    tokenizer: tokenizers::Tokenizer,
    encoder: Session,
    decoder: Session,
    params: ModelParams,
    encoder_needs_hidden: bool,
    decoder_has_cache_branch: bool,
    present_names: Vec<String>,
    m2m_lang_tokens: HashMap<String, i64>,
    profile: TranslationProfile,
}

fn translation_err(msg: impl Into<String>) -> KotobaError {
    KotobaError::Translation(msg.into())
}

fn ort_err(context: &str) -> impl FnOnce(ort::Error) -> KotobaError + '_ {
    move |e| KotobaError::Translation(format!("{context}: {e}"))
}

fn shared_env() -> Result<ort::environment::Environment> {
    static ENV: OnceLock<ort::environment::Environment> = OnceLock::new();
    if let Some(env) = ENV.get() {
        return Ok(env.clone());
    }
    let mut builder = ort::init().with_name("Kotoba Live");
    // Opt-in runtime diagnostics: `KOTOBA_ORT_LOG=1` streams ONNX Runtime verbose logs
    // (execution provider registration, node placement, graph optimisations) to stderr.
    if std::env::var_os("KOTOBA_ORT_LOG").is_some() {
        builder = builder.with_logger(Arc::new(
            |level: ort::logging::LogLevel,
             category: &str,
             id: &str,
             code_location: &str,
             message: &str| {
                eprintln!(
                    "[ort {level:?}] {category} ({id}) {code_location}: {}",
                    message.trim_end()
                );
            },
        ));
    }
    let env = builder
        .build()
        .map_err(|e| translation_err(format!("ONNX Runtime init: {e}")))?;
    let _ = ENV.set(env.clone());
    Ok(env)
}

/// Version of the ONNX Runtime prebuilt bundle linked through `ort` (pinned in
/// `Cargo.toml`; `ort-sys` downloads the matching pyke.io 1.31.0 archive).
const ORT_RUNTIME: &str = "ONNX Runtime 1.31.0 (ort 2.0.0-rc.15)";

/// Capabilities of the linked ONNX Runtime build.
pub fn capabilities() -> TranslationCapabilities {
    #[cfg(feature = "gpu-cuda")]
    let gpu = Some("cuda".to_string());
    #[cfg(all(feature = "gpu-directml", not(feature = "gpu-cuda")))]
    let gpu = Some("directml".to_string());
    #[cfg(not(any(feature = "gpu-cuda", feature = "gpu-directml")))]
    let gpu = None;
    TranslationCapabilities {
        gpu_backend: gpu,
        cpu_threads: crate::asr::auto_threads(),
        runtime: ORT_RUNTIME.to_string(),
    }
}

/// Set once a GPU execution provider fails to start, so `auto` sessions after the first
/// failure go straight to the CPU instead of paying the failed initialisation again.
static GPU_UNAVAILABLE: AtomicBool = AtomicBool::new(false);

/// Decide how a translation session should pick its execution hardware.
///
/// Returns `(try_gpu, allow_cpu_fallback)`:
/// * `auto` uses the GPU whenever this build ships a GPU provider; if the provider
///   cannot start (no compatible GPU, driver issue) the session silently runs on CPU.
/// * `gpu` requires the GPU provider and surfaces its error.
/// * `cpu` (and the default) never requests a GPU provider.
fn resolve_device(requested: &str, gpu_compiled: bool) -> (bool, bool) {
    match requested {
        "gpu" => (gpu_compiled, false),
        "cpu" => (false, false),
        _ => (gpu_compiled, gpu_compiled),
    }
}

/// ONNX Runtime intra-op threads for a session. On a GPU provider only the
/// quantized fallback ops (`MatMulInteger` / `DynamicQuantizeLinear` on CUDA) and
/// graph I/O run on the CPU, so their pool is capped at 4 threads to leave cores
/// free for the live recogniser instead of oversubscribing next to the ASR threads.
fn session_intra_threads(threads: usize, device: &str) -> usize {
    if device == "gpu" {
        threads.clamp(1, 4)
    } else {
        threads.max(1)
    }
}

fn build_session(path: &std::path::Path, threads: usize, device: &str) -> Result<Session> {
    let env = shared_env()?;
    let intra = session_intra_threads(threads, device);
    let mut builder = Session::builder(&env)
        .map_err(|e| translation_err(format!("session builder: {e}")))?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|e| translation_err(format!("optimization level: {e}")))?
        .with_intra_threads(intra)
        .map_err(|e| translation_err(format!("threads: {e}")))?
        .with_inter_threads(1)
        .map_err(|e| translation_err(format!("inter threads: {e}")))?;

    let want_gpu = device != "cpu";
    #[cfg(feature = "gpu-cuda")]
    if want_gpu {
        builder = builder
            .with_execution_providers([ort::ep::CUDA::default().build().error_on_failure()])
            .map_err(|e| translation_err(format!("CUDA execution provider: {e}")))?;
    }
    #[cfg(feature = "gpu-directml")]
    if want_gpu {
        builder = builder
            .with_execution_providers([ort::ep::DirectML::default().build().error_on_failure()])
            .map_err(|e| translation_err(format!("DirectML execution provider: {e}")))?;
    }
    #[cfg(not(any(feature = "gpu-cuda", feature = "gpu-directml")))]
    let _ = want_gpu;

    builder
        .commit_from_file(path)
        .map_err(|e| translation_err(format!("cannot load {}: {e}", path.display())))
}

fn json_i64(v: &Value, key: &str) -> Option<i64> {
    match v.get(key) {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(Value::String(s)) => s.parse::<i64>().ok(),
        _ => None,
    }
}

fn parse_params(config: &Value, is_m2m: bool) -> Result<ModelParams> {
    let start_id = json_i64(config, "decoder_start_token_id").unwrap_or(if is_m2m { 2 } else { 0 });
    let eos_id = json_i64(config, "eos_token_id").unwrap_or(0);
    let pad_id = json_i64(config, "pad_token_id").unwrap_or(if is_m2m { 1 } else { start_id });
    let vocab_size = json_i64(config, "vocab_size").unwrap_or(0).max(1) as usize;
    let heads = json_i64(config, "decoder_attention_heads")
        .unwrap_or(8)
        .max(1) as usize;
    let d_model = json_i64(config, "d_model").unwrap_or(512).max(1) as usize;
    let n_layers = json_i64(config, "decoder_layers").unwrap_or(6).max(1) as usize;
    let max_positions = json_i64(config, "max_position_embeddings")
        .unwrap_or(512)
        .max(32) as usize;
    let mut bad_ids = vec![pad_id];
    if is_m2m {
        bad_ids.push(0); // <s>
    } else if start_id != eos_id {
        bad_ids.push(start_id);
    }
    if let Some(arr) = config.get("bad_words_ids").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(first) = item
                .as_array()
                .and_then(|a| a.first())
                .and_then(|v| v.as_i64())
            {
                if !bad_ids.contains(&first) {
                    bad_ids.push(first);
                }
            }
        }
    }
    Ok(ModelParams {
        start_id,
        eos_id,
        vocab_size,
        heads,
        head_dim: (d_model / heads).max(1),
        n_layers,
        max_positions,
        bad_ids,
    })
}

/// Prepare a tokenizer.json for the `tokenizers` crate and Marian/M2M conventions.
///
/// * `Precompiled` normalizers with a null char map are replaced by a no-op,
/// * `post_processor` templates are removed (special tokens are added explicitly),
/// * broken BPE merges whose tokens are absent from the vocabulary are dropped
///   (some exported M2M100 tokenizers contain a handful of stale merges).
fn patch_tokenizer_json(raw: &str, m2m: bool) -> Result<String> {
    let mut doc: Value =
        serde_json::from_str(raw).map_err(|e| translation_err(format!("tokenizer.json: {e}")))?;
    if let Some(obj) = doc.as_object_mut() {
        obj.insert("post_processor".into(), Value::Null);
        let fix_normalizer = |norm: &mut Value| {
            if norm.get("type").and_then(|t| t.as_str()) == Some("Precompiled")
                && norm
                    .get("precompiled_charsmap")
                    .map(|v| v.is_null())
                    .unwrap_or(true)
            {
                *norm = serde_json::json!({"type": "Sequence", "normalizers": []});
            }
        };
        if let Some(norm) = obj.get_mut("normalizer") {
            fix_normalizer(norm);
            if let Some(seq) = norm.get_mut("normalizers").and_then(|n| n.as_array_mut()) {
                for item in seq.iter_mut() {
                    fix_normalizer(item);
                }
            }
        }
        if m2m {
            if let Some(model) = obj.get_mut("model").and_then(|m| m.as_object_mut()) {
                if let Some(vocab) = model.get("vocab").and_then(|v| v.as_object()) {
                    let known: std::collections::HashSet<String> = vocab.keys().cloned().collect();
                    if let Some(merges) = model.get_mut("merges").and_then(|m| m.as_array_mut()) {
                        merges.retain(|m| {
                            let (a, b): (String, String) = match m {
                                Value::String(s) => {
                                    let mut parts = s.splitn(2, ' ');
                                    (
                                        parts.next().unwrap_or("").to_string(),
                                        parts.next().unwrap_or("").to_string(),
                                    )
                                }
                                Value::Array(arr) => {
                                    let a = arr
                                        .first()
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("")
                                        .to_string();
                                    let b = arr
                                        .get(1)
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("")
                                        .to_string();
                                    (a, b)
                                }
                                _ => (String::new(), String::new()),
                            };
                            let merged = format!("{a}{b}");
                            known.contains(&a) && known.contains(&b) && known.contains(&merged)
                        });
                    }
                }
            }
        }
    }
    serde_json::to_string(&doc)
        .map_err(|e| translation_err(format!("tokenizer.json serialize: {e}")))
}

fn collect_m2m_lang_tokens(raw: &str) -> HashMap<String, i64> {
    let mut out = HashMap::new();
    if let Ok(doc) = serde_json::from_str::<Value>(raw) {
        if let Some(added) = doc.get("added_tokens").and_then(|v| v.as_array()) {
            for token in added {
                if let (Some(content), Some(id)) = (
                    token.get("content").and_then(|v| v.as_str()),
                    token.get("id").and_then(|v| v.as_i64()),
                ) {
                    if content.starts_with("__") && content.ends_with("__") && content.len() >= 6 {
                        let code = &content[2..content.len() - 2];
                        out.insert(code.to_string(), id);
                    }
                }
            }
        }
    }
    out
}

impl LoadedSession {
    fn load(store: &ModelStore, pack: &ModelPack, config: &TranslationConfig) -> Result<Self> {
        let started = Instant::now();
        let engine_name = pack.engine.as_deref().unwrap_or("marian");
        let is_m2m = engine_name == "m2m100";
        let engine = if is_m2m {
            EngineKind::M2M100
        } else {
            EngineKind::Marian
        };
        let dir = store.pack_dir(&pack.id);
        for rel in &pack.runtime_files {
            if !dir.join(rel).exists() {
                return Err(KotobaError::ModelNotInstalled(pack.id.clone()));
            }
        }
        let raw_tok = std::fs::read_to_string(dir.join("tokenizer.json"))
            .map_err(|e| translation_err(format!("tokenizer.json: {e}")))?;
        let patched = patch_tokenizer_json(&raw_tok, is_m2m)?;
        let tokenizer = tokenizers::Tokenizer::from_bytes(patched.as_bytes())
            .map_err(|e| translation_err(format!("tokenizer: {e}")))?;
        let config_json: Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join("config.json"))
                .map_err(|e| translation_err(format!("config.json: {e}")))?,
        )
        .map_err(|e| translation_err(format!("config.json: {e}")))?;
        let params = parse_params(&config_json, is_m2m)?;

        let threads = if config.threads == 0 {
            crate::asr::auto_threads()
        } else {
            config.threads as usize
        };
        let gpu_compiled = capabilities().gpu_backend.is_some();
        let (want_gpu, allow_cpu_fallback) = resolve_device(&config.device, gpu_compiled);
        let skip_gpu = allow_cpu_fallback && GPU_UNAVAILABLE.load(AtomicOrdering::Relaxed);
        let encoder_path = dir.join("onnx/encoder_model_quantized.onnx");
        let decoder_path = dir.join("onnx/decoder_model_merged_quantized.onnx");
        let (encoder, decoder) = if want_gpu && !skip_gpu {
            match (
                build_session(&encoder_path, threads, "gpu"),
                build_session(&decoder_path, threads, "gpu"),
            ) {
                (Ok(encoder), Ok(decoder)) => (encoder, decoder),
                (enc, dec) => {
                    let failure = match (enc, dec) {
                        (Err(e), _) => e,
                        (_, Err(e)) => e,
                        _ => unreachable!("a GPU session is failing in this branch"),
                    };
                    GPU_UNAVAILABLE.store(true, AtomicOrdering::Relaxed);
                    if allow_cpu_fallback {
                        (
                            build_session(&encoder_path, threads, "cpu")?,
                            build_session(&decoder_path, threads, "cpu")?,
                        )
                    } else {
                        let detail = match &failure {
                            KotobaError::Translation(msg) => msg.clone(),
                            other => other.to_string(),
                        };
                        return Err(translation_err(format!(
                            "GPU acceleration is unavailable: {detail}; switch the translation device to Automatic or CPU in Settings"
                        )));
                    }
                }
            }
        } else {
            (
                build_session(&encoder_path, threads, "cpu")?,
                build_session(&decoder_path, threads, "cpu")?,
            )
        };
        let decoder_inputs: Vec<String> = decoder
            .inputs()
            .iter()
            .map(|o| o.name().to_string())
            .collect();
        let encoder_needs_hidden = decoder_inputs.iter().any(|n| n == "encoder_hidden_states");
        let decoder_has_cache_branch = decoder_inputs.iter().any(|n| n == "use_cache_branch");
        let present_names: Vec<String> = decoder
            .outputs()
            .iter()
            .map(|o| o.name().to_string())
            .filter(|n| n.starts_with("present."))
            .collect();
        let m2m_lang_tokens = if is_m2m {
            collect_m2m_lang_tokens(&raw_tok)
        } else {
            HashMap::new()
        };
        if is_m2m {
            let src = pack.source_language.clone().unwrap_or_else(|| "en".into());
            let tgt = pack.target_language.clone().unwrap_or_else(|| "ja".into());
            for lang in [&src, &tgt] {
                if !m2m_lang_tokens.contains_key(lang.as_str()) {
                    return Err(translation_err(format!(
                        "M2M100 tokenizer lacks language token __{lang}__"
                    )));
                }
            }
        }
        let session = Self {
            engine,
            src_lang: pack.source_language.clone().unwrap_or_default(),
            tgt_lang: pack.target_language.clone().unwrap_or_default(),
            tokenizer,
            encoder,
            decoder,
            params,
            encoder_needs_hidden,
            decoder_has_cache_branch,
            present_names,
            m2m_lang_tokens,
            profile: config.profile(),
        };
        let _ = started;
        Ok(session)
    }

    fn encode_source(&self, text: &str) -> Result<Vec<i64>> {
        match self.engine {
            EngineKind::Marian => {
                let enc = self
                    .tokenizer
                    .encode(text, false)
                    .map_err(|e| translation_err(format!("tokenizer encode: {e}")))?;
                let mut ids: Vec<i64> = enc.get_ids().iter().map(|&x| x as i64).collect();
                let limit = self.params.max_positions.saturating_sub(2).max(16);
                if ids.len() >= limit {
                    ids.truncate(limit);
                }
                ids.push(self.params.eos_id);
                Ok(ids)
            }
            EngineKind::M2M100 => {
                let src_id = *self.m2m_lang_tokens.get(&self.src_lang).ok_or_else(|| {
                    translation_err(format!("missing __{}__ token", self.src_lang))
                })?;
                let enc = self
                    .tokenizer
                    .encode(text, false)
                    .map_err(|e| translation_err(format!("tokenizer encode: {e}")))?;
                let mut ids: Vec<i64> = vec![src_id];
                let limit = self.params.max_positions.saturating_sub(4).max(16);
                let body: Vec<i64> = enc
                    .get_ids()
                    .iter()
                    .take(limit)
                    .map(|&x| x as i64)
                    .collect();
                ids.extend(body);
                ids.push(self.params.eos_id);
                Ok(ids)
            }
        }
    }

    fn forced_first_token(&self) -> Option<i64> {
        match self.engine {
            EngineKind::M2M100 => self.m2m_lang_tokens.get(&self.tgt_lang).copied(),
            EngineKind::Marian => None,
        }
    }

    fn max_new_tokens(&self, input_tokens: usize) -> usize {
        let hard_cap = self
            .params
            .max_positions
            .saturating_sub(input_tokens + 4)
            .max(16);
        let profile = self.profile;
        let factor = profile.max_new_factor();
        let heuristic =
            ((input_tokens as f32 * factor) as usize + 16).clamp(24, profile.max_new_cap().max(24));
        heuristic.min(hard_cap)
    }

    /// Greedy decoding with KV cache. Returns the generated token ids (special tokens excluded).
    ///
    /// ONNX Runtime owns the KV cache: the decoder's `present.*` outputs are kept as owned
    /// values and fed back as views on the following step, and the encoder hidden state is
    /// kept the same way. Nothing is copied through Rust buffers on each token step.
    fn generate(&mut self, input_ids: &[i64]) -> Result<Vec<i64>> {
        let seq = input_ids.len();
        let seq_t = Tensor::<i64>::from_array(([1usize, seq], input_ids.to_vec()))
            .map_err(ort_err("encoder input"))?;
        let mask_t = Tensor::<i64>::from_array(([1usize, seq], vec![1i64; seq]))
            .map_err(ort_err("encoder mask"))?;
        let enc_name = self
            .encoder
            .outputs()
            .first()
            .map(|o| o.name().to_string())
            .unwrap_or_else(|| "last_hidden_state".to_string());
        let mut enc_out = self
            .encoder
            .run(ort::inputs!["input_ids" => seq_t, "attention_mask" => mask_t])
            .map_err(ort_err("encoder run"))?;
        let enc_value = enc_out
            .remove(enc_name.as_str())
            .ok_or_else(|| translation_err("encoder produced no output"))?;
        {
            let (enc_shape_ref, _) = enc_value
                .try_extract_tensor::<f32>()
                .map_err(ort_err("encoder output"))?;
            let enc_shape: Vec<usize> = enc_shape_ref.iter().map(|&x| x as usize).collect();
            if enc_shape.len() != 3 || enc_shape[1] != seq {
                return Err(translation_err(format!(
                    "unexpected encoder output shape {enc_shape:?}"
                )));
            }
        }
        drop(enc_out);

        let p = &self.params;
        // First step: merged decoders require zero-filled / dummy past tensors even on the no-cache branch.
        let mut past: Vec<(String, DynValue)> = Vec::with_capacity(p.n_layers * 4);
        for layer in 0..p.n_layers {
            for (suffix, dim) in [
                ("decoder.key", 1usize),
                ("decoder.value", 1usize),
                ("encoder.key", seq),
                ("encoder.value", seq),
            ] {
                let shape = vec![1usize, p.heads, dim, p.head_dim];
                let len: usize = shape.iter().product();
                let tensor = Tensor::<f32>::from_array((shape, vec![0.0f32; len]))
                    .map_err(ort_err("past tensor"))?
                    .into_dyn();
                past.push((format!("past_key_values.{layer}.{suffix}"), tensor));
            }
        }
        past.sort_by(|a, b| a.0.cmp(&b.0));

        let mask_value = Tensor::<i64>::from_array(([1usize, seq], vec![1i64; seq]))
            .map_err(ort_err("decoder mask"))?
            .into_dyn();
        let cache_false = Tensor::<bool>::from_array(([1usize], vec![false]))
            .map_err(ort_err("cache branch"))?
            .into_dyn();
        let cache_true = Tensor::<bool>::from_array(([1usize], vec![true]))
            .map_err(ort_err("cache branch"))?
            .into_dyn();

        let max_new = self.max_new_tokens(seq);
        let mut generated: Vec<i64> = Vec::new();
        let mut all_generated: Vec<i64> = Vec::new(); // includes forced M2M token for n-gram checks
        let mut cur = p.start_id;
        let forced = self.forced_first_token();
        let mut step = 0usize;
        let vocab = p.vocab_size;
        let present_names = self.present_names.clone();

        loop {
            if step >= max_new + if forced.is_some() { 1 } else { 0 } {
                break;
            }
            let id_t = Tensor::<i64>::from_array(([1usize, 1], vec![cur]))
                .map_err(ort_err("decoder input"))?;
            let mut feeds: Vec<(String, SessionInputValue)> = Vec::with_capacity(past.len() + 5);
            feeds.push(("input_ids".into(), id_t.into()));
            feeds.push(("encoder_attention_mask".into(), (&mask_value).into()));
            if self.encoder_needs_hidden {
                feeds.push(("encoder_hidden_states".into(), (&enc_value).into()));
            }
            if self.decoder_has_cache_branch {
                let flag = if step > 0 { &cache_true } else { &cache_false };
                feeds.push(("use_cache_branch".into(), flag.into()));
            }
            for (name, value) in &past {
                feeds.push((name.clone(), value.into()));
            }
            let mut outs = self.decoder.run(feeds).map_err(ort_err("decoder run"))?;
            let logits_value = outs
                .remove("logits")
                .ok_or_else(|| translation_err("decoder produced no logits"))?;
            let best: i64 = {
                let (logit_shape, logits) = logits_value
                    .try_extract_tensor::<f32>()
                    .map_err(ort_err("logits"))?;
                let dims: Vec<usize> = logit_shape.iter().map(|&x| x as usize).collect();
                if dims.len() != 3 {
                    return Err(translation_err(format!("unexpected logits shape {dims:?}")));
                }
                let row = &logits[logits.len() - vocab..];
                if step == 0 {
                    if let Some(f) = forced {
                        f
                    } else {
                        select_token(row, &p.bad_ids, None, &all_generated, p.start_id)
                    }
                } else {
                    select_token(row, &p.bad_ids, None, &all_generated, p.start_id)
                }
            };
            drop(logits_value);

            let is_forced_step = step == 0 && forced.is_some();
            if !is_forced_step {
                if best == p.eos_id {
                    break;
                }
                generated.push(best);
                all_generated.push(best);
            } else {
                all_generated.push(best);
            }
            cur = best;

            if !self.decoder_has_cache_branch {
                return Err(translation_err(
                    "decoder model lacks use_cache_branch input",
                ));
            }
            // Update KV cache: decoder entries are replaced every step; encoder entries are
            // produced once at step 0 and kept as-is afterwards.
            let mut new_entries: Vec<(String, DynValue)> = Vec::with_capacity(past.len());
            if step > 0 {
                for (name, value) in past.drain(..) {
                    if name.contains(".encoder.") {
                        new_entries.push((name, value));
                    }
                }
            }
            let mut produced_encoder: Vec<(String, DynValue)> = Vec::new();
            for name in &present_names {
                if step > 0 && !name.contains(".decoder.") {
                    continue;
                }
                if let Some(value) = outs.remove(name.as_str()) {
                    let key = name.replace("present.", "past_key_values.");
                    if key.contains(".encoder.") {
                        produced_encoder.push((key, value));
                    } else {
                        new_entries.push((key, value));
                    }
                }
            }
            if step == 0 {
                new_entries.extend(produced_encoder);
            }
            drop(outs);
            new_entries.sort_by(|a, b| a.0.cmp(&b.0));
            past = new_entries;
            step += 1;
            if generated.len() >= max_new {
                break;
            }
        }
        Ok(generated)
    }

    fn translate_chunk(&mut self, text: &str) -> Result<String> {
        let ids = self.encode_source(text)?;
        let tokens = self.generate(&ids)?;
        let u32_ids: Vec<u32> = tokens.iter().map(|&t| t as u32).collect();
        let decoded = self
            .tokenizer
            .decode(&u32_ids, true)
            .map_err(|e| translation_err(format!("tokenizer decode: {e}")))?;
        Ok(polish_translation(&decoded, &self.tgt_lang))
    }
}

/// Argmax excluding forbidden token ids and completed 3-grams. `eos_id` is never excluded
/// by n-gram blocking (it is not passed in `bad_ids` for valid configs).
fn select_token(
    row: &[f32],
    bad_ids: &[i64],
    extra_bad: Option<&[i64]>,
    generated: &[i64],
    _start: i64,
) -> i64 {
    // Fast path: find the argmax first; if it is allowed we are done.
    let mut best_idx = 0usize;
    let mut best_val = f32::NEG_INFINITY;
    for (i, &v) in row.iter().enumerate() {
        if v > best_val {
            best_val = v;
            best_idx = i;
        }
    }
    let banned = |idx: usize, out: &[i64]| -> bool {
        let t = idx as i64;
        if bad_ids.contains(&t) {
            return true;
        }
        if let Some(extra) = extra_bad {
            if extra.contains(&t) {
                return true;
            }
        }
        if out.len() >= 2 {
            let a = out[out.len() - 2];
            let b = out[out.len() - 1];
            for w in out.windows(3) {
                if w[0] == a && w[1] == b && w[2] == t {
                    return true;
                }
            }
        }
        false
    };
    if !banned(best_idx, generated) {
        return best_idx as i64;
    }
    // Slow path: scan the row with constraints applied.
    let mut best = 0i64;
    let mut bv = f32::NEG_INFINITY;
    for (i, &v) in row.iter().enumerate() {
        if banned(i, generated) {
            continue;
        }
        if v > bv {
            bv = v;
            best = i as i64;
        }
    }
    best
}

/// Multi-pack translation engine with in-memory LRU-style caches.
pub struct TranslationEngine {
    store: ModelStore,
    config: TranslationConfig,
    /// chunk cache: (pack_id, chunk) → translation.
    chunk_cache: Mutex<HashMap<(String, String), String>>,
    /// full-text cache: (src, tgt, text) → translation.
    text_cache: Mutex<HashMap<(String, String, String), String>>,
    sessions: Mutex<HashMap<String, Arc<Mutex<LoadedSession>>>>,
    load_ms: Mutex<HashMap<String, u64>>,
}

impl TranslationEngine {
    pub fn new(store: ModelStore, config: TranslationConfig) -> Self {
        Self {
            store,
            config,
            chunk_cache: Mutex::new(HashMap::new()),
            text_cache: Mutex::new(HashMap::new()),
            sessions: Mutex::new(HashMap::new()),
            load_ms: Mutex::new(HashMap::new()),
        }
    }

    pub fn store(&self) -> &ModelStore {
        &self.store
    }

    pub fn config(&self) -> &TranslationConfig {
        &self.config
    }

    /// Packs currently loaded in memory.
    pub fn loaded_packs(&self) -> Vec<String> {
        self.sessions
            .lock()
            .map(|s| s.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Load time (ms) of a pack, once loaded.
    pub fn pack_load_ms(&self, pack_id: &str) -> Option<u64> {
        self.load_ms.lock().ok()?.get(pack_id).copied()
    }

    /// Remove all cached results (keeps loaded model sessions).
    pub fn clear_cache(&self) {
        if let Ok(mut c) = self.chunk_cache.lock() {
            c.clear();
        }
        if let Ok(mut c) = self.text_cache.lock() {
            c.clear();
        }
    }

    /// Drop loaded sessions to free memory (caches are kept).
    pub fn unload(&self) {
        if let Ok(mut s) = self.sessions.lock() {
            s.clear();
        }
    }

    /// Load the model pack(s) needed for a language pair without translating anything.
    pub fn preload_route(&self, src: &str, tgt: &str) -> Result<Vec<String>> {
        let src_code = translation_code(src);
        let tgt_code = translation_code(tgt);
        if src_code == tgt_code || tgt_code.is_empty() {
            return Ok(Vec::new());
        }
        let route = self
            .store
            .translation_route(&src_code, &tgt_code)
            .map_err(|missing| KotobaError::NoTranslationRoute {
                src: src_code.clone(),
                tgt: tgt_code.clone(),
                missing: if missing.is_empty() {
                    "no model provides this language pair".into()
                } else {
                    missing.join(", ")
                },
            })?;
        for pack_id in &route {
            self.get_session(pack_id)?;
        }
        Ok(route)
    }

    /// Load the route's packs and run one tiny translation so graph optimisation and GPU
    /// provider initialisation finish before real captions arrive. Returns the route.
    pub fn warmup_route(&self, src: &str, tgt: &str) -> Result<Vec<String>> {
        let route = self.preload_route(src, tgt)?;
        for pack_id in &route {
            let session_arc = self.get_session(pack_id)?;
            let mut session = session_arc
                .lock()
                .map_err(|_| translation_err("translation session lock poisoned"))?;
            let base_src = crate::languages::base_language(&session.src_lang);
            let sample = if matches!(base_src.as_str(), "ja" | "zh" | "yue") {
                "こんにちは。"
            } else {
                "Hello."
            };
            if let Err(e) = session.translate_chunk(sample) {
                if self.config.device == "gpu" {
                    return Err(e);
                }
            }
        }
        Ok(route)
    }

    fn get_session(&self, pack_id: &str) -> Result<Arc<Mutex<LoadedSession>>> {
        {
            let map = self
                .sessions
                .lock()
                .map_err(|_| translation_err("session lock poisoned"))?;
            if let Some(s) = map.get(pack_id) {
                return Ok(s.clone());
            }
        }
        // Load outside the map lock so other packs remain usable.
        let pack = self
            .store
            .pack(pack_id)
            .ok_or_else(|| KotobaError::ModelNotInstalled(pack_id.to_string()))?;
        if pack.category != ModelCategory::Translation {
            return Err(translation_err(format!(
                "{pack_id} is not a translation pack"
            )));
        }
        let started = Instant::now();
        let loaded = LoadedSession::load(&self.store, pack, &self.config)?;
        let load_ms = started.elapsed().as_millis() as u64;
        let mut map = self
            .sessions
            .lock()
            .map_err(|_| translation_err("session lock poisoned"))?;
        let entry = map
            .entry(pack_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(loaded)));
        if let Ok(mut lm) = self.load_ms.lock() {
            lm.insert(pack_id.to_string(), load_ms);
        }
        Ok(entry.clone())
    }

    fn translate_with_pack(&self, pack_id: &str, text: &str) -> Result<String> {
        let pack = self
            .store
            .pack(pack_id)
            .ok_or_else(|| KotobaError::ModelNotInstalled(pack_id.to_string()))?
            .clone();
        let tgt = pack.target_language.clone().unwrap_or_default();
        let base = self.config.max_chars_per_chunk.max(40) as f32;
        let max_chars =
            ((base * self.config.profile().chunk_scale()).round() as usize).clamp(40, 640);
        let chunks = chunk_text(text, max_chars);
        if chunks.is_empty() {
            return Ok(String::new());
        }
        let mut parts: Vec<String> = Vec::with_capacity(chunks.len());
        let mut pending: Vec<(String, String)> = Vec::new();
        for chunk in &chunks {
            let key = (pack_id.to_string(), chunk.clone());
            let cached = if self.config.cache_enabled {
                self.chunk_cache
                    .lock()
                    .ok()
                    .and_then(|c| c.get(&key).cloned())
            } else {
                None
            };
            if let Some(hit) = cached {
                parts.push(hit);
            } else {
                pending.push((chunk.clone(), chunk.clone()));
                parts.push(String::new()); // placeholder
            }
        }
        if !pending.is_empty() {
            let session_arc = self.get_session(pack_id)?;
            let mut session = session_arc
                .lock()
                .map_err(|_| translation_err("translation session lock poisoned"))?;
            let mut pending_iter = pending.into_iter();
            for part in parts.iter_mut() {
                if part.is_empty() {
                    if let Some((_orig, chunk)) = pending_iter.next() {
                        let translated = session.translate_chunk(&chunk)?;
                        if self.config.cache_enabled {
                            if let Ok(mut c) = self.chunk_cache.lock() {
                                if c.len() > 4096 {
                                    c.clear();
                                }
                                c.insert((pack_id.to_string(), chunk), translated.clone());
                            }
                        }
                        *part = translated;
                    }
                }
            }
        }
        let base_tgt = crate::languages::base_language(&tgt);
        let joiner = if matches!(base_tgt.as_str(), "ja" | "zh" | "yue") {
            ""
        } else {
            " "
        };
        let joined = parts
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(joiner);
        Ok(polish_translation(&joined, &tgt))
    }

    /// Translate `text` from `src` to `tgt`. Returns the input unchanged when languages match.
    pub fn translate(&self, text: &str, src: &str, tgt: &str) -> Result<TranslatedText> {
        let started = Instant::now();
        let src_code = translation_code(src);
        let tgt_code = translation_code(tgt);
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(TranslatedText {
                text: String::new(),
                packs_used: Vec::new(),
                cached: false,
                elapsed_ms: 0,
            });
        }
        if src_code == tgt_code || tgt_code.is_empty() {
            return Ok(TranslatedText {
                text: trimmed.to_string(),
                packs_used: Vec::new(),
                cached: false,
                elapsed_ms: 0,
            });
        }
        let key = (src_code.clone(), tgt_code.clone(), trimmed.to_string());
        if self.config.cache_enabled {
            if let Some(hit) = self
                .text_cache
                .lock()
                .ok()
                .and_then(|c| c.get(&key).cloned())
            {
                return Ok(TranslatedText {
                    text: hit,
                    packs_used: Vec::new(),
                    cached: true,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                });
            }
        }
        let route = match self.store.translation_route(&src_code, &tgt_code) {
            Ok(r) => r,
            Err(missing) => {
                return Err(KotobaError::NoTranslationRoute {
                    src: src_code,
                    tgt: tgt_code,
                    missing: if missing.is_empty() {
                        "no model provides this language pair".into()
                    } else {
                        missing.join(", ")
                    },
                });
            }
        };
        let output = match route.len() {
            0 => trimmed.to_string(),
            1 => self.translate_with_pack(&route[0], trimmed)?,
            2 => {
                let mid = self.translate_with_pack(&route[0], trimmed)?;
                if mid.trim().is_empty() {
                    String::new()
                } else {
                    self.translate_with_pack(&route[1], &mid)?
                }
            }
            _ => return Err(translation_err("invalid translation route")),
        };
        let output = if output.trim().is_empty() {
            trimmed.to_string()
        } else {
            output
        };
        if self.config.cache_enabled {
            if let Ok(mut c) = self.text_cache.lock() {
                if c.len() > 2048 {
                    c.clear();
                }
                c.insert(key, output.clone());
            }
        }
        Ok(TranslatedText {
            text: output,
            packs_used: route,
            cached: false,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }

    /// Translate a batch of segments, preserving order. If cancelled, returns `Cancelled`.
    pub fn translate_segments(
        &self,
        segments: &mut [crate::types::Segment],
        src: &str,
        tgt: &str,
        cancel: Option<&std::sync::atomic::AtomicBool>,
        mut on_segment: impl FnMut(usize, usize),
    ) -> Result<Vec<String>> {
        let total = segments.len();
        let mut packs_used: Vec<String> = Vec::new();
        for (i, seg) in segments.iter_mut().enumerate() {
            if cancel
                .map(|c| c.load(std::sync::atomic::Ordering::Relaxed))
                .unwrap_or(false)
            {
                return Err(KotobaError::Cancelled);
            }
            let source_text = seg.text.trim();
            if source_text.is_empty() {
                on_segment(i + 1, total);
                continue;
            }
            let out = self.translate(source_text, src, tgt)?;
            for p in out.packs_used {
                if !packs_used.contains(&p) {
                    packs_used.push(p);
                }
            }
            seg.translation = Some(out.text);
            on_segment(i + 1, total);
        }
        Ok(packs_used)
    }

    /// Check that a translation can be performed with currently installed packs.
    pub fn check_route(&self, src: &str, tgt: &str) -> Result<Vec<String>> {
        let src_code = translation_code(src);
        let tgt_code = translation_code(tgt);
        if src_code == tgt_code {
            return Ok(Vec::new());
        }
        self.store
            .translation_route(&src_code, &tgt_code)
            .map_err(|missing| KotobaError::NoTranslationRoute {
                src: src_code,
                tgt: tgt_code,
                missing: if missing.is_empty() {
                    "no model for this pair".into()
                } else {
                    missing.join(", ")
                },
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_null_precompiled_normalizer() {
        let raw = r#"{
          "version":"1.0",
          "normalizer":{"type":"Precompiled","precompiled_charsmap":null},
          "pre_tokenizer":{"type":"Metaspace","replacement":"▁","add_prefix_space":true},
          "post_processor":{"type":"TemplateProcessing","single":[],"pair":[],"special_tokens":{}},
          "decoder":{"type":"Metaspace","replacement":"▁","add_prefix_space":true},
          "model":{"type":"BPE","vocab":{"a":0,"b":1},"merges":[]}
        }"#;
        let patched = patch_tokenizer_json(raw, false).unwrap();
        let doc: Value = serde_json::from_str(&patched).unwrap();
        assert_eq!(doc["normalizer"]["type"], "Sequence");
        assert!(doc["post_processor"].is_null());
    }

    #[test]
    fn filters_invalid_m2m_merges() {
        let raw = r#"{
          "added_tokens":[{"id":128046,"content":"__ja__","special":true},{"id":128022,"content":"__en__","special":true}],
          "model":{"type":"BPE","vocab":{"a":0,"b":1,"ab":2},"merges":["a b","a c","c d"]}
        }"#;
        let patched = patch_tokenizer_json(raw, true).unwrap();
        let doc: Value = serde_json::from_str(&patched).unwrap();
        assert_eq!(doc["model"]["merges"].as_array().unwrap().len(), 1);
        let langs = collect_m2m_lang_tokens(raw);
        assert_eq!(langs.get("ja"), Some(&128046));
        assert_eq!(langs.get("en"), Some(&128022));
    }

    #[test]
    fn parses_marian_and_m2m_params() {
        let marian: Value = serde_json::from_str(r#"{"decoder_start_token_id":59513,"eos_token_id":0,"pad_token_id":59513,"vocab_size":59514,"decoder_attention_heads":8,"d_model":512,"decoder_layers":6,"bad_words_ids":[[59513]],"max_position_embeddings":512}"#).unwrap();
        let p = parse_params(&marian, false).unwrap();
        assert_eq!(p.start_id, 59513);
        assert_eq!(p.eos_id, 0);
        assert_eq!(p.heads, 8);
        assert_eq!(p.head_dim, 64);
        assert_eq!(p.n_layers, 6);
        assert!(p.bad_ids.contains(&59513));
        assert!(!p.bad_ids.contains(&0)); // EOS must stay selectable

        let m2m: Value = serde_json::from_str(r#"{"decoder_start_token_id":2,"eos_token_id":2,"pad_token_id":1,"bos_token_id":0,"vocab_size":128112,"decoder_attention_heads":16,"d_model":1024,"decoder_layers":12}"#).unwrap();
        let p = parse_params(&m2m, true).unwrap();
        assert_eq!(p.start_id, 2);
        assert_eq!(p.eos_id, 2);
        assert!(p.bad_ids.contains(&1));
        assert!(p.bad_ids.contains(&0));
        assert!(
            !p.bad_ids.contains(&2),
            "EOS/start token 2 must remain selectable for M2M100"
        );
        assert_eq!(p.head_dim, 64);
    }

    #[test]
    fn select_token_respects_bans_and_ngrams() {
        let row: Vec<f32> = vec![0.1, 9.0, 8.0, 7.0, 6.0];
        // pad id 1 banned, start id 2 banned: expects 3
        assert_eq!(select_token(&row, &[1, 2], None, &[], 2), 3);
        // (0,3,4) already generated and the history ends with (0,3) → 4 would repeat it, chooses 3
        let row2: Vec<f32> = vec![0.1, 0.2, 0.3, 1.0, 5.0];
        assert_eq!(select_token(&row2, &[1], None, &[0, 3, 4, 0, 3], 0), 3);
        // EOS (id 0) allowed even after history
        let row3: Vec<f32> = vec![5.0, 0.0, 0.0, 1.0];
        assert_eq!(select_token(&row3, &[1], None, &[3, 0, 3, 0], 2), 0);
    }

    #[test]
    fn route_errors_are_structured() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let engine = TranslationEngine::new(store, TranslationConfig::default());
        // same language → identity
        let same = engine.translate("Bonjour", "fr", "fr").unwrap();
        assert_eq!(same.text, "Bonjour");
        assert!(!same.cached);
        // empty text → empty
        let empty = engine.translate("  ", "fr", "en").unwrap();
        assert_eq!(empty.text, "");
        // missing packs → structured error with pack id
        let err = engine.translate("Bonjour", "fr", "en").unwrap_err();
        match err {
            KotobaError::NoTranslationRoute { src, tgt, missing } => {
                assert_eq!(src, "fr");
                assert_eq!(tgt, "en");
                assert!(missing.contains("tr-fr-en"), "{missing}");
            }
            other => panic!("unexpected error {other:?}"),
        }
    }

    #[test]
    fn capabilities_reflect_build() {
        let caps = capabilities();
        if cfg!(feature = "gpu-cuda") {
            assert_eq!(caps.gpu_backend.as_deref(), Some("cuda"));
        } else if cfg!(feature = "gpu-directml") {
            assert_eq!(caps.gpu_backend.as_deref(), Some("directml"));
        } else {
            assert_eq!(caps.gpu_backend, None);
        }
        assert!(caps.cpu_threads >= 1);
        assert!(
            caps.runtime.contains("ONNX Runtime 1.31"),
            "{}",
            caps.runtime
        );
    }

    #[test]
    fn gpu_sessions_cap_cpu_fallback_threads() {
        assert_eq!(session_intra_threads(8, "gpu"), 4);
        assert_eq!(session_intra_threads(2, "gpu"), 2);
        assert_eq!(session_intra_threads(0, "gpu"), 1);
        assert_eq!(session_intra_threads(8, "cpu"), 8);
        assert_eq!(session_intra_threads(0, "cpu"), 1);
    }

    #[test]
    fn translation_profiles_trade_budget_for_speed() {
        assert_eq!(TranslationProfile::parse("fast"), TranslationProfile::Fast);
        assert_eq!(
            TranslationProfile::parse("quality"),
            TranslationProfile::Quality
        );
        assert_eq!(
            TranslationProfile::parse("anything else"),
            TranslationProfile::Balanced
        );
        assert!(TranslationProfile::Fast.cue_scale() < TranslationProfile::Balanced.cue_scale());
        assert_eq!(TranslationProfile::Balanced.cue_scale(), 1.0);
        assert!(TranslationProfile::Quality.cue_scale() > TranslationProfile::Balanced.cue_scale());
        assert!(TranslationProfile::Quality.max_new_cap() > TranslationProfile::Fast.max_new_cap());
        assert_eq!(TranslationProfile::Quality.partial_debounce_ms(), 120);
        assert_eq!(TranslationProfile::Fast.partial_debounce_ms(), 0);
        assert!(
            TranslationProfile::Fast.min_partial_chars()
                < TranslationProfile::Quality.min_partial_chars()
        );
    }

    #[test]
    fn device_resolution_covers_every_preference() {
        // CPU-only build: GPU is never requested, whatever the preference.
        assert_eq!(resolve_device("auto", false), (false, false));
        assert_eq!(resolve_device("cpu", false), (false, false));
        assert_eq!(resolve_device("gpu", false), (false, false));
        // GPU-capable build: auto tries the GPU and may fall back to the CPU;
        // cpu stays on the CPU; gpu requires the provider and reports failure.
        assert_eq!(resolve_device("auto", true), (true, true));
        assert_eq!(resolve_device("cpu", true), (false, false));
        assert_eq!(resolve_device("gpu", true), (true, false));
        // Unknown values behave like auto.
        assert_eq!(resolve_device("", true), (true, true));
    }
}
