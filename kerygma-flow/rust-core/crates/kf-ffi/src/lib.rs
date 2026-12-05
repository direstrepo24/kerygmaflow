//! Ultra-thin UniFFI boundary for KerygmaFlow (Kotlin/JVM, Android, Swift/iOS).

pub mod types;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use kf_audio_stt::{ExternalAudioPipeline, LiveMicHandle, WhisperStt};
use kf_bible::{build_sample_rvr1960_kfb, BibleStore};
use kf_domain::{Cue, CueKind, DecisionTrace, Scene, SceneMedia, Sermon, StageDelta, TemplateId, ThemeConfig};
use kf_engine::{EngineConfig, KerygmaEngine};
use kf_importer::{
    extract_plain_paragraphs, import_document_with_assets, import_image_files_to_sermon,
};
use kf_llm_router::{GemmaRouterHandle, GraphRagContext, RouterAction};
use kf_stage_server::{
    RemoteController, RemoteSceneDto, RemoteSuggestionDto, StageBroadcastPayload,
    StageOriginalStudyDto, StageServerHandle, StageVerseDto,
};
use kf_storage::KerygmaStorage;
use thiserror::Error;

pub use types::*;

uniffi::setup_scaffolding!();

#[derive(Debug, Error, uniffi::Error)]
pub enum FfiError {
    #[error("Bible error: {msg}")]
    Bible { msg: String },
    #[error("Audio/STT error: {msg}")]
    AudioStt { msg: String },
    #[error("Storage error: {msg}")]
    Storage { msg: String },
    #[error("Stage server error: {msg}")]
    StageServer { msg: String },
    #[error("Import error: {msg}")]
    Import { msg: String },
    #[error("LLM Router error: {msg}")]
    LlmRouter { msg: String },
    #[error("Lock poisoned")]
    LockPoisoned,
}

#[derive(Default)]
struct LiveQueue {
    last_transcript: Option<String>,
    pending_traces: Vec<FfiDecisionTrace>,
}

#[uniffi::export]
pub fn default_theme_for_template(template_id: FfiTemplateId) -> FfiThemeConfig {
    ThemeConfig::for_template(template_id.into()).into()
}

#[derive(uniffi::Object)]
pub struct KerygmaSession {
    bibles_dir: PathBuf,
    assets_dir: PathBuf,
    bible: Arc<RwLock<Arc<BibleStore>>>,
    engine: Arc<Mutex<KerygmaEngine<Arc<BibleStore>>>>,
    storage: Mutex<KerygmaStorage>,
    stage_server: Arc<Mutex<Option<StageServerHandle>>>,
    llm_router: Arc<Mutex<Option<GemmaRouterHandle>>>,
    manuscript_sections: Arc<RwLock<Vec<String>>>,
    rolling_speech: Arc<Mutex<Vec<(u64, String)>>>,
    last_auto_llm_ms: Arc<Mutex<u64>>,
    highlighted_words: Arc<Mutex<Vec<u16>>>,
    original_study: Arc<Mutex<Option<StageOriginalStudyDto>>>,
    live_mic: Mutex<Option<LiveMicHandle>>,
    external_audio: Mutex<Option<ExternalAudioPipeline>>,
    live_queue: Arc<Mutex<LiveQueue>>,
    started_at: Instant,
}

#[uniffi::export]
impl KerygmaSession {
    /// Creates a live preaching session backed by a zero-copy `.kfb` file (RVR1960 by default)
    /// and `redb` persistence. Scans the same directory for selectable `.kfb` Bible versions.
    #[uniffi::constructor]
    pub fn new_demo(kfb_path: String, hysteresis_ms: u64) -> Result<Arc<Self>, FfiError> {
        let path = Path::new(&kfb_path);
        if !path.exists() {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            build_sample_rvr1960_kfb(path).map_err(|e| FfiError::Bible { msg: e.to_string() })?;
        }

        let bibles_dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let assets_dir = bibles_dir.join("assets");
        let _ = std::fs::create_dir_all(&assets_dir);

        let redb_path = bibles_dir.join("kerygma.redb");
        let storage =
            KerygmaStorage::open(&redb_path).map_err(|e| FfiError::Storage { msg: e.to_string() })?;

        let bible_store = Arc::new(
            BibleStore::open(path).map_err(|e| FfiError::Bible { msg: e.to_string() })?,
        );
        let mut sermon = build_demo_sermon(&bible_store);
        if let Ok(Some(saved_theme)) = storage.load_active_theme() {
            sermon.default_theme = saved_theme;
        }
        let _ = storage.save_sermon(&sermon);

        let config = EngineConfig {
            hysteresis_ms,
            ..Default::default()
        };
        let engine = KerygmaEngine::new(Arc::clone(&bible_store), sermon, config);

        Ok(Arc::new(Self {
            bibles_dir,
            assets_dir,
            bible: Arc::new(RwLock::new(bible_store)),
            engine: Arc::new(Mutex::new(engine)),
            storage: Mutex::new(storage),
            stage_server: Arc::new(Mutex::new(None)),
            llm_router: Arc::new(Mutex::new(None)),
            manuscript_sections: Arc::new(RwLock::new(Vec::new())),
            rolling_speech: Arc::new(Mutex::new(Vec::new())),
            last_auto_llm_ms: Arc::new(Mutex::new(0)),
            highlighted_words: Arc::new(Mutex::new(Vec::new())),
            original_study: Arc::new(Mutex::new(None)),
            live_mic: Mutex::new(None),
            external_audio: Mutex::new(None),
            live_queue: Arc::new(Mutex::new(LiveQueue::default())),
            started_at: Instant::now(),
        }))
    }

    /// Lists available Bible versions (`RVR1960` first by default, plus any other `.kfb` in `bibles_dir`).
    pub fn list_bible_versions(&self) -> Vec<String> {
        let mut versions = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&self.bibles_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("kfb") {
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                        if stem != "rvr1960_sample" && stem != "biblia_es" {
                            versions.push(stem.to_string());
                        }
                    }
                }
            }
        }
        let active = self.translation();
        if !versions.iter().any(|v| v.eq_ignore_ascii_case(&active)) {
            versions.push(active);
        }
        versions.sort_by(|a, b| {
            let a_def = a.eq_ignore_ascii_case("RVR1960");
            let b_def = b.eq_ignore_ascii_case("RVR1960");
            b_def.cmp(&a_def).then_with(|| a.cmp(b))
        });
        versions
    }

    /// Hot-swaps the active zero-copy `.kfb` Bible version (e.g. `RVR1960` <-> `RV1909`)
    /// and immediately re-broadcasts the active passage to `/stage` WebSocket.
    pub fn switch_bible_version(&self, version: String) -> Result<String, FfiError> {
        let candidate = self.bibles_dir.join(format!("{version}.kfb"));
        if !candidate.exists() {
            return Err(FfiError::Bible {
                msg: format!("Version '{version}' not found at {}", candidate.display()),
            });
        }
        let new_store = Arc::new(
            BibleStore::open(&candidate).map_err(|e| FfiError::Bible { msg: e.to_string() })?,
        );
        let label = new_store.translation().to_string();
        {
            let mut bguard = self.bible.write().map_err(|_| FfiError::LockPoisoned)?;
            *bguard = Arc::clone(&new_store);
        }
        {
            let mut engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
            engine.replace_bible(Arc::clone(&new_store));
            if let Ok(srv_guard) = self.stage_server.lock() {
                if let Some(srv) = srv_guard.as_ref() {
                    let hl = self
                        .highlighted_words
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    let payload = build_stage_payload(&new_store, &engine, &hl);
                    srv.publish(&payload);
                }
            }
        }
        Ok(label)
    }

    /// Starts the embedded local `llama-server` (Gemma 3 1B Metal) for Graph-RAG semantic routing.
    pub fn start_llm_router(&self, model_path: String, port: u16) -> Result<String, FfiError> {
        let mut guard = self.llm_router.lock().map_err(|_| FfiError::LockPoisoned)?;
        if let Some(existing) = guard.as_ref() {
            return Ok(existing.model_name().to_string());
        }
        let handle = GemmaRouterHandle::start(&model_path, port)
            .map_err(|e| FfiError::LlmRouter { msg: e.to_string() })?;
        let name = handle.model_name().to_string();
        *guard = Some(handle);
        Ok(name)
    }

    pub fn stop_llm_router(&self) -> Result<(), FfiError> {
        let mut guard = self.llm_router.lock().map_err(|_| FfiError::LockPoisoned)?;
        if let Some(mut handle) = guard.take() {
            handle.stop();
        }
        Ok(())
    }

    pub fn is_llm_router_active(&self) -> bool {
        self.llm_router
            .lock()
            .map(|g| g.as_ref().is_some_and(|h| h.is_healthy()))
            .unwrap_or(false)
    }

    /// Number of verses currently indexed in the active sermon's CSR subgraph.
    pub fn sermon_scope_size(&self) -> u32 {
        self.engine
            .lock()
            .map(|e| e.sermon_scope_size() as u32)
            .unwrap_or(0)
    }

    /// Starts live offline microphone listening (`rtrb` + VAD + Whisper Metal in Spanish).
    pub fn start_listening(&self, model_path: String) -> Result<(), FfiError> {
        let mut mic_guard = self.live_mic.lock().map_err(|_| FfiError::LockPoisoned)?;
        if mic_guard.is_some() {
            return Ok(());
        }

        let stt = WhisperStt::load(&model_path)
            .map_err(|e| FfiError::AudioStt { msg: e.to_string() })?;

        let bible_lock = Arc::clone(&self.bible);
        let engine_arc = Arc::clone(&self.engine);
        let queue_arc = Arc::clone(&self.live_queue);
        let server_arc = Arc::clone(&self.stage_server);
        let llm_arc = Arc::clone(&self.llm_router);
        let notes_arc = Arc::clone(&self.manuscript_sections);
        let rolling_arc = Arc::clone(&self.rolling_speech);
        let last_llm_arc = Arc::clone(&self.last_auto_llm_ms);
        let hl_arc = Arc::clone(&self.highlighted_words);
        let started_at = self.started_at;

        let handle = LiveMicHandle::start(stt, move |transcript| {
            let ts_ms = started_at.elapsed().as_millis() as u64;
            let trace_opt = process_transcript_with_graph_rag(
                &bible_lock,
                &engine_arc,
                &llm_arc,
                &notes_arc,
                &rolling_arc,
                &last_llm_arc,
                &hl_arc,
                &server_arc,
                &transcript.text,
                transcript.confidence,
                ts_ms,
            );
            if let Ok(mut q) = queue_arc.lock() {
                q.last_transcript = Some(transcript.text);
                if let Some(t) = trace_opt {
                    q.pending_traces.push(t.into());
                }
            }
        })
        .map_err(|e| FfiError::AudioStt { msg: e.to_string() })?;

        *mic_guard = Some(handle);
        Ok(())
    }

    pub fn stop_listening(&self) -> Result<(), FfiError> {
        let mut mic_guard = self.live_mic.lock().map_err(|_| FfiError::LockPoisoned)?;
        if let Some(handle) = mic_guard.take() {
            handle.stop();
        }
        let mut ext_guard = self
            .external_audio
            .lock()
            .map_err(|_| FfiError::LockPoisoned)?;
        if let Some(handle) = ext_guard.take() {
            handle.stop();
        }
        Ok(())
    }

    /// Starts the `rtrb` + VAD + Whisper pipeline fed by mobile audio (`AVAudioEngine` / `AudioRecord`).
    pub fn start_external_audio(
        &self,
        model_path: String,
        source_sample_rate: u32,
    ) -> Result<(), FfiError> {
        let mut ext_guard = self
            .external_audio
            .lock()
            .map_err(|_| FfiError::LockPoisoned)?;
        if ext_guard.is_some() {
            return Ok(());
        }
        let stt = WhisperStt::load(&model_path)
            .map_err(|e| FfiError::AudioStt { msg: e.to_string() })?;

        let bible_lock = Arc::clone(&self.bible);
        let engine_arc = Arc::clone(&self.engine);
        let queue_arc = Arc::clone(&self.live_queue);
        let server_arc = Arc::clone(&self.stage_server);
        let hl_arc = Arc::clone(&self.highlighted_words);
        let started_at = self.started_at;

        let pipeline = ExternalAudioPipeline::start(source_sample_rate, stt, move |transcript| {
            let ts_ms = started_at.elapsed().as_millis() as u64;
            let trace_opt = if let Ok(mut eng) = engine_arc.lock() {
                let tr = eng.ingest_transcript(&transcript.text, transcript.confidence, ts_ms);
                if let Ok(b) = bible_lock.read() {
                    sync_highlights_and_broadcast(&b, &eng, &tr, &hl_arc, &server_arc);
                }
                Some(tr.into())
            } else {
                None
            };
            if let Ok(mut q) = queue_arc.lock() {
                q.last_transcript = Some(transcript.text);
                if let Some(t) = trace_opt {
                    q.pending_traces.push(t);
                }
            }
        })
        .map_err(|e| FfiError::AudioStt { msg: e.to_string() })?;

        *ext_guard = Some(pipeline);
        Ok(())
    }

    /// Pushes mono `f32` PCM samples captured by iOS `AVAudioEngine` or Android `AudioRecord` into `rtrb`.
    pub fn push_external_audio_pcm(&self, samples: Vec<f32>) -> Result<(), FfiError> {
        let ext_guard = self
            .external_audio
            .lock()
            .map_err(|_| FfiError::LockPoisoned)?;
        if let Some(pipeline) = ext_guard.as_ref() {
            pipeline.push_mono_f32(&samples);
        }
        Ok(())
    }

    pub fn is_listening(&self) -> bool {
        let mic = self.live_mic.lock().map(|g| g.is_some()).unwrap_or(false);
        let ext = self
            .external_audio
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false);
        mic || ext
    }

    /// Non-blocking poll for Compose UI (~30Hz) returning live RMS level, last transcript, and new traces.
    pub fn poll_live_events(&self) -> Result<FfiLiveSnapshot, FfiError> {
        let (is_listening, mic_level_rms) = {
            let guard = self.live_mic.lock().map_err(|_| FfiError::LockPoisoned)?;
            if let Some(h) = guard.as_ref() {
                (true, h.current_rms())
            } else {
                let ext = self
                    .external_audio
                    .lock()
                    .map_err(|_| FfiError::LockPoisoned)?;
                match ext.as_ref() {
                    Some(p) => (true, p.current_rms()),
                    None => (false, 0.0),
                }
            }
        };
        let mut q = self.live_queue.lock().map_err(|_| FfiError::LockPoisoned)?;
        let new_traces = std::mem::take(&mut q.pending_traces);
        Ok(FfiLiveSnapshot {
            is_listening,
            mic_level_rms,
            last_transcript: q.last_transcript.clone(),
            new_traces,
        })
    }

    pub fn save_theme_preset(&self, name: String, theme: FfiThemeConfig) -> Result<(), FfiError> {
        let storage = self.storage.lock().map_err(|_| FfiError::LockPoisoned)?;
        storage
            .save_theme_preset(&name, &theme.into())
            .map_err(|e| FfiError::Storage { msg: e.to_string() })
    }

    pub fn list_theme_presets(&self) -> Result<Vec<FfiThemePreset>, FfiError> {
        let storage = self.storage.lock().map_err(|_| FfiError::LockPoisoned)?;
        let list = storage
            .list_theme_presets()
            .map_err(|e| FfiError::Storage { msg: e.to_string() })?;
        Ok(list
            .into_iter()
            .map(|(name, theme)| FfiThemePreset {
                name,
                theme: theme.into(),
            })
            .collect())
    }

    /// Starts the local Wi-Fi `/stage` WebSocket projection server and returns URL + QR matrix.
    pub fn start_stage_server(&self, port: u16) -> Result<FfiStageServerInfo, FfiError> {
        let mut srv_guard = self
            .stage_server
            .lock()
            .map_err(|_| FfiError::LockPoisoned)?;
        if let Some(existing) = srv_guard.as_ref() {
            return Ok(server_info_to_ffi(existing.info()));
        }

        let initial_payload = {
            let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
            let eng = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
            let hl = self
                .highlighted_words
                .lock()
                .map_err(|_| FfiError::LockPoisoned)?;
            build_stage_payload(&bible, &eng, &hl)
        };

        let controller: Arc<dyn RemoteController> = Arc::new(SessionRemoteController {
            bible: Arc::clone(&self.bible),
            engine: Arc::clone(&self.engine),
            highlighted_words: Arc::clone(&self.highlighted_words),
            stage_server: Arc::clone(&self.stage_server),
            live_queue: Arc::clone(&self.live_queue),
            started_at: self.started_at,
            frozen: Mutex::new(false),
            blackout: Mutex::new(false),
        });

        let handle = StageServerHandle::start_with_controller(
            port,
            initial_payload,
            Some(self.assets_dir.clone()),
            Some(controller),
        )
        .map_err(|e| FfiError::StageServer { msg: e.to_string() })?;
        let ffi_info = server_info_to_ffi(handle.info());
        *srv_guard = Some(handle);
        Ok(ffi_info)
    }

    pub fn stop_stage_server(&self) -> Result<(), FfiError> {
        let mut srv_guard = self
            .stage_server
            .lock()
            .map_err(|_| FfiError::LockPoisoned)?;
        if let Some(handle) = srv_guard.take() {
            handle.stop();
        }
        Ok(())
    }

    pub fn stage_server_info(&self) -> Result<Option<FfiStageServerInfo>, FfiError> {
        let srv_guard = self
            .stage_server
            .lock()
            .map_err(|_| FfiError::LockPoisoned)?;
        Ok(srv_guard.as_ref().map(|h| server_info_to_ffi(h.info())))
    }

    pub fn translation(&self) -> String {
        self.bible
            .read()
            .map(|b| b.translation().to_string())
            .unwrap_or_else(|_| "RVR1960".to_string())
    }

    pub fn verse_count(&self) -> u32 {
        self.bible
            .read()
            .map(|b| b.verse_count() as u32)
            .unwrap_or(0)
    }

    pub fn ingest_transcript(
        &self,
        transcript: String,
        confidence: f32,
        timestamp_ms: u64,
    ) -> Result<FfiDecisionTrace, FfiError> {
        process_transcript_with_graph_rag(
            &self.bible,
            &self.engine,
            &self.llm_router,
            &self.manuscript_sections,
            &self.rolling_speech,
            &self.last_auto_llm_ms,
            &self.highlighted_words,
            &self.stage_server,
            &transcript,
            confidence,
            timestamp_ms,
        )
        .map(Into::into)
        .ok_or(FfiError::LockPoisoned)
    }

    pub fn update_theme(
        &self,
        theme: FfiThemeConfig,
        timestamp_ms: u64,
    ) -> Result<FfiDecisionTrace, FfiError> {
        let domain_theme: ThemeConfig = theme.into();
        if let Ok(storage) = self.storage.lock() {
            let _ = storage.save_active_theme(&domain_theme);
        }
        let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
        let mut engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        let trace = engine.update_theme(domain_theme, timestamp_ms);
        sync_highlights_and_broadcast(
            &bible,
            &engine,
            &trace,
            &self.highlighted_words,
            &self.stage_server,
        );
        Ok(trace.into())
    }

    pub fn set_freeze(
        &self,
        frozen: bool,
        timestamp_ms: u64,
    ) -> Result<FfiDecisionTrace, FfiError> {
        let mut engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        Ok(engine.set_freeze(frozen, timestamp_ms).into())
    }

    pub fn undo(&self, timestamp_ms: u64) -> Result<Option<FfiDecisionTrace>, FfiError> {
        let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
        let mut engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        let trace = engine.undo(timestamp_ms);
        if let Some(ref tr) = trace {
            sync_highlights_and_broadcast(
                &bible,
                &engine,
                tr,
                &self.highlighted_words,
                &self.stage_server,
            );
        }
        Ok(trace.map(Into::into))
    }

    pub fn manual_jump(
        &self,
        scene_id: u32,
        timestamp_ms: u64,
    ) -> Result<Option<FfiDecisionTrace>, FfiError> {
        let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
        let mut engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        let trace = engine.manual_jump(scene_id, timestamp_ms);
        if let Some(ref tr) = trace {
            sync_highlights_and_broadcast(
                &bible,
                &engine,
                tr,
                &self.highlighted_words,
                &self.stage_server,
            );
        }
        Ok(trace.map(Into::into))
    }

    pub fn clear_overlay(&self, timestamp_ms: u64) -> Result<FfiDecisionTrace, FfiError> {
        if let Ok(mut os) = self.original_study.lock() {
            *os = None;
        }
        let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
        let mut engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        let trace = engine.clear_overlay(timestamp_ms);
        sync_highlights_and_broadcast(
            &bible,
            &engine,
            &trace,
            &self.highlighted_words,
            &self.stage_server,
        );
        Ok(trace.into())
    }

    /// Broadcasts (or clears) the selected Greek/Hebrew Strong's word card to WebSocket `/stage`.
    pub fn set_original_study(
        &self,
        spanish: String,
        original: String,
        transliteration: String,
        strong: String,
        language: String,
        meaning: String,
    ) -> Result<(), FfiError> {
        let dto = StageOriginalStudyDto {
            spanish,
            original,
            transliteration,
            strong,
            language,
            meaning,
        };
        if let Ok(mut os) = self.original_study.lock() {
            *os = Some(dto.clone());
        }
        let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
        let eng = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        let hl = self
            .highlighted_words
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        if let Ok(guard) = self.stage_server.lock() {
            if let Some(srv) = guard.as_ref() {
                let mut payload = build_stage_payload(&bible, &eng, &hl);
                payload.original_study = Some(dto);
                srv.publish(&payload);
            }
        }
        Ok(())
    }

    pub fn clear_original_study(&self) -> Result<(), FfiError> {
        if let Ok(mut os) = self.original_study.lock() {
            *os = None;
        }
        let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
        let eng = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        let hl = self
            .highlighted_words
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        if let Ok(guard) = self.stage_server.lock() {
            if let Some(srv) = guard.as_ref() {
                let payload = build_stage_payload(&bible, &eng, &hl);
                srv.publish(&payload);
            }
        }
        Ok(())
    }

    /// Directly projects a verse/range from a manual console query ("Juan 3:16", "Salmos 23:1-4", or text).
    pub fn manual_project_query(
        &self,
        query: String,
        timestamp_ms: u64,
    ) -> Result<Option<FfiDecisionTrace>, FfiError> {
        let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
        let mut engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        let trace = engine.manual_project_query(&query, timestamp_ms);
        if let Some(ref tr) = trace {
            sync_highlights_and_broadcast(
                &bible,
                &engine,
                tr,
                &self.highlighted_words,
                &self.stage_server,
            );
        }
        Ok(trace.map(Into::into))
    }

    /// Two-tier autocomplete suggestions: presentation/document verses first, then full RVR1960 similarity.
    pub fn suggest_verses(
        &self,
        query: String,
        limit: u32,
    ) -> Result<Vec<FfiVerseSuggestion>, FfiError> {
        let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
        let engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        let suggestions = bible.suggest_verses(&query, engine.sermon_scope(), limit as usize);
        Ok(suggestions
            .into_iter()
            .map(|s| FfiVerseSuggestion {
                start_id: s.start_id,
                end_id: s.end_id,
                reference_label: s.reference_label,
                preview_text: s.preview_text,
                in_sermon: s.in_sermon,
            })
            .collect())
    }

    /// Projects a specific verse/range chosen from autocomplete suggestions.
    pub fn project_passage_ids(
        &self,
        start_id: u32,
        end_id: u32,
        timestamp_ms: u64,
    ) -> Result<FfiDecisionTrace, FfiError> {
        let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
        let mut engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        let trace = engine.project_passage_ids(start_id, end_id, timestamp_ms);
        sync_highlights_and_broadcast(
            &bible,
            &engine,
            &trace,
            &self.highlighted_words,
            &self.stage_server,
        );
        Ok(trace.into())
    }

    pub fn set_require_intent(&self, required: bool) -> Result<(), FfiError> {
        let mut engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        engine.set_require_intent_for_idea_match(required);
        Ok(())
    }

    pub fn is_require_intent(&self) -> bool {
        self.engine
            .lock()
            .map(|e| e.require_intent_for_idea_match())
            .unwrap_or(true)
    }

    /// Imports a `.pptx`, `.docx`, `.md`, or `.txt` sermon outline, indexes all Scripture references,
    /// persists it to `redb`, and activates it live on stage.
    pub fn import_sermon_document(
        &self,
        file_path: String,
        timestamp_ms: u64,
    ) -> Result<FfiDecisionTrace, FfiError> {
        let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
        let mut sermon =
            import_document_with_assets(&file_path, &bible, Some(&self.assets_dir))
                .map_err(|e| FfiError::Import { msg: e.to_string() })?;
        let mut engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        sermon.default_theme = engine.theme();
        if let Ok(storage) = self.storage.lock() {
            let _ = storage.save_sermon(&sermon);
        }
        let trace = engine.load_sermon(sermon, timestamp_ms);
        sync_highlights_and_broadcast(
            &bible,
            &engine,
            &trace,
            &self.highlighted_words,
            &self.stage_server,
        );
        Ok(trace.into())
    }

    /// Imports one or multiple files: `.pptx`, `.pdf`, `.docx`, `.md`, `.txt`, or image(s)
    /// (`.png`, `.jpg`, `.jpeg`, `.webp`, `.bmp`, `.gif`).
    pub fn import_media_files(
        &self,
        file_paths: Vec<String>,
        timestamp_ms: u64,
    ) -> Result<FfiDecisionTrace, FfiError> {
        if file_paths.is_empty() {
            return Err(FfiError::Import {
                msg: "No se seleccionaron archivos".to_string(),
            });
        }
        let all_images = file_paths.iter().all(|p| {
            matches!(
                Path::new(p)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .as_deref(),
                Some("png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif")
            )
        });
        if all_images {
            let paths: Vec<PathBuf> = file_paths.into_iter().map(PathBuf::from).collect();
            let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
            let mut sermon =
                import_image_files_to_sermon(&paths, &bible, Some(&self.assets_dir))
                    .map_err(|e| FfiError::Import { msg: e.to_string() })?;
            let mut engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
            sermon.default_theme = engine.theme();
            if let Ok(storage) = self.storage.lock() {
                let _ = storage.save_sermon(&sermon);
            }
            let trace = engine.load_sermon(sermon, timestamp_ms);
            sync_highlights_and_broadcast(
                &bible,
                &engine,
                &trace,
                &self.highlighted_words,
                &self.stage_server,
            );
            Ok(trace.into())
        } else {
            self.import_sermon_document(file_paths[0].clone(), timestamp_ms)
        }
    }

    /// Loads the preacher's spoken manuscript/notes (`.docx`, `.md`, `.txt`) WITHOUT replacing the
    /// active presentation slides. Pre-indexes every cited and quoted Bible verse into the CSR
    /// sermon subgraph and aligns manuscript excerpts to each slide for the calm Gemma 3 1B copilot.
    pub fn load_sermon_notes(&self, file_path: String) -> Result<u32, FfiError> {
        let paragraphs = extract_plain_paragraphs(&file_path)
            .map_err(|e| FfiError::Import { msg: e.to_string() })?;
        if paragraphs.is_empty() {
            return Err(FfiError::Import {
                msg: "El archivo de notas no contiene texto legible".to_string(),
            });
        }

        let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
        let mut discovered_verses: Vec<u32> = Vec::new();
        for p in &paragraphs {
            // 1. Explicit citations (e.g., "Mateo 4:3", "2 Reyes 6:15-18", "Éxodo 15")
            if let Some(parsed) = kf_bible::parse_spanish_reference(p) {
                if let Ok((s, e)) = bible.resolve_reference(&parsed) {
                    for vid in s..=e.min(s + 12) {
                        discovered_verses.push(vid);
                    }
                }
            }
            // 2. Quoted or strongly paraphrased verses inside the manuscript paragraph
            let tokens = kf_bible::normalize::tokenize_spanish(p);
            if tokens.len() >= 5 {
                for (vid, hits, score) in bible.retrieve_top_candidates_in_scope(&tokens, None, 2) {
                    if hits >= 4 && score >= 14.0 {
                        discovered_verses.push(vid);
                    }
                }
            }
        }

        let slide_token_sets: Vec<Vec<String>> = {
            let mut eng = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
            eng.add_to_sermon_scope(discovered_verses);
            eng.sermon()
                .scenes
                .iter()
                .map(|sc| {
                    let mut text = sc.title.clone();
                    for c in &sc.cues {
                        match &c.kind {
                            CueKind::KeywordSequence(kws) => {
                                text.push(' ');
                                text.push_str(&kws.join(" "));
                            }
                            CueKind::TriggerPhrase(p) => {
                                text.push(' ');
                                text.push_str(p);
                            }
                            _ => {}
                        }
                    }
                    kf_bible::normalize::tokenize_spanish(&text)
                })
                .collect()
        };
        let scene_count = slide_token_sets.len().max(1);

        // Monotonic semantic alignment: link each manuscript paragraph to the best-matching
        // slide (by shared distinctive tokens + smooth monotonic positional prior).
        let mut sections = vec![String::new(); scene_count];
        let total_p = paragraphs.len();
        let mut cur_slide: usize = 0;
        for (i, para) in paragraphs.iter().enumerate() {
            let expected = (i * scene_count) / total_p;
            let p_toks = kf_bible::normalize::tokenize_spanish(para);
            let search_end = (cur_slide + 3).min(scene_count);
            let mut best_s = cur_slide.max(expected.saturating_sub(1)).min(scene_count - 1);
            let mut best_score: f32 = -1.0;
            for (s_idx, s_toks) in slide_token_sets
                .iter()
                .enumerate()
                .take(search_end)
                .skip(cur_slide)
            {
                let overlap = p_toks
                    .iter()
                    .filter(|t| t.len() >= 4 && s_toks.iter().any(|st| st == *t))
                    .count() as f32;
                let dist_penalty = (s_idx as f32 - expected as f32).abs() * 0.35;
                let score = overlap * 2.0 - dist_penalty;
                if score > best_score {
                    best_score = score;
                    best_s = s_idx;
                }
            }
            cur_slide = best_s;
            let slot = &mut sections[cur_slide];
            if !slot.is_empty() {
                slot.push_str(" | ");
            }
            if slot.chars().count() < 280 {
                let take_n = 280usize.saturating_sub(slot.chars().count());
                let chunk: String = para.chars().take(take_n).collect();
                slot.push_str(&chunk);
            }
        }

        if let Ok(mut guard) = self.manuscript_sections.write() {
            *guard = sections;
        }
        Ok(total_p as u32)
    }

    /// Returns the manuscript note excerpt aligned to each slide index (empty if no notes loaded).
    pub fn get_scene_notes(&self) -> Vec<String> {
        self.manuscript_sections
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Appends one or more image slides (`.png`, `.jpg`, `.jpeg`, `.webp`) to the active sermon
    /// without replacing existing PPTX/PDF slides.
    pub fn append_image_files(
        &self,
        file_paths: Vec<String>,
        timestamp_ms: u64,
    ) -> Result<FfiDecisionTrace, FfiError> {
        if file_paths.is_empty() {
            return Err(FfiError::Import {
                msg: "No se seleccionaron imágenes".to_string(),
            });
        }
        let paths: Vec<PathBuf> = file_paths.into_iter().map(PathBuf::from).collect();
        let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
        let extra = import_image_files_to_sermon(&paths, &bible, Some(&self.assets_dir))
            .map_err(|e| FfiError::Import { msg: e.to_string() })?;
        let mut engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        let mut sermon = engine.sermon().clone();
        let start_idx = sermon.scenes.len() as u32;
        for (offset, mut sc) in extra.scenes.into_iter().enumerate() {
            sc.index = start_idx + offset as u32;
            sermon.scenes.push(sc);
        }
        if let Ok(storage) = self.storage.lock() {
            let _ = storage.save_sermon(&sermon);
        }
        let trace = engine.load_sermon(sermon, timestamp_ms);
        let jump_tr = engine.manual_jump(start_idx, timestamp_ms).unwrap_or(trace);
        sync_highlights_and_broadcast(
            &bible,
            &engine,
            &jump_tr,
            &self.highlighted_words,
            &self.stage_server,
        );
        Ok(jump_tr.into())
    }

    pub fn get_current_theme(&self) -> Result<FfiThemeConfig, FfiError> {
        let engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        Ok(engine.theme().into())
    }

    pub fn get_scenes(&self) -> Result<Vec<FfiSceneSummary>, FfiError> {
        let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
        let engine = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
        let out = engine
            .sermon()
            .scenes
            .iter()
            .map(|s| {
                let (media_kind, subtitle, image_path) = match &s.media {
                    SceneMedia::Blank => ("blank".to_string(), String::new(), None),
                    SceneMedia::TitleCard { title, subtitle } => (
                        "title".to_string(),
                        subtitle.clone().unwrap_or_else(|| title.clone()),
                        None,
                    ),
                    SceneMedia::ImageAsset { asset_key, .. } => (
                        "image".to_string(),
                        asset_key.clone(),
                        Some(self.assets_dir.join(asset_key).to_string_lossy().to_string()),
                    ),
                    SceneMedia::Passage {
                        start_id, end_id, ..
                    } => (
                        "passage".to_string(),
                        format_range_label(&bible, *start_id, *end_id),
                        None,
                    ),
                };
                FfiSceneSummary {
                    index: s.index,
                    title: s.title.clone(),
                    media_kind,
                    subtitle,
                    image_path,
                }
            })
            .collect();
        Ok(out)
    }

    /// Hydrates a contiguous O(1) verse slice `[start_id..=end_id]` from `.kfb` for stage display.
    pub fn get_passage_verses(
        &self,
        start_id: u32,
        end_id: u32,
    ) -> Result<Vec<FfiVerse>, FfiError> {
        let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
        let slice = bible
            .passage_slice(start_id, end_id)
            .map_err(|e| FfiError::Bible { msg: e.to_string() })?;

        let mut verses = Vec::with_capacity(slice.len());
        for v in slice {
            let book_name = bible
                .book_meta(v.book_id)
                .map(|b| b.name.as_str().to_string())
                .unwrap_or_else(|| format!("Libro {}", v.book_id));
            verses.push(FfiVerse {
                id: v.id.to_native(),
                book_name,
                chapter: v.chapter.to_native(),
                verse: v.verse.to_native(),
                text: clean_verse_text(v.text.as_str()),
            });
        }
        Ok(verses)
    }

    /// Explicit 2-stage Graph-RAG semantic inference (used by the "🧠 Inferir" button):
    /// 1. Exact parsed citation or strong FST/CSR Graph-RAG retrieval (< 1 ms, 0 hallucinations).
    /// 2. Grounded Gemma 3 1B reranker with top-3 verified RVR1960 candidates for paraphrases/commands.
    pub fn infer_semantic_query(
        &self,
        query: String,
        timestamp_ms: u64,
    ) -> Result<FfiDecisionTrace, FfiError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(DecisionTrace {
                timestamp_ms,
                scene_before: 0,
                scene_after: 0,
                reason: kf_domain::DecisionReason::NoMatch,
                deltas: Vec::new(),
            }
            .into());
        }

        // Stage 0: Explicit navigation commands ("siguiente", "continuemos", "en la siguiente diapositiva",
        //          "siguiente imagen", "volvamos a la imagen", "diapositiva anterior")
        {
            let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
            let mut eng = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;
            let nav_try = eng.ingest_transcript(trimmed, 0.98, timestamp_ms);
            if matches!(
                nav_try.reason,
                kf_domain::DecisionReason::SceneAdvanced
                    | kf_domain::DecisionReason::ManualOverride
                    | kf_domain::DecisionReason::PassageProjected
            ) {
                sync_highlights_and_broadcast(
                    &bible,
                    &eng,
                    &nav_try,
                    &self.highlighted_words,
                    &self.stage_server,
                );
                return Ok(nav_try.into());
            }
        }

        // Stage 1: Exact citation or high-precision Graph-RAG lexical retrieval (< 1 ms)
        {
            let bible = self.bible.read().map_err(|_| FfiError::LockPoisoned)?;
            let mut eng = self.engine.lock().map_err(|_| FfiError::LockPoisoned)?;

            if let Some(parsed) = kf_bible::parse_spanish_reference(trimmed) {
                if let Ok((s, e)) = bible.resolve_reference(&parsed) {
                    let tr = eng.project_passage_ids(s, e, timestamp_ms);
                    sync_highlights_and_broadcast(
                        &bible,
                        &eng,
                        &tr,
                        &self.highlighted_words,
                        &self.stage_server,
                    );
                    return Ok(tr.into());
                }
            }

            let norm_q = kf_bible::normalize_spanish(trimmed);
            let effective_query = kf_engine::extract_intent_clause(&norm_q).unwrap_or(&norm_q);
            let tokens = kf_bible::normalize::tokenize_spanish(effective_query);
            let scope = eng.sermon_scope();
            let top_in_sermon = if !scope.is_empty() {
                bible.retrieve_top_candidates_in_scope(&tokens, Some(scope), 3)
            } else {
                Vec::new()
            };
            let top_global = bible.retrieve_top_candidates_in_scope(&tokens, None, 3);

            // Pick sermon CSR match first if strong; let global win if it has strictly more matched terms
            let chosen = match (top_in_sermon.first(), top_global.first()) {
                (Some(&(s_vid, s_hits, _)), Some(&(g_vid, g_hits, g_score))) => {
                    if g_hits > s_hits && (g_hits >= 3 || (g_hits >= 2 && g_score >= 10.5)) {
                        Some(g_vid)
                    } else if s_hits >= 2 {
                        Some(s_vid)
                    } else {
                        None
                    }
                }
                (Some(&(s_vid, s_hits, _)), None) if s_hits >= 2 => Some(s_vid),
                (None, Some(&(g_vid, g_hits, g_score)))
                    if g_hits >= 3 || (g_hits >= 2 && g_score >= 10.5) =>
                {
                    Some(g_vid)
                }
                _ => None,
            };

            if let Some(vid) = chosen {
                let tr = eng.project_passage_ids(vid, vid, timestamp_ms);
                sync_highlights_and_broadcast(
                    &bible,
                    &eng,
                    &tr,
                    &self.highlighted_words,
                    &self.stage_server,
                );
                return Ok(tr.into());
            }
        }

        // Stage 2: Full Graph-RAG + Grounded Gemma 3 1B Metal reranker
        process_transcript_with_graph_rag(
            &self.bible,
            &self.engine,
            &self.llm_router,
            &self.manuscript_sections,
            &self.rolling_speech,
            &self.last_auto_llm_ms,
            &self.highlighted_words,
            &self.stage_server,
            trimmed,
            0.95,
            timestamp_ms,
        )
        .map(Into::into)
        .ok_or(FfiError::LockPoisoned)
    }
}

fn clean_verse_text(raw: &str) -> String {
    raw.replace("__", "")
        .replace('_', "")
        .replace("/n", "\n")
        .trim()
        .to_string()
}

fn has_biblical_intent_cue(norm_text: &str) -> bool {
    kf_engine::has_intent_trigger(norm_text)
}

#[allow(clippy::too_many_arguments)]
fn process_transcript_with_graph_rag(
    bible_lock: &Arc<RwLock<Arc<BibleStore>>>,
    engine_arc: &Arc<Mutex<KerygmaEngine<Arc<BibleStore>>>>,
    llm_arc: &Arc<Mutex<Option<GemmaRouterHandle>>>,
    notes_arc: &Arc<RwLock<Vec<String>>>,
    rolling_arc: &Arc<Mutex<Vec<(u64, String)>>>,
    last_auto_llm_ms: &Arc<Mutex<u64>>,
    hl_arc: &Arc<Mutex<Vec<u16>>>,
    server_arc: &Arc<Mutex<Option<StageServerHandle>>>,
    transcript: &str,
    confidence: f32,
    ts_ms: u64,
) -> Option<DecisionTrace> {
    // 0. Maintain 12-second rolling speech buffer so pauses after "la Escritura dice..."
    //    or multi-clause pulpit ideas ("con armas carnales... son poderosas") stay together.
    let rolling_utterance = {
        let mut buf = rolling_arc.lock().ok()?;
        let cutoff = ts_ms.saturating_sub(12_000);
        buf.retain(|(t, _)| *t >= cutoff);
        let cleaned = transcript.trim();
        if !cleaned.is_empty() {
            buf.push((ts_ms, cleaned.to_string()));
        }
        buf.iter()
            .map(|(_, s)| s.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    };

    // 1. Fast path (< 2ms pure Rust)
    let (fast_trace, rag_ctx_opt) = {
        let bible = bible_lock.read().ok()?;
        let mut eng = engine_arc.lock().ok()?;
        let tr = eng.ingest_transcript(transcript, confidence, ts_ms);
        if tr.reason != kf_domain::DecisionReason::NoMatch {
            if let Ok(mut buf) = rolling_arc.lock() {
                buf.clear();
            }
            sync_highlights_and_broadcast(&bible, &eng, &tr, hl_arc, server_arc);
            return Some(tr);
        }

        // If this chunk is ONLY a bare intro connector ("la Escritura dice"), keep it in
        // `rolling_speech` and wait for the following clause (which arrives 0.3–2s later!).
        let norm_t = kf_bible::normalize_spanish(transcript);
        let is_bare_connector = matches!(
            norm_t.as_str(),
            "la palabra de dios"
                | "la palabra de dios dice"
                | "la palabra de dios nos dice"
                | "la palabra de dios nos habla"
                | "en la palabra de dios"
                | "en la palabra de dios dice"
                | "la palabra nos habla"
                | "la palabra dice"
                | "la escritura dice"
                | "la escritura nos dice"
                | "la escritura nos habla"
                | "en la escritura dice"
                | "la biblia dice"
                | "la biblia nos dice"
                | "la biblia nos habla"
                | "la biblia nos ensena"
                | "busquemos en la escritura"
                | "busquemos en la biblia"
                | "busquemos en la palabra"
                | "vamos a leer"
                | "escrito esta"
                | "esta escrito"
                | "como dice el senor"
                | "como dice la palabra"
        );
        if eng.is_frozen()
            || is_bare_connector
            || rolling_utterance.split_whitespace().count() < 3
        {
            return Some(tr);
        }

        let norm_rolling = kf_bible::normalize_spanish(&rolling_utterance);
        let has_biblical_intent = has_biblical_intent_cue(&norm_rolling);

        let cur_idx = eng.current_scene() as usize;
        let current_slide_title = eng
            .sermon()
            .scenes
            .get(cur_idx)
            .map(|s| s.title.clone())
            .unwrap_or_default();
        let next_scene = eng.sermon().scenes.get(cur_idx + 1);
        let next_slide_title = next_scene.map(|s| s.title.clone());
        let next_slide_keywords: Vec<String> = next_scene
            .map(|s| {
                s.cues
                    .iter()
                    .flat_map(|c| match &c.kind {
                        CueKind::KeywordSequence(kws) => kws.clone(),
                        CueKind::TriggerPhrase(p) => vec![p.clone()],
                        _ => vec![],
                    })
                    .take(6)
                    .collect()
            })
            .unwrap_or_default();

        let active_passage_ref = eng
            .active_passage()
            .map(|(s, e)| format_range_label(&bible, s, e));

        // Strict 2-Tier Graph-RAG Scope Lock over the 8-second rolling window:
        // - Tier 1 (Normal preaching, !has_biblical_intent && !scope.is_empty()):
        //   ONLY retrieve candidates from `sermon_scope` (PPT/Keynote + Notes).
        //   NEVER backfill from the global 31,103-verse Bible!
        // - Tier 2 (Explicit biblical intent cue OR no sermon scope loaded):
        //   Prioritize `sermon_scope`, then unlock full RVR1960.kfb (31,103 verses).
        let effective_clause =
            kf_engine::extract_intent_clause(&norm_rolling).unwrap_or(&norm_rolling);
        let tokens = kf_bible::normalize::tokenize_spanish(effective_clause);
        let scope = eng.sermon_scope();
        let mut top_ids = if !scope.is_empty() {
            bible.retrieve_top_candidates_in_scope(&tokens, Some(scope), 5)
        } else {
            Vec::new()
        };
        if (scope.is_empty() || has_biblical_intent) && top_ids.len() < 5 {
            for cand in bible.retrieve_top_candidates_in_scope(&tokens, None, 5) {
                if !top_ids.iter().any(|(vid, _, _)| *vid == cand.0) {
                    top_ids.push(cand);
                }
            }
        }
        let top_hits = top_ids.first().map(|(_, h, _)| *h).unwrap_or(0);
        let top_score = top_ids.first().map(|(_, _, sc)| *sc).unwrap_or(0.0);
        let strong_sermon_idea =
            !scope.is_empty() && !has_biblical_intent && top_hits >= 2 && top_score >= 12.0;
        let verified_candidate_ids: Vec<u32> = top_ids.iter().take(5).map(|(vid, _, _)| *vid).collect();
        let candidate_verses: Vec<String> = top_ids
            .into_iter()
            .take(5)
            .filter_map(|(vid, _, _)| {
                let v = bible.verse(vid)?;
                let label = format_range_label(&bible, vid, vid);
                let text = clean_verse_text(v.text.as_str());
                let short: String = text.chars().take(100).collect();
                Some(format!("{label}: {short}"))
            })
            .collect();

        let (current_notes_excerpt, next_notes_excerpt) = notes_arc
            .read()
            .map(|secs| {
                let cur_n = secs.get(cur_idx).cloned().filter(|s| !s.is_empty());
                let nxt_n = secs.get(cur_idx + 1).cloned().filter(|s| !s.is_empty());
                (cur_n, nxt_n)
            })
            .unwrap_or((None, None));

        // Pre-LLM Signal Gate: never wake Gemma on casual prayer/filler unless there is
        // genuine biblical intent, >= 3 overlapping verse words, an active verse to return from,
        // or >= 2 overlapping keywords with the NEXT slide / next notes!
        let next_slide_overlap = {
            let mut nxt_text = next_slide_title.clone().unwrap_or_default();
            if let Some(ref nn) = next_notes_excerpt {
                nxt_text.push(' ');
                nxt_text.push_str(nn);
            }
            if !next_slide_keywords.is_empty() {
                nxt_text.push(' ');
                nxt_text.push_str(&next_slide_keywords.join(" "));
            }
            let nxt_toks = kf_bible::normalize::tokenize_spanish(&nxt_text);
            tokens
                .iter()
                .filter(|t| t.len() >= 4 && nxt_toks.iter().any(|nt| nt == *t))
                .count()
        };
        // Manual-projection lock & 12-second calm reading dwell:
        // Never wake Gemma just to dismiss a verse the preacher manually searched/projected,
        // and give auto-projected verses at least 12s on screen before allowing auto-return.
        const AUTO_VERSE_MIN_DWELL_MS: u64 = 12_000;
        let can_auto_return = active_passage_ref.is_some()
            && !eng.is_manual_passage()
            && ts_ms.saturating_sub(eng.passage_shown_ms()) >= AUTO_VERSE_MIN_DWELL_MS;

        let has_real_signal = has_biblical_intent
            || top_hits >= 3
            || strong_sermon_idea
            || can_auto_return
            || next_slide_overlap >= 2;
        if !has_real_signal {
            return Some(tr);
        }

        (
            tr,
            Some((
                GraphRagContext {
                    utterance: rolling_utterance.clone(),
                    current_slide_title,
                    next_slide_title,
                    next_slide_keywords,
                    current_notes_excerpt,
                    next_notes_excerpt,
                    active_passage_ref: if can_auto_return {
                        active_passage_ref
                    } else {
                        None
                    },
                    has_biblical_intent,
                    candidate_verses,
                },
                verified_candidate_ids,
                top_hits,
                top_score,
            )),
        )
    };

    // 2. Semantic Graph-RAG path (embedded Gemma 3 1B via llama-server on Metal GPU)
    let Some((ctx, verified_candidate_ids, top_hits, top_score)) = rag_ctx_opt else {
        return Some(fast_trace);
    };

    // Calm pulpit dwell guardrail: never trigger two automatic LLM transitions within 4.0s
    const CALM_DWELL_MS: u64 = 4_000;
    if let Ok(last) = last_auto_llm_ms.lock() {
        if *last > 0 && ts_ms.saturating_sub(*last) < CALM_DWELL_MS {
            return Some(fast_trace);
        }
    }

    let action = {
        let guard = llm_arc.lock().ok()?;
        let Some(router) = guard.as_ref() else {
            return Some(fast_trace);
        };
        match router.classify_intent(&ctx) {
            Ok(act) => {
                eprintln!("[kf-llm-router] action={act:?}");
                act
            }
            Err(e) => {
                eprintln!("[kf-llm-router] err={e}");
                return Some(fast_trace);
            }
        }
    };

    if action == RouterAction::None {
        return Some(fast_trace);
    }

    let bible = bible_lock.read().ok()?;
    let mut eng = engine_arc.lock().ok()?;
    let cur = eng.current_scene();
    let routed_trace = match action {
        RouterAction::NextSlide => {
            if ((cur + 1) as usize) < eng.sermon().scenes.len() {
                eng.manual_jump(cur + 1, ts_ms)
            } else {
                None
            }
        }
        RouterAction::PrevSlide => {
            if cur > 0 {
                eng.manual_jump(cur - 1, ts_ms)
            } else {
                None
            }
        }
        RouterAction::ReturnToSlide => {
            // NEVER auto-dismiss a manually projected verse (from search bar / click),
            // and never auto-dismiss an auto-projected verse before 12 seconds of calm reading.
            const AUTO_VERSE_MIN_DWELL_MS: u64 = 12_000;
            if eng.is_manual_passage()
                || ts_ms.saturating_sub(eng.passage_shown_ms()) < AUTO_VERSE_MIN_DWELL_MS
            {
                eprintln!("[kf-llm-router] suppressed ReturnToSlide (manual lock or <12s dwell)");
                None
            } else {
                Some(eng.clear_overlay(ts_ms))
            }
        }
        RouterAction::ProjectVerse { reference } => {
            // Strict Grounding Gate: ONLY accept a verse suggested by Gemma if:
            // 1. It parses & resolves cleanly in RVR1960.kfb (short range <= 4 verses), AND
            // 2. At least one verse ID is in our verified Top-5 FST/CSR candidates (0 hallucinations!), AND
            // 3. Explicit biblical intent OR >= 3 content words OR strong high-IDF sermon-scope match, AND
            // 4. When !has_biblical_intent and sermon_scope is loaded, it MUST be inside sermon_scope!
            let scope_locked = !ctx.has_biblical_intent && !eng.sermon_scope().is_empty();
            let strong_sermon_match = scope_locked && top_hits >= 2 && top_score >= 12.0;
            let grounded = kf_bible::parse_spanish_reference(&reference)
                .and_then(|pr| bible.resolve_reference(&pr).ok())
                .filter(|&(s, e)| {
                    e >= s
                        && (e - s) <= 4
                        && (ctx.has_biblical_intent || top_hits >= 3 || strong_sermon_match)
                        && (s..=e).any(|vid| verified_candidate_ids.contains(&vid))
                        && (!scope_locked || (s..=e).any(|vid| eng.sermon_scope().contains(&vid)))
                });
            let Some((s, e)) = grounded else {
                eprintln!("[kf-llm-router] rejected ungrounded ref={reference:?}");
                return Some(fast_trace);
            };
            // Avoid distracting re-projection if the exact same verse is already live on Stage
            let already_active = eng.active_passage() == Some((s, e));
            if already_active {
                None
            } else {
                Some(eng.auto_project_passage_ids(s, e, ts_ms))
            }
        }
        RouterAction::HighlightWord { word } => Some(eng.ingest_transcript(
            &format!("observemos la palabra {word}"),
            0.95,
            ts_ms,
        )),
        RouterAction::None => None,
    };

    if let Some(tr) = routed_trace {
        if !tr.deltas.is_empty() {
            if let Ok(mut buf) = rolling_arc.lock() {
                buf.clear();
            }
            if let Ok(mut last) = last_auto_llm_ms.lock() {
                *last = ts_ms;
            }
        }
        sync_highlights_and_broadcast(&bible, &eng, &tr, hl_arc, server_arc);
        Some(tr)
    } else {
        Some(fast_trace)
    }
}

fn server_info_to_ffi(info: &kf_stage_server::StageServerInfo) -> FfiStageServerInfo {
    FfiStageServerInfo {
        url: info.url.clone(),
        port: info.port,
        qr_size: info.qr_size,
        qr_modules: info.qr_modules.clone(),
    }
}

fn sync_highlights_and_broadcast(
    bible: &BibleStore,
    engine: &KerygmaEngine<Arc<BibleStore>>,
    trace: &DecisionTrace,
    highlights: &Arc<Mutex<Vec<u16>>>,
    stage_server: &Arc<Mutex<Option<StageServerHandle>>>,
) {
    if trace.deltas.is_empty() {
        return;
    }
    let hl_snapshot = {
        let mut hl = match highlights.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        for delta in &trace.deltas {
            match delta {
                StageDelta::JumpToScene(_)
                | StageDelta::ShowPassage { .. }
                | StageDelta::ClearOverlay => hl.clear(),
                StageDelta::HighlightWord(w) => {
                    if !hl.contains(w) {
                        hl.push(*w);
                    }
                }
                StageDelta::UpdateTheme(_) | StageDelta::Freeze(_) => {}
            }
        }
        hl.clone()
    };

    if let Ok(guard) = stage_server.lock() {
        if let Some(srv) = guard.as_ref() {
            let payload = build_stage_payload(bible, engine, &hl_snapshot);
            srv.publish(&payload);
        }
    }
}

struct SessionRemoteController {
    bible: Arc<RwLock<Arc<BibleStore>>>,
    engine: Arc<Mutex<KerygmaEngine<Arc<BibleStore>>>>,
    highlighted_words: Arc<Mutex<Vec<u16>>>,
    stage_server: Arc<Mutex<Option<StageServerHandle>>>,
    live_queue: Arc<Mutex<LiveQueue>>,
    started_at: Instant,
    frozen: Mutex<bool>,
    blackout: Mutex<bool>,
}

impl SessionRemoteController {
    fn ts(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }
    fn push_trace(&self, tr: DecisionTrace) {
        if let Ok(mut q) = self.live_queue.lock() {
            q.pending_traces.push(tr.into());
        }
    }
}

impl RemoteController for SessionRemoteController {
    fn scenes(&self) -> Vec<RemoteSceneDto> {
        let Ok(bible) = self.bible.read() else {
            return Vec::new();
        };
        let Ok(eng) = self.engine.lock() else {
            return Vec::new();
        };
        eng.sermon()
            .scenes
            .iter()
            .map(|s| {
                let (media_kind, subtitle) = match &s.media {
                    SceneMedia::Blank => ("blank".to_string(), String::new()),
                    SceneMedia::TitleCard { title, subtitle } => (
                        "Texto".to_string(),
                        subtitle.clone().unwrap_or_else(|| title.clone()),
                    ),
                    SceneMedia::ImageAsset { asset_key, .. } => {
                        ("Imagen".to_string(), asset_key.clone())
                    }
                    SceneMedia::Passage {
                        start_id, end_id, ..
                    } => (
                        "Cita".to_string(),
                        format_range_label(&bible, *start_id, *end_id),
                    ),
                };
                RemoteSceneDto {
                    index: s.index,
                    title: s.title.clone(),
                    media_kind,
                    subtitle,
                }
            })
            .collect()
    }

    fn search(&self, query: &str) -> Vec<RemoteSuggestionDto> {
        let Ok(bible) = self.bible.read() else {
            return Vec::new();
        };
        let Ok(eng) = self.engine.lock() else {
            return Vec::new();
        };
        bible
            .suggest_verses(query, eng.sermon_scope(), 12)
            .into_iter()
            .map(|s| RemoteSuggestionDto {
                start_id: s.start_id,
                end_id: s.end_id,
                reference_label: s.reference_label,
                preview_text: s.preview_text,
                in_sermon: s.in_sermon,
            })
            .collect()
    }

    fn next_slide(&self) -> Result<(), String> {
        let bible = self.bible.read().map_err(|_| "lock")?;
        let mut eng = self.engine.lock().map_err(|_| "lock")?;
        let target = eng.current_scene() + 1;
        if (target as usize) < eng.sermon().scenes.len() {
            if let Some(tr) = eng.manual_jump(target, self.ts()) {
                sync_highlights_and_broadcast(
                    &bible,
                    &eng,
                    &tr,
                    &self.highlighted_words,
                    &self.stage_server,
                );
                self.push_trace(tr);
            }
        }
        Ok(())
    }

    fn prev_slide(&self) -> Result<(), String> {
        let bible = self.bible.read().map_err(|_| "lock")?;
        let mut eng = self.engine.lock().map_err(|_| "lock")?;
        let cur = eng.current_scene();
        if cur > 0 {
            if let Some(tr) = eng.manual_jump(cur - 1, self.ts()) {
                sync_highlights_and_broadcast(
                    &bible,
                    &eng,
                    &tr,
                    &self.highlighted_words,
                    &self.stage_server,
                );
                self.push_trace(tr);
            }
        }
        Ok(())
    }

    fn jump_slide(&self, index: u32) -> Result<(), String> {
        let bible = self.bible.read().map_err(|_| "lock")?;
        let mut eng = self.engine.lock().map_err(|_| "lock")?;
        if let Some(tr) = eng.manual_jump(index, self.ts()) {
            sync_highlights_and_broadcast(
                &bible,
                &eng,
                &tr,
                &self.highlighted_words,
                &self.stage_server,
            );
            self.push_trace(tr);
        }
        Ok(())
    }

    fn clear_overlay(&self) -> Result<(), String> {
        let bible = self.bible.read().map_err(|_| "lock")?;
        let mut eng = self.engine.lock().map_err(|_| "lock")?;
        let tr = eng.clear_overlay(self.ts());
        sync_highlights_and_broadcast(
            &bible,
            &eng,
            &tr,
            &self.highlighted_words,
            &self.stage_server,
        );
        self.push_trace(tr);
        Ok(())
    }

    fn project_ids(&self, start_id: u32, end_id: u32) -> Result<(), String> {
        let bible = self.bible.read().map_err(|_| "lock")?;
        let mut eng = self.engine.lock().map_err(|_| "lock")?;
        let tr = eng.project_passage_ids(start_id, end_id, self.ts());
        sync_highlights_and_broadcast(
            &bible,
            &eng,
            &tr,
            &self.highlighted_words,
            &self.stage_server,
        );
        self.push_trace(tr);
        Ok(())
    }

    fn toggle_freeze(&self) -> Result<bool, String> {
        let mut f = self.frozen.lock().map_err(|_| "lock")?;
        *f = !*f;
        let next = *f;
        let mut eng = self.engine.lock().map_err(|_| "lock")?;
        let tr = eng.set_freeze(next, self.ts());
        self.push_trace(tr);
        Ok(next)
    }

    fn toggle_blackout(&self) -> Result<bool, String> {
        let mut b = self.blackout.lock().map_err(|_| "lock")?;
        *b = !*b;
        let is_black = *b;
        let bible = self.bible.read().map_err(|_| "lock")?;
        let eng = self.engine.lock().map_err(|_| "lock")?;
        if let Ok(guard) = self.stage_server.lock() {
            if let Some(srv) = guard.as_ref() {
                let mut payload = build_stage_payload(&bible, &eng, &[]);
                if is_black {
                    payload.scene_title.clear();
                    payload.scene_subtitle.clear();
                    payload.image_url = None;
                    payload.passage_ref = None;
                    payload.verses.clear();
                }
                srv.publish(&payload);
            }
        }
        Ok(is_black)
    }
}

fn build_stage_payload(
    bible: &BibleStore,
    engine: &KerygmaEngine<Arc<BibleStore>>,
    highlighted_words: &[u16],
) -> StageBroadcastPayload {
    let scene = engine.sermon().scenes.get(engine.current_scene() as usize);
    let scene_title = scene
        .map(|s| s.title.clone())
        .unwrap_or_else(|| "KerygmaFlow".to_string());
    let scene_subtitle = scene
        .map(|s| match &s.media {
            SceneMedia::TitleCard { subtitle, .. } => subtitle.clone().unwrap_or_default(),
            SceneMedia::Passage {
                start_id, end_id, ..
            } => format_range_label(bible, *start_id, *end_id),
            _ => String::new(),
        })
        .unwrap_or_default();

    let (passage_ref, verses) = match engine.active_passage() {
        Some((s, e)) => {
            let vlist = bible
                .passage_slice(s, e)
                .map(|slice| {
                    slice
                        .iter()
                        .map(|v| StageVerseDto {
                            verse: v.verse.to_native(),
                            text: clean_verse_text(v.text.as_str()),
                        })
                        .collect()
                })
                .unwrap_or_default();
            (Some(format_range_label(bible, s, e)), vlist)
        }
        None => (None, Vec::new()),
    };

    let image_url = scene.and_then(|s| match &s.media {
        SceneMedia::ImageAsset { asset_key, .. } => Some(format!("/assets/{asset_key}")),
        _ => None,
    });

    StageBroadcastPayload {
        translation: bible.translation().to_string(),
        scene_title,
        scene_subtitle,
        image_url,
        passage_ref,
        verses,
        highlighted_words: highlighted_words.to_vec(),
        theme: engine.theme(),
        original_study: None,
    }
}

fn format_range_label(bible: &BibleStore, start_id: u32, end_id: u32) -> String {
    let Some(first) = bible.verse(start_id) else {
        return String::new();
    };
    let book = bible
        .book_meta(first.book_id)
        .map(|b| b.name.as_str())
        .unwrap_or("Escritura");
    let ch = first.chapter.to_native();
    let v1 = first.verse.to_native();
    if start_id == end_id {
        format!("{book} {ch}:{v1}")
    } else if let Some(last) = bible.verse(end_id) {
        format!("{book} {ch}:{v1}-{}", last.verse.to_native())
    } else {
        format!("{book} {ch}:{v1}")
    }
}

fn build_demo_sermon(store: &BibleStore) -> Sermon {
    let eph_22 = store.find_verse_id(49, 1, 22).unwrap_or(0);
    let eph_23 = store.find_verse_id(49, 1, 23).unwrap_or(0);
    let ps_23_1 = store.find_verse_id(19, 23, 1).unwrap_or(0);
    let ps_23_4 = store.find_verse_id(19, 23, 4).unwrap_or(0);
    let jn_3_16 = store.find_verse_id(43, 3, 16).unwrap_or(0);

    Sermon {
        id: "demo-kerygma-01".to_string(),
        title: "Cristo, Cabeza y Pastor".to_string(),
        speaker: "KerygmaFlow Demo".to_string(),
        default_theme: ThemeConfig::for_template(TemplateId::CinematicStory),
        scenes: vec![
            Scene {
                index: 0,
                title: "Portada: Cristo, Cabeza y Pastor".to_string(),
                media: SceneMedia::TitleCard {
                    title: "Cristo, Cabeza y Pastor".to_string(),
                    subtitle: Some("Efesios 1:22-23 · Salmos 23".to_string()),
                },
                cues: vec![],
            },
            Scene {
                index: 1,
                title: "Efesios 1:22-23 (Autoridad de Cristo)".to_string(),
                media: SceneMedia::Passage {
                    start_id: eph_22,
                    end_id: eph_23,
                    keywords: vec![],
                },
                cues: vec![Cue {
                    id: 1,
                    kind: CueKind::ScriptureRef {
                        start_id: eph_22,
                        end_id: eph_23,
                    },
                    min_confidence: 0.75,
                }],
            },
            Scene {
                index: 2,
                title: "Salmos 23:1-4 (Porción Expositiva)".to_string(),
                media: SceneMedia::Passage {
                    start_id: ps_23_1,
                    end_id: ps_23_4,
                    keywords: vec![],
                },
                cues: vec![Cue {
                    id: 2,
                    kind: CueKind::TriggerPhrase("el señor es nuestro pastor".to_string()),
                    min_confidence: 0.70,
                }],
            },
            Scene {
                index: 3,
                title: "Llamado Final: Juan 3:16".to_string(),
                media: SceneMedia::Passage {
                    start_id: jn_3_16,
                    end_id: jn_3_16,
                    keywords: vec![],
                },
                cues: vec![Cue {
                    id: 3,
                    kind: CueKind::TriggerPhrase("porque de tal manera".to_string()),
                    min_confidence: 0.75,
                }],
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn ffi_session_roundtrip_projects_persists_and_serves_stage() {
        let dir = tempdir().unwrap();
        let kfb = dir.path().join("rvr1960.kfb");
        let kfb_str = kfb.to_string_lossy().to_string();

        {
            let session = KerygmaSession::new_demo(kfb_str.clone(), 0).unwrap();
            assert_eq!(session.translation(), "RVR1960");
            assert_eq!(session.verse_count(), 30);

            // Start Wi-Fi stage server on ephemeral port 0
            let info = session.start_stage_server(0).unwrap();
            assert!(info.url.ends_with("/stage"));
            assert!(info.qr_size >= 21);

            let trace = session
                .ingest_transcript(
                    "Efesios uno del veintidós al veintitrés".to_string(),
                    0.95,
                    1_000,
                )
                .unwrap();
            assert_eq!(trace.reason, FfiDecisionReason::SceneAdvanced);

            let editorial = default_theme_for_template(FfiTemplateId::ExpositoryEditorial);
            session.update_theme(editorial, 1_200).unwrap();
            session
                .save_theme_preset("Culto Dominical".to_string(), editorial)
                .unwrap();

            session.stop_stage_server().unwrap();
        }

        // Reopen session and verify redb restored active theme + preset
        let reopened = KerygmaSession::new_demo(kfb_str, 0).unwrap();
        assert_eq!(
            reopened.get_current_theme().unwrap().template_id,
            FfiTemplateId::ExpositoryEditorial
        );
        let presets = reopened.list_theme_presets().unwrap();
        assert_eq!(presets.len(), 1);
        assert_eq!(presets[0].name, "Culto Dominical");
    }

    #[test]
    fn e2e_pptx_import_graph_scope_and_bible_version_switch() {
        let dir = tempdir().unwrap();
        let rvr1960_path = dir.path().join("RVR1960.kfb");
        let rv1909_path = dir.path().join("RV1909.kfb");
        build_sample_rvr1960_kfb(&rvr1960_path).unwrap();
        // Build a second selectable version ("RV1909.kfb") in the same folder
        std::fs::copy(&rvr1960_path, &rv1909_path).unwrap();

        let session =
            KerygmaSession::new_demo(rvr1960_path.to_string_lossy().to_string(), 0).unwrap();

        // 1. Default Bible version is RVR1960 and both versions are listed
        assert_eq!(session.translation(), "RVR1960");
        let versions = session.list_bible_versions();
        assert_eq!(versions[0], "RVR1960");
        assert!(versions.contains(&"RV1909".to_string()));

        // 2. Import a Markdown/document sermon with Efesios 1:22-23 + Salmos 23:1-4
        let md_path = dir.path().join("sermon_e2e.md");
        std::fs::write(
            &md_path,
            "# Portada: El Señor es nuestra cabeza\nIntroducción\n\n## Autoridad de Cristo\nEfesios 1:22-23\n\n## El Buen Pastor\nSalmos 23:1-4\n",
        )
        .unwrap();
        session
            .import_sermon_document(md_path.to_string_lossy().to_string(), 100)
            .unwrap();
        assert_eq!(session.get_scenes().unwrap().len(), 3);
        assert!(session.sermon_scope_size() >= 6);

        // 3. Spoken idea from the sermon's CSR subgraph (WITHOUT explicit citation or intent trigger!)
        // matches Efesios 1:22 inside the sermon's subgraph and advances scene 0 -> 1.
        let idea_trace = session
            .ingest_transcript(
                "sometió todas las cosas bajo sus pies cabeza iglesia".to_string(),
                0.93,
                500,
            )
            .unwrap();
        assert_eq!(idea_trace.reason, FfiDecisionReason::SceneAdvanced);
        assert_eq!(idea_trace.scene_after, 1);

        // 4. Spontaneous quote outside sermon subgraph WITH intent trigger -> infers Juan 3:16
        let jn_trace = session
            .ingest_transcript(
                "en la escritura dice que tanto amó Dios al mundo".to_string(),
                0.94,
                1_500,
            )
            .unwrap();
        assert_eq!(jn_trace.reason, FfiDecisionReason::PassageProjected);

        // 5. Switch Bible version live to RV1909 and verify switch succeeds
        let switched = session.switch_bible_version("RV1909".to_string()).unwrap();
        assert!(!switched.is_empty());
    }

    #[test]
    fn e2e_real_notebooklm_pptx_spirit_soul_body_and_voice_navigation() {
        let pptx = PathBuf::from(
            "/Users/didierrestrepo/dev/fluidtalks/kerygma-flow/docs/En_el_Poder_de_Su_Fuerza_(5).pptx",
        );
        let home = std::env::var("HOME").unwrap_or_default();
        let rvr1960 = PathBuf::from(&home).join(".kerygmaflow/bibles/RVR1960.kfb");
        if !pptx.exists() || !rvr1960.exists() {
            return;
        }

        let session =
            KerygmaSession::new_demo(rvr1960.to_string_lossy().to_string(), 0).unwrap();
        session
            .import_sermon_document(pptx.to_string_lossy().to_string(), 100)
            .unwrap();

        let scenes = session.get_scenes().unwrap();
        assert!(scenes.len() >= 2, "Expected multiple slides from NotebookLM PPTX");
        println!("Imported {} NotebookLM slides; first='{}'", scenes.len(), scenes[0].title);

        // 0. Vague phrase ("la escritura dice que somos...") must NOT project a random wrong verse!
        let vague = session
            .ingest_transcript(
                "la escritura dice que somos hijos y estamos aquí".to_string(),
                0.94,
                500,
            )
            .unwrap();
        assert_eq!(vague.reason, FfiDecisionReason::NoMatch);

        // 1. Spontaneous quote: "La biblia dice que somos espíritu, alma y cuerpo" -> 1 Tesalonicenses 5:23
        let tr = session
            .ingest_transcript(
                "La biblia dice que somos espíritu, alma y cuerpo".to_string(),
                0.94,
                1_000,
            )
            .unwrap();
        assert_eq!(tr.reason, FfiDecisionReason::PassageProjected);
        let Some(FfiStageDelta::ShowPassage { start_id, end_id }) = tr.deltas.first() else {
            panic!("Expected ShowPassage delta, got {:?}", tr.deltas);
        };
        let verses = session.get_passage_verses(*start_id, *end_id).unwrap();
        println!(
            "Projected: {} {}:{} | {}",
            verses[0].book_name, verses[0].chapter, verses[0].verse, verses[0].text
        );
        assert_eq!(verses[0].book_name, "1 Tesalonicenses");
        assert_eq!(verses[0].chapter, 5);
        assert_eq!(verses[0].verse, 23);

        // 1b. Explicit citation correction ("primera de Tesalonicenses 5:23" -> "Efesios 6:10") ALWAYS switches immediately!
        let corr = session
            .ingest_transcript("Efesios seis diez".to_string(), 0.95, 1_500)
            .unwrap();
        assert_eq!(corr.reason, FfiDecisionReason::PassageProjected);
        let Some(FfiStageDelta::ShowPassage { start_id: cs, end_id: ce }) = corr.deltas.first() else {
            panic!("Expected ShowPassage on explicit correction");
        };
        let corr_verses = session.get_passage_verses(*cs, *ce).unwrap();
        assert_eq!(corr_verses[0].book_name, "Efesios");
        assert_eq!(corr_verses[0].chapter, 6);
        assert_eq!(corr_verses[0].verse, 10);

        // 2. Voice commands "siguiente" & "a continuación" -> clear verse overlay and advance slides (< 1ms)
        let next_tr = session
            .ingest_transcript("siguiente".to_string(), 0.95, 2_000)
            .unwrap();
        assert_eq!(next_tr.reason, FfiDecisionReason::SceneAdvanced);
        assert_eq!(next_tr.scene_after, 1);

        let next2_tr = session
            .ingest_transcript("a continuación".to_string(), 0.95, 3_000)
            .unwrap();
        assert_eq!(next2_tr.reason, FfiDecisionReason::SceneAdvanced);
        assert_eq!(next2_tr.scene_after, 2);

        // 3. Live Gemma 3 1B Metal Graph-RAG test (when gemma-3-1b-it-Q4_K_M.gguf is installed)
        let gemma_model = PathBuf::from(&home).join(".kerygmaflow/models/gemma-3-1b-it-Q4_K_M.gguf");
        if gemma_model.exists() {
            if let Ok(name) =
                session.start_llm_router(gemma_model.to_string_lossy().to_string(), 8789)
            {
                println!("Gemma Graph-RAG router online: {name}");
                let t0 = Instant::now();
                let rag_tr = session
                    .ingest_transcript("porque tanto amó Dios".to_string(), 0.94, 5_000)
                    .unwrap();
                let ms = t0.elapsed().as_millis();
                println!("Gemma Graph-RAG [{ms} ms] -> {:?} {:?}", rag_tr.reason, rag_tr.deltas);
                let Some(FfiStageDelta::ShowPassage { start_id, end_id }) = rag_tr.deltas.first()
                else {
                    let _ = session.stop_llm_router();
                    panic!("Expected Gemma 3 1B to infer Juan 3:16, got {:?}", rag_tr);
                };
                let vs = session.get_passage_verses(*start_id, *end_id).unwrap();
                println!(
                    "Gemma projected: {} {}:{} | {}",
                    vs[0].book_name, vs[0].chapter, vs[0].verse, vs[0].text
                );
                assert_eq!(vs[0].book_name, "Juan");
                assert_eq!(vs[0].chapter, 3);
                assert_eq!(vs[0].verse, 16);
                let _ = session.stop_llm_router();
            }
        }
    }

    #[test]
    #[ignore]
    fn e2e_real_sermon_keynote_docx_and_gemma_copilot() {
        let home = std::env::var("HOME").unwrap_or_default();
        let kfb = PathBuf::from(&home).join(".kerygmaflow/bibles/RVR1960.kfb");
        let gemma = PathBuf::from(&home).join(".kerygmaflow/models/gemma-3-1b-it-Q4_K_M.gguf");
        let key_path = PathBuf::from("/Users/didierrestrepo/dev/fluidtalks/kerygma-flow/docs/Bajo_Su_Abrazo_Protector.key");
        let docx_path = PathBuf::from("/Users/didierrestrepo/dev/fluidtalks/kerygma-flow/docs/En el poder de Su fuerza.docx");
        assert!(kfb.exists() && gemma.exists() && key_path.exists() && docx_path.exists());

        let session = KerygmaSession::new_demo(kfb.to_string_lossy().to_string(), 0).unwrap();

        // 0. Verify both real PPTX decks import cleanly with 0 ghost slides
        for pptx_path in [
            "/Users/didierrestrepo/dev/fluidtalks/kerygma-flow/docs/En_el_Poder_de_Su_Fuerza_(5).pptx",
            "/Users/didierrestrepo/dev/fluidtalks/kerygma-flow/docs/Fe dimensiones.pptx",
        ] {
            session.import_sermon_document(pptx_path.to_string(), 50).unwrap();
            let p_scenes = session.get_scenes().unwrap();
            println!("PPTX {} -> {} slides", pptx_path, p_scenes.len());
            assert!(p_scenes.len() >= 10 && p_scenes.len() <= 35, "Unexpected PPTX slide count: {}", p_scenes.len());
        }

        // 1. Load Apple Keynote presentation (.key) — MUST have exact 15 real slides (0 shadow/preset/thumbnail ghosts!)
        session
            .import_sermon_document(key_path.to_string_lossy().to_string(), 100)
            .unwrap();
        let scenes = session.get_scenes().unwrap();
        println!("Keynote slides imported: {}", scenes.len());
        for s in &scenes {
            println!("  KEY [{}] {} ({})", s.index + 1, s.title, s.media_kind);
        }
        assert_eq!(scenes.len(), 15, "Expected exact 15 Keynote slides (0 shadow/template ghosts), got {}", scenes.len());

        // 2. Load spoken sermon manuscript (.docx) WITHOUT replacing Keynote slides
        let notes_count = session
            .load_sermon_notes(docx_path.to_string_lossy().to_string())
            .unwrap();
        println!(
            "Manuscript loaded: {} paragraphs, CSR sermon_scope = {} verses",
            notes_count,
            session.sermon_scope_size()
        );
        assert!(notes_count >= 30);
        assert_eq!(session.get_scenes().unwrap().len(), scenes.len());

        // 3. Start local Gemma 3 1B Metal Copilot
        let model_name = session
            .start_llm_router(gemma.to_string_lossy().to_string(), 18089)
            .unwrap();
        println!("Gemma 3 1B Copilot online: {model_name}");

        // A. Conversational filler -> MUST stay calm (NoMatch, 0 distractions!)
        let t0 = Instant::now();
        let calm = session
            .ingest_transcript(
                "hermanos, hay una gran verdad, el ámbito espiritual es muy importante para nuestra vida"
                    .to_string(),
                0.93,
                5_000,
            )
            .unwrap();
        println!("A) Conversational [{} ms] -> {:?} {:?}", t0.elapsed().as_millis(), calm.reason, calm.deltas);
        assert!(calm.deltas.is_empty(), "Should NOT flicker on conversational speech");

        // B. Quoted verse from manuscript WITHOUT explicit citation -> projects 2 Corintios 10:4
        let t1 = Instant::now();
        let qv = session
            .ingest_transcript(
                "porque las armas de nuestra milicia no son carnales sino poderosas en Dios".to_string(),
                0.94,
                10_000,
            )
            .unwrap();
        println!("B) Quoted verse [{} ms] -> {:?} {:?}", t1.elapsed().as_millis(), qv.reason, qv.deltas);
        assert!(
            matches!(qv.deltas.first(), Some(FfiStageDelta::ShowPassage { .. })),
            "Expected verse projection for 2 Corintios 10:4, got {:?}",
            qv
        );

        // C. Explicit citation from manuscript -> projects 2 Reyes 6:15
        let t2 = Instant::now();
        let cit = session
            .ingest_transcript(
                "recordemos el siervo de Eliseo en 2 Reyes 6:15".to_string(),
                0.95,
                15_000,
            )
            .unwrap();
        println!("C) Explicit citation [{} ms] -> {:?} {:?}", t2.elapsed().as_millis(), cit.reason, cit.deltas);
        assert!(matches!(cit.deltas.first(), Some(FfiStageDelta::ShowPassage { .. })));

        // D. Split biblical intent across two VAD chunks:
        //    Chunk 1: "la Escritura dice" (bare connector held in 8s rolling buffer)
        //    Chunk 2 (1s later): paraphrased idea -> projects Efesios 6:12!
        let c1 = session
            .ingest_transcript("la Escritura dice".to_string(), 0.94, 21_000)
            .unwrap();
        assert!(c1.deltas.is_empty(), "Bare connector alone should wait for next clause");
        let t3 = Instant::now();
        let c2 = session
            .ingest_transcript(
                "que nuestra lucha no es contra sangre ni carne sino contra principados y huestes espirituales"
                    .to_string(),
                0.94,
                22_000,
            )
            .unwrap();
        println!(
            "D) Split intent 'la Escritura dice' + paraphrase [{} ms] -> {:?} {:?}",
            t3.elapsed().as_millis(),
            c2.reason,
            c2.deltas
        );
        assert!(
            matches!(c2.deltas.first(), Some(FfiStageDelta::ShowPassage { .. })),
            "Expected verse projection for split intent paraphrase, got {:?}",
            c2
        );

        // E. Return to slide cleanly after finishing the verse
        let ret = session
            .ingest_transcript("volvamos a la diapositiva".to_string(), 0.96, 27_000)
            .unwrap();
        println!("E) Return to slide -> {:?} {:?}", ret.reason, ret.deltas);
        assert!(ret.deltas.iter().any(|d| matches!(d, FfiStageDelta::ClearOverlay)));

        // F. Calm voice command "adelante" -> advances slide smoothly
        let adv = session
            .ingest_transcript("adelante".to_string(), 0.96, 30_000)
            .unwrap();
        println!("F) Voice 'adelante' -> scene {} -> {}", adv.scene_before, adv.scene_after);
        assert_eq!(adv.scene_after, adv.scene_before + 1);

        // G. Strict 2-Tier Scope Lock: unindexed verse (Santiago 3:2) WITHOUT biblical intent cue
        //    MUST be blocked (deltas empty) because it is neither in Keynote nor in Notes!
        let blocked = session
            .ingest_transcript(
                "todos ofendemos muchas veces si alguno no ofende en palabra este es varon perfecto"
                    .to_string(),
                0.95,
                40_000,
            )
            .unwrap();
        println!("G) Out-of-scope WITHOUT intent cue -> {:?} {:?}", blocked.reason, blocked.deltas);
        assert!(
            blocked.deltas.is_empty(),
            "Out-of-scope verse MUST be blocked without explicit biblical intent cue, got {:?}",
            blocked
        );

        // H. Explicit biblical intent cue ("la escritura nos habla...") UNLOCKS full 31k Bible!
        let unlocked = session
            .ingest_transcript(
                "la escritura nos habla que todos ofendemos muchas veces si alguno no ofende en palabra este es varon perfecto"
                    .to_string(),
                0.95,
                50_000,
            )
            .unwrap();
        println!("H) Out-of-scope WITH 'la escritura nos habla' -> {:?} {:?}", unlocked.reason, unlocked.deltas);
        assert!(
            matches!(unlocked.deltas.first(), Some(FfiStageDelta::ShowPassage { .. })),
            "Expected full-Bible unlock with 'la escritura nos habla', got {:?}",
            unlocked
        );

        // I. Manual search projection (Romanos 7:18-20) MUST NOT be dismissed by Gemma while preaching,
        //    and MUST dismiss immediately when preacher says "volviendo a la diapositiva".
        let man = session
            .manual_project_query("Romanos 7:18-20".to_string(), 60_000)
            .unwrap()
            .unwrap();
        assert!(matches!(man.deltas.first(), Some(FfiStageDelta::ShowPassage { .. })));
        let stay = session
            .ingest_transcript(
                "esto nos muestra cómo luchamos cada día en nuestra mente y corazón".to_string(),
                0.95,
                65_000,
            )
            .unwrap();
        println!("I) Speech while manual verse is live -> {:?} {:?}", stay.reason, stay.deltas);
        assert!(
            !stay.deltas.iter().any(|d| matches!(d, FfiStageDelta::ClearOverlay)),
            "Manual verse MUST NOT be auto-dismissed by Gemma!"
        );
        let dismiss = session
            .ingest_transcript("volviendo a la diapositiva".to_string(), 0.96, 70_000)
            .unwrap();
        assert!(dismiss.deltas.iter().any(|d| matches!(d, FfiStageDelta::ClearOverlay)));

        let _ = session.stop_llm_router();
    }
}
