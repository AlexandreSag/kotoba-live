//! Thin, typed integration of TinyASR: model loading, spoken language
//! identification and file transcription with progress + cancellation.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::error::{KotobaError, Result};
use crate::languages::asr_code;
use crate::models::ModelStore;
use crate::text::{normalize_segments, split_segment_into_cues, words_to_segments};
use crate::types::{Segment, TranscriptionStats};

/// Recommended automatic thread count for TinyASR on this machine.
pub fn auto_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 8)
}

/// Result of spoken language identification.
#[derive(Debug, Clone)]
pub struct LanguageGuess {
    /// Language code resolved against the installed ASR packs (e.g. `fr`, `zh-Hans`).
    pub language: String,
    /// Confidence restricted to candidate languages (0..1).
    pub confidence: f32,
}

/// TinyASR model instance bound to one language pack.
pub struct AsrRuntime {
    models: tinyasr::Models,
    pub pack_id: String,
    pub resolved_language: String,
    pub available_languages: Vec<String>,
    pub threads: usize,
    pub load_ms: u64,
}

impl AsrRuntime {
    /// Load the ASR pack able to recognize `language`. `threads` of 0 picks an automatic value.
    pub fn load(store: &ModelStore, language: &str, threads: u32) -> Result<Self> {
        let started = Instant::now();
        let (pack_id, resolved) = store
            .resolve_asr_language(language)
            .ok_or_else(|| KotobaError::NoAsrModel(language.to_string()))?;
        let pack = store
            .pack(&pack_id)
            .ok_or_else(|| KotobaError::ModelNotInstalled(pack_id.clone()))?;
        let asr_path = store.file_path(pack, &pack.runtime_files[0]);
        if !asr_path.exists() {
            return Err(KotobaError::ModelNotInstalled(pack_id));
        }
        let vad_path = store.engine_file("vad")?;
        let para_path = store.engine_file("para").ok();
        let mut models = tinyasr::Models::load_file(&asr_path, &vad_path)
            .map_err(|e| KotobaError::Asr(format!("cannot load {}: {e}", asr_path.display())))?;
        if let Some(para) = para_path {
            // Paragraph formatting is optional: a damaged/missing tinypar must not block recognition.
            let _ = models.set_para_file(Some(para.as_path()));
        }
        let threads = if threads == 0 {
            auto_threads()
        } else {
            threads as usize
        };
        models.set_threads(threads);
        let available_languages: Vec<String> =
            models.langs().into_iter().map(String::from).collect();
        if !available_languages.iter().any(|l| {
            l.eq_ignore_ascii_case(&resolved)
                || l.replace('_', "-")
                    .eq_ignore_ascii_case(&resolved.replace('_', "-"))
        }) {
            return Err(KotobaError::Asr(format!(
                "language '{resolved}' not provided by model {pack_id} (has: {})",
                available_languages.join(", ")
            )));
        }
        Ok(Self {
            models,
            pack_id,
            resolved_language: resolved,
            available_languages,
            threads,
            load_ms: started.elapsed().as_millis() as u64,
        })
    }

    /// Streaming chunk duration of the recognizer, in milliseconds.
    pub fn chunk_ms(&self) -> u32 {
        self.models.chunk_ms()
    }

    /// Create a live session recognizing [`Self::resolved_language`].
    pub fn new_session(&self, beam: u32, low_cpu: bool) -> Result<tinyasr::Session<'_>> {
        let opts = tinyasr::Options {
            clock: None,
            decode_rtf: 0.08,
            beam: beam.max(1) as usize,
            low_cpu,
        };
        tinyasr::Session::new(&self.models, &self.resolved_language, opts).map_err(KotobaError::Asr)
    }

    /// Create a full-context transcription pass for a finished recording.
    pub fn new_transcription(&self, beam: u32) -> Result<tinyasr::Transcription<'_>> {
        tinyasr::Transcription::new(&self.models, &self.resolved_language, beam.max(1) as usize)
            .map_err(KotobaError::Asr)
    }
}

/// Spoken language identification model (tinylid + Silero VAD speech filter).
pub struct LidEngine {
    model: tinyasr::lid::Model,
    languages: Vec<String>,
}

impl LidEngine {
    pub fn load(store: &ModelStore, threads: u32) -> Result<Self> {
        let lid_path = store.engine_file("lid")?;
        let vad_path = store.engine_file("vad")?;
        let vad_bytes = std::fs::read(&vad_path)?;
        let mut model = tinyasr::lid::Model::from_file(&lid_path)
            .map_err(|e| KotobaError::Asr(format!("cannot load tinylid: {e}")))?;
        model
            .set_vad(&vad_bytes)
            .map_err(|e| KotobaError::Asr(format!("tinylid VAD: {e}")))?;
        let threads = if threads == 0 {
            auto_threads().min(4)
        } else {
            threads as usize
        };
        model.set_threads(threads.max(1));
        let languages = model.languages().to_vec();
        Ok(Self { model, languages })
    }

    /// All language codes known to the model (78 languages).
    pub fn languages(&self) -> &[String] {
        &self.languages
    }

    /// Identify the spoken language among the installed ASR languages.
    /// Returns `None` when there is no speech or no installed candidate.
    pub fn detect(&self, pcm: &[f32], candidates: &[String]) -> Option<LanguageGuess> {
        if candidates.is_empty() || pcm.is_empty() {
            return None;
        }
        let refs: Vec<&str> = candidates.iter().map(|s| s.as_str()).collect();
        let (language, confidence) = self.model.detect(pcm, &refs)?;
        Some(LanguageGuess {
            language,
            confidence,
        })
    }

    /// Like [`Self::detect`], but first checks the unrestricted tinylid distribution: when
    /// the speech is clearly in a language that none of the installed candidates can
    /// represent (not even through a close sister language such as Ukrainian → Russian),
    /// returns it as `Err` instead of silently forcing an unrelated candidate with a
    /// near-zero confidence (Japanese speech with only French/English packs used to be
    /// reported as "English at 0.5 %"). `Ok(None)` means no speech was detected.
    pub fn detect_installed(
        &self,
        pcm: &[f32],
        candidates: &[String],
    ) -> std::result::Result<Option<LanguageGuess>, LanguageGuess> {
        if candidates.is_empty() || pcm.is_empty() {
            return Ok(None);
        }
        let Some(speech) = self.model.speech(pcm).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let probs = self
            .model
            .predict_parallel(&speech, tinyasr::lid::Mode::Fast);
        let langs = self.model.languages();
        let refs: Vec<&str> = candidates.iter().map(|s| s.as_str()).collect();

        // Full-distribution check: can the heard language map onto an installed candidate?
        if let Some((idx, &top_p)) = probs
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                !matches!(
                    langs.get(*i).map(String::as_str),
                    Some("other" | "nospeech")
                )
            })
            .max_by(|a, b| a.1.total_cmp(b.1))
        {
            if top_p >= UNSUPPORTED_LANGUAGE_CONFIDENCE {
                let mut onehot = vec![0.0f32; probs.len()];
                onehot[idx] = 1.0;
                let restricted = self.model.restrict(&onehot, &refs);
                let mapped: f32 = restricted
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| langs.get(*i).map(String::as_str) != Some("other"))
                    .map(|(_, &p)| p)
                    .sum();
                if mapped < 0.5 {
                    return Err(LanguageGuess {
                        language: langs[idx].clone(),
                        confidence: top_p,
                    });
                }
            }
        }

        // Same selection rule as tinylid's `Model::detect`, reusing the probabilities above.
        let restricted = self.model.restrict(&probs, &refs);
        let listed = |l: &str| refs.iter().copied().find(|c| allows_language(c, l));
        let Some(best) = (0..restricted.len().min(langs.len()))
            .filter(|&i| listed(&langs[i]).is_some())
            .max_by(|&a, &b| restricted[a].total_cmp(&restricted[b]))
        else {
            return Ok(None);
        };
        let lang = langs[best].as_str();
        let code = listed(lang)
            .filter(|c| c.len() >= lang.len())
            .unwrap_or(lang);
        Ok(Some(LanguageGuess {
            language: code.to_string(),
            confidence: restricted[best],
        }))
    }

    /// Full restricted probability distribution over the candidate languages, sorted descending.
    pub fn ranked(&self, pcm: &[f32], candidates: &[String]) -> Vec<LanguageGuess> {
        if candidates.is_empty() || pcm.is_empty() {
            return Vec::new();
        }
        let speech = self.model.speech(pcm);
        let audio = speech.as_deref().unwrap_or(pcm);
        if audio.is_empty() {
            return Vec::new();
        }
        let probs = self.model.predict(audio, tinyasr::lid::Mode::Fast);
        let refs: Vec<&str> = candidates.iter().map(|s| s.as_str()).collect();
        let restricted = self.model.restrict(&probs, &refs);
        let mut out: Vec<LanguageGuess> = candidates
            .iter()
            .zip(restricted.iter())
            .map(|(lang, &p)| LanguageGuess {
                language: lang.clone(),
                confidence: p,
            })
            .collect();
        out.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
        out
    }
}

/// Minimum unrestricted tinylid probability for the heard language to be reported as
/// "no installed model" instead of falling back to the closest installed candidate.
const UNSUPPORTED_LANGUAGE_CONFIDENCE: f32 = 0.5;

fn base_lang_code(code: &str) -> &str {
    code.split(['-', '_']).next().unwrap_or(code)
}

/// Candidate matching rule of tinylid's language restriction (`restrict` / `detect`).
fn allows_language(allowed: &str, lang: &str) -> bool {
    allowed.eq_ignore_ascii_case(lang)
        || base_lang_code(allowed).eq_ignore_ascii_case(lang)
        || (base_lang_code(allowed).len() == allowed.len()
            && allowed.eq_ignore_ascii_case(base_lang_code(lang)))
}

/// How to choose the recognition language of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LanguageMode {
    /// Detect the language with tinylid (requires `engine-lid` and `engine-vad`).
    Auto,
    /// Use the given language code (TinyASR code or a base language available in an installed pack).
    Fixed(String),
}

impl LanguageMode {
    /// Parse UI/CLI input: "auto" or empty means automatic.
    pub fn parse(value: &str) -> Self {
        let v = value.trim();
        if v.is_empty() || v.eq_ignore_ascii_case("auto") || v.eq_ignore_ascii_case("detect") {
            LanguageMode::Auto
        } else {
            LanguageMode::Fixed(asr_code(v))
        }
    }
}

/// Parameters for a file transcription run.
#[derive(Debug, Clone)]
pub struct TranscribeOptions {
    pub language: LanguageMode,
    /// Beam width of the full-context decoder (1 = fastest greedy, 4 = default quality).
    pub beam: u32,
    /// Worker threads; 0 = automatic.
    pub threads: u32,
    /// Optional hotwords / context phrases for vocabulary biasing.
    pub context_phrases: Vec<String>,
}

impl Default for TranscribeOptions {
    fn default() -> Self {
        Self {
            language: LanguageMode::Auto,
            beam: 4,
            threads: 0,
            context_phrases: Vec::new(),
        }
    }
}

/// Result of transcribing PCM audio.
#[derive(Debug, Clone)]
pub struct TranscribeOutcome {
    /// Exact TinyASR language code used (e.g. `fr`, `ja-Hira`, `zh-Hans`).
    pub language: String,
    /// Language reported by tinylid (only for automatic detection).
    pub detected_language: Option<String>,
    pub language_confidence: Option<f32>,
    pub model_id: String,
    pub segments: Vec<Segment>,
    pub stats: TranscriptionStats,
}

/// Transcribe already-decoded 16 kHz mono PCM.
///
/// `on_progress` receives the fraction of audio handed to the recognizer (0..=1).
/// Cancellation is checked between 0.25 s chunks and aborts with [`KotobaError::Cancelled`].
pub fn transcribe_pcm(
    store: &ModelStore,
    pcm: &[f32],
    options: &TranscribeOptions,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(f32),
) -> Result<TranscribeOutcome> {
    transcribe_blocks(
        store,
        pcm.chunks(4000).map(Ok),
        pcm.len() as u64 / 16,
        options,
        cancel,
        on_progress,
    )
}

pub fn transcribe_blocks<B: AsRef<[f32]>>(
    store: &ModelStore,
    mut blocks: impl Iterator<Item = Result<B>>,
    duration_ms: u64,
    options: &TranscribeOptions,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(f32),
) -> Result<TranscribeOutcome> {
    let mut prefix = Vec::new();
    let limit = if matches!(options.language, LanguageMode::Auto) {
        30 * 16000
    } else {
        1
    };
    while prefix.len() < limit {
        if cancel.load(Ordering::Relaxed) {
            return Err(KotobaError::Cancelled);
        }
        let Some(block) = blocks.next() else { break };
        prefix.extend_from_slice(block?.as_ref());
    }
    if prefix.is_empty() {
        return Err(KotobaError::NoSpeech);
    }
    let pcm = &prefix;
    // ---- 1. Decide which language / pack to use --------------------------------------
    let (language, detected_language, language_confidence) = match &options.language {
        LanguageMode::Fixed(lang) => (asr_code(lang), None, None),
        LanguageMode::Auto => {
            let candidates = store.candidate_languages();
            if candidates.is_empty() {
                return Err(KotobaError::NoAsrModel("auto".into()));
            }
            let lid = LidEngine::load(store, options.threads.min(4))?;
            // tinylid only looks at the first 30 s of audio and filters non-speech with VAD.
            let window = &pcm[..pcm.len().min(30 * 16_000)];
            match lid.detect_installed(window, &candidates) {
                // Clearly another language: report the missing speech model instead of
                // transcribing with an unrelated one.
                Err(heard) => return Err(KotobaError::NoAsrModel(heard.language)),
                Ok(Some(guess)) => {
                    if guess.confidence < 0.05 {
                        // Low confidence + no speech are indistinguishable here; check speech presence.
                        let speech = lid.ranked(window, &candidates);
                        if speech.iter().all(|g| g.confidence <= 0.0) {
                            return Err(KotobaError::NoSpeech);
                        }
                    }
                    let resolved = store
                        .resolve_asr_language(&guess.language)
                        .map(|(_, code)| code)
                        .unwrap_or(guess.language.clone());
                    (resolved, Some(guess.language), Some(guess.confidence))
                }
                Ok(None) => return Err(KotobaError::NoSpeech),
            }
        }
    };

    // ---- 2. Load the model and transcribe --------------------------------------------
    let runtime = AsrRuntime::load(store, &language, options.threads)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(KotobaError::Cancelled);
    }
    let model_load_ms = runtime.load_ms;
    let transcribe_started = Instant::now();
    let mut transcription = runtime.new_transcription(options.beam)?;
    if !options.context_phrases.is_empty() {
        let refs: Vec<&str> = options
            .context_phrases
            .iter()
            .map(|s| s.as_str())
            .filter(|s| !s.trim().is_empty())
            .collect();
        if !refs.is_empty() {
            transcription.set_context_phrases(&refs, 0.0);
        }
    }

    let mut all_words: Vec<tinyasr::Word> = Vec::new();
    let mut pushed = 0u64;
    let mut last_progress = 0f32;
    let mut feed = |block: &[f32]| -> Result<()> {
        if cancel.load(Ordering::Relaxed) {
            return Err(KotobaError::Cancelled);
        }
        transcription.push(block);
        pushed += block.len() as u64;
        for piece in transcription.by_ref() {
            all_words.extend(piece);
        }
        if duration_ms > 0 {
            let fraction = (pushed as f32 / 16. / duration_ms as f32).min(0.999);
            if fraction >= last_progress + 0.005 {
                last_progress = fraction;
                on_progress(fraction);
            }
        }
        Ok(())
    };
    for block in prefix.chunks(4000) {
        feed(block)?;
    }
    for block in blocks {
        feed(block?.as_ref())?;
    }
    let audio_duration_ms = pushed / 16;
    transcription.finish();
    for piece in transcription.by_ref() {
        if cancel.load(Ordering::Relaxed) {
            return Err(KotobaError::Cancelled);
        }
        all_words.extend(piece);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(KotobaError::Cancelled);
    }
    on_progress(1.0);

    // Cut long recognizer phrases into readable subtitle cues (bounded blocks) so
    // hours-long files stay listable, translatable and exportable without huge segments.
    let mut cues: Vec<Segment> = Vec::new();
    for seg in words_to_segments(&all_words) {
        cues.extend(split_segment_into_cues(&seg, &[], 0));
    }
    let segments = normalize_segments(&cues);
    let transcribe_ms = transcribe_started.elapsed().as_millis() as u64;
    let word_count = all_words
        .iter()
        .filter(|w| !w.text.trim().is_empty() && w.text != "\n" && w.text != "\n\n")
        .count();
    let stats = TranscriptionStats {
        audio_duration_ms,
        processing_ms: transcribe_ms,
        real_time_factor: if audio_duration_ms > 0 {
            transcribe_ms as f32 / audio_duration_ms as f32
        } else {
            0.0
        },
        words: word_count,
        model_load_ms: Some(model_load_ms),
        translation_ms: None,
    };

    Ok(TranscribeOutcome {
        language: runtime.resolved_language.clone(),
        detected_language,
        language_confidence,
        model_id: runtime.pack_id.clone(),
        segments,
        stats,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_mode_parsing() {
        assert_eq!(LanguageMode::parse("auto"), LanguageMode::Auto);
        assert_eq!(LanguageMode::parse(""), LanguageMode::Auto);
        assert_eq!(LanguageMode::parse("AUTO"), LanguageMode::Auto);
        assert_eq!(
            LanguageMode::parse("ja-Hira"),
            LanguageMode::Fixed("ja-Hira".into())
        );
        assert_eq!(
            LanguageMode::parse("JA_kana"),
            LanguageMode::Fixed("ja-Kana".into())
        );
        assert_eq!(
            LanguageMode::parse("zh-hans"),
            LanguageMode::Fixed("zh-Hans".into())
        );
    }

    #[test]
    fn missing_model_is_reported_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let err = AsrRuntime::load(&store, "fr", 0)
            .err()
            .expect("must fail without installed packs");
        assert!(matches!(err, KotobaError::NoAsrModel(_)), "{err:?}");
        let cancel = AtomicBool::new(false);
        let err = transcribe_pcm(
            &store,
            &vec![0.0; 1600],
            &TranscribeOptions::default(),
            &cancel,
            &mut |_| {},
        )
        .unwrap_err();
        assert!(matches!(err, KotobaError::NoAsrModel(_)), "{err:?}");
    }

    #[test]
    fn empty_audio_is_no_speech() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let cancel = AtomicBool::new(false);
        let err = transcribe_pcm(
            &store,
            &[],
            &TranscribeOptions::default(),
            &cancel,
            &mut |_| {},
        )
        .unwrap_err();
        assert!(matches!(err, KotobaError::NoSpeech));
    }
}
