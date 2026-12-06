use std::borrow::Borrow;
use std::collections::BTreeSet;

use kf_bible::normalize::{normalize_spanish, tokenize_spanish};
use kf_bible::{parse_spanish_reference, BibleStore};
use kf_domain::{
    Cue, CueKind, DecisionReason, DecisionTrace, SceneId, SceneMedia, Sermon, StageDelta,
    ThemeConfig, VerseId,
};

use crate::align::PassageAligner;

#[derive(Debug, Clone, Copy)]
pub struct EngineConfig {
    /// Minimum confirmation window (ms) before committing `N -> N + 1`. Default: 300ms.
    pub hysteresis_ms: u64,
    /// Maximum age (ms) for an armed pending transition before expiring. Default: 5000ms.
    pub pending_timeout_ms: u64,
    /// When true (default), spontaneous FST idea-matching only fires when the preacher says
    /// an intent trigger phrase ("vamos a ver", "en la escritura", "la biblia dice", etc.)
    /// or quotes >= 4 matching keywords, preventing accidental slide changes during free speech.
    pub require_intent_for_idea_match: bool,
    /// When true (default), word highlighting only triggers when the preacher explicitly
    /// emphasizes a word ("observemos", "miremos esa palabra", "importante", "subrayemos", etc.),
    /// keeping the projected verse calm and stable while reading normally.
    pub require_emphasis_for_highlight: bool,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            hysteresis_ms: 300,
            pending_timeout_ms: 5_000,
            require_intent_for_idea_match: true,
            require_emphasis_for_highlight: true,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct PendingTransition {
    target_scene: SceneId,
    armed_at_ms: u64,
}

/// Core preaching state machine.
pub struct KerygmaEngine<B: Borrow<BibleStore>> {
    bible: B,
    sermon: Sermon,
    config: EngineConfig,
    current_scene: SceneId,
    theme: ThemeConfig,
    frozen: bool,
    history: Vec<SceneId>,
    pending: Option<PendingTransition>,
    aligner: Option<PassageAligner>,
    /// Sermon's CSR subgraph of verse IDs (script passages + pericopes + CSR cross-refs + ±2 context).
    sermon_scope: BTreeSet<u32>,
    /// Rolling 4-second window of recent transcript chunks so brief pauses don't split references.
    recent_chunks: Vec<(u64, String)>,
    /// Cooldown timestamp preventing partial+final VAD chunks from firing a voice command twice.
    last_nav_cmd_ms: Option<u64>,
    /// True when the active scripture overlay was projected manually (search bar / UI click).
    /// Prevents autonomous LLM `ReturnToSlide` from dismissing a manually chosen verse.
    passage_is_manual: bool,
    /// Timestamp (ms) when the current scripture overlay was projected (for calm reading dwell).
    passage_shown_ms: u64,
    traces: Vec<DecisionTrace>,
}

impl<B: Borrow<BibleStore>> KerygmaEngine<B> {
    pub fn new(bible: B, sermon: Sermon, config: EngineConfig) -> Self {
        let theme = sermon.default_theme.sanitized();
        let sermon_scope = compute_sermon_scope(bible.borrow(), &sermon);
        let aligner = sermon.scenes.first().and_then(|s| match &s.media {
            SceneMedia::Passage {
                start_id,
                end_id,
                keywords,
            } => PassageAligner::from_store(bible.borrow(), *start_id, *end_id, keywords),
            _ => None,
        });
        Self {
            bible,
            sermon,
            config,
            current_scene: 0,
            theme,
            frozen: false,
            history: Vec::new(),
            pending: None,
            aligner,
            sermon_scope,
            recent_chunks: Vec::new(),
            last_nav_cmd_ms: None,
            passage_is_manual: false,
            passage_shown_ms: 0,
            traces: Vec::new(),
        }
    }

    pub fn sermon_scope_size(&self) -> usize {
        self.sermon_scope.len()
    }

    /// Expands the sermon's CSR verse subgraph with verses discovered in spoken manuscript notes.
    pub fn add_to_sermon_scope(&mut self, verse_ids: impl IntoIterator<Item = u32>) {
        self.sermon_scope.extend(verse_ids);
    }

    pub fn sermon_scope(&self) -> &BTreeSet<u32> {
        &self.sermon_scope
    }

    /// Directly projects an explicit `[start_id..=end_id]` passage from manual user action
    /// (search bar, autocomplete click, `/control` remote). Locks against autonomous LLM dismissal.
    pub fn project_passage_ids(
        &mut self,
        start_id: VerseId,
        end_id: VerseId,
        timestamp_ms: u64,
    ) -> DecisionTrace {
        let before = self.current_scene;
        self.recent_chunks.clear();
        self.aligner = PassageAligner::from_store(self.bible.borrow(), start_id, end_id, &[]);
        self.passage_is_manual = true;
        self.passage_shown_ms = timestamp_ms;
        self.record(
            timestamp_ms,
            before,
            DecisionReason::ManualOverride,
            vec![StageDelta::ShowPassage { start_id, end_id }],
        )
    }

    /// Projects a `[start_id..=end_id]` passage autonomously (e.g. from grounded Gemma copilot).
    pub fn auto_project_passage_ids(
        &mut self,
        start_id: VerseId,
        end_id: VerseId,
        timestamp_ms: u64,
    ) -> DecisionTrace {
        let before = self.current_scene;
        self.recent_chunks.clear();
        self.aligner = PassageAligner::from_store(self.bible.borrow(), start_id, end_id, &[]);
        self.passage_is_manual = false;
        self.passage_shown_ms = timestamp_ms;
        self.record(
            timestamp_ms,
            before,
            DecisionReason::PassageProjected,
            vec![StageDelta::ShowPassage { start_id, end_id }],
        )
    }

    pub fn is_manual_passage(&self) -> bool {
        self.passage_is_manual && self.aligner.is_some()
    }

    pub fn passage_shown_ms(&self) -> u64 {
        self.passage_shown_ms
    }

    /// Hot-swaps the active BibleStore (e.g. switching RVR1960 <-> RV1909) while keeping scene/passage state.
    pub fn replace_bible(&mut self, new_bible: B) {
        self.bible = new_bible;
        self.sermon_scope = compute_sermon_scope(self.bible.borrow(), &self.sermon);
        if let Some(a) = &self.aligner {
            self.aligner = PassageAligner::from_store(self.bible.borrow(), a.start_id, a.end_id, &[]);
        }
    }

    pub fn sermon(&self) -> &Sermon {
        &self.sermon
    }

    pub fn require_intent_for_idea_match(&self) -> bool {
        self.config.require_intent_for_idea_match
    }

    pub fn set_require_intent_for_idea_match(&mut self, required: bool) {
        self.config.require_intent_for_idea_match = required;
    }

    /// Replaces the active sermon script (e.g. imported from `.pptx` / `.docx` / `.md`)
    /// and resets cleanly to scene 0 while preserving the current theme.
    pub fn load_sermon(&mut self, sermon: Sermon, timestamp_ms: u64) -> DecisionTrace {
        let before = self.current_scene;
        self.sermon_scope = compute_sermon_scope(self.bible.borrow(), &sermon);
        self.sermon = sermon;
        self.current_scene = 0;
        self.history.clear();
        self.pending = None;
        self.recent_chunks.clear();
        let deltas = self.sync_scene_media(0);
        self.record(timestamp_ms, before, DecisionReason::ManualOverride, deltas)
    }

    /// Directly projects a passage from manual console search (citation or lexical query).
    pub fn manual_project_query(&mut self, query: &str, timestamp_ms: u64) -> Option<DecisionTrace> {
        let before = self.current_scene;
        let resolved = parse_spanish_reference(query)
            .and_then(|pr| self.bible.borrow().resolve_reference(&pr).ok())
            .or_else(|| {
                let toks = tokenize_spanish(query);
                self.bible
                    .borrow()
                    .find_best_lexical_match(&toks)
                    .map(|(vid, _)| (vid, vid))
            })?;

        let (start_id, end_id) = resolved;
        self.recent_chunks.clear();
        self.aligner = PassageAligner::from_store(self.bible.borrow(), start_id, end_id, &[]);
        self.passage_is_manual = true;
        self.passage_shown_ms = timestamp_ms;
        Some(self.record(
            timestamp_ms,
            before,
            DecisionReason::ManualOverride,
            vec![StageDelta::ShowPassage { start_id, end_id }],
        ))
    }

    pub fn current_scene(&self) -> SceneId {
        self.current_scene
    }

    pub fn theme(&self) -> ThemeConfig {
        self.theme
    }

    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    pub fn active_passage(&self) -> Option<(VerseId, VerseId)> {
        self.aligner.as_ref().map(|a| (a.start_id, a.end_id))
    }

    pub fn traces(&self) -> &[DecisionTrace] {
        &self.traces
    }

    /// Processes a streaming transcript chunk from local STT (or desktop simulator).
    pub fn ingest_transcript(
        &mut self,
        transcript: &str,
        confidence: f32,
        timestamp_ms: u64,
    ) -> DecisionTrace {
        let scene_before = self.current_scene;

        if self.frozen {
            return self.record(
                timestamp_ms,
                scene_before,
                DecisionReason::FrozenSuppressed,
                Vec::new(),
            );
        }

        // Expire stale pending transitions.
        if let Some(p) = self.pending {
            if timestamp_ms.saturating_sub(p.armed_at_ms) > self.config.pending_timeout_ms {
                self.pending = None;
            }
        }

        let norm = normalize_spanish(transcript);
        let tokens = tokenize_spanish(transcript);

        // Maintain a 7-second rolling window so natural pauses don't break scripture references
        // (e.g. "Segunda de Corintios 10" ... pause ... "4 y 5").
        self.recent_chunks
            .retain(|(ts, _)| timestamp_ms.saturating_sub(*ts) <= 7_000);
        if !norm.is_empty() {
            if self.recent_chunks.last().map(|(_, s)| s.as_str()) != Some(norm.as_str()) {
                self.recent_chunks.push((timestamp_ms, norm.clone()));
            }
        }
        let rolling_text: String = self
            .recent_chunks
            .iter()
            .map(|(_, s)| s.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let rolling_tokens = tokenize_spanish(&rolling_text);

        let parsed_ref = parse_spanish_reference(transcript)
            .or_else(|| parse_spanish_reference(&rolling_text))
            .and_then(|pr| self.bible.borrow().resolve_reference(&pr).ok());

        // 0. Explicit preacher voice navigation commands ("adelante", "siguiente", "atrás",
        //    "diapositiva anterior", "diapositiva siguiente", "volvamos a la diapositiva").
        //    Uses a 1,400 ms cooldown so streaming partial + final VAD chunks never double-jump.
        if let Some(nav_cmd) = detect_voice_nav_command(&norm) {
            const NAV_COOLDOWN_MS: u64 = 1_400;
            if let Some(last) = self.last_nav_cmd_ms {
                if timestamp_ms.saturating_sub(last) < NAV_COOLDOWN_MS {
                    return self.record(
                        timestamp_ms,
                        scene_before,
                        DecisionReason::NoMatch,
                        Vec::new(),
                    );
                }
            }
            self.last_nav_cmd_ms = Some(timestamp_ms);
            self.recent_chunks.clear();
            self.pending = None;
            match nav_cmd {
                VoiceNavCommand::NextSlide => {
                    let target = self.current_scene + 1;
                    if (target as usize) < self.sermon.scenes.len() {
                        let deltas = self.commit_scene(target);
                        return self.record(
                            timestamp_ms,
                            scene_before,
                            DecisionReason::SceneAdvanced,
                            deltas,
                        );
                    }
                }
                VoiceNavCommand::PrevSlide => {
                    if self.current_scene > 0 {
                        let target = self.current_scene - 1;
                        let deltas = self.commit_scene(target);
                        return self.record(
                            timestamp_ms,
                            scene_before,
                            DecisionReason::ManualOverride,
                            deltas,
                        );
                    }
                }
                VoiceNavCommand::ReturnToSlide => {
                    self.aligner = None;
                    self.passage_is_manual = false;
                    return self.record(
                        timestamp_ms,
                        scene_before,
                        DecisionReason::ManualOverride,
                        vec![StageDelta::ClearOverlay],
                    );
                }
            }
        }

        // 1. Check strict N -> N + 1 transition first.
        let next_idx = (self.current_scene + 1) as usize;
        if let Some(next_scene) = self.sermon.scenes.get(next_idx) {
            if cues_match(
                &next_scene.cues,
                &rolling_text,
                &rolling_tokens,
                parsed_ref,
                confidence,
            ) {
                let target = next_scene.index;
                match self.pending {
                    Some(p) if p.target_scene == target => {
                        if timestamp_ms.saturating_sub(p.armed_at_ms) >= self.config.hysteresis_ms {
                            self.pending = None;
                            self.recent_chunks.clear();
                            let deltas = self.commit_scene(target);
                            return self.record(
                                timestamp_ms,
                                scene_before,
                                DecisionReason::SceneAdvanced,
                                deltas,
                            );
                        } else {
                            return self.record(
                                timestamp_ms,
                                scene_before,
                                DecisionReason::HysteresisPending,
                                Vec::new(),
                            );
                        }
                    }
                    _ => {
                        if self.config.hysteresis_ms == 0 {
                            self.recent_chunks.clear();
                            let deltas = self.commit_scene(target);
                            return self.record(
                                timestamp_ms,
                                scene_before,
                                DecisionReason::SceneAdvanced,
                                deltas,
                            );
                        }
                        self.pending = Some(PendingTransition {
                            target_scene: target,
                            armed_at_ms: timestamp_ms,
                        });
                        return self.record(
                            timestamp_ms,
                            scene_before,
                            DecisionReason::HysteresisPending,
                            Vec::new(),
                        );
                    }
                }
            }
        }

        // 2. Strict No-spoiler guard: block implicit phrases belonging to future scenes (> N + 1),
        //    NEVER block an explicit spoken Bible citation!
        //    (To jump to another slide, the preacher uses explicit commands like "siguiente",
        //    "a continuación", "miremos la siguiente imagen", or manual click — zero unexpected jumps.)
        if parsed_ref.is_none() {
            for future_scene in self.sermon.scenes.iter().skip(next_idx + 1) {
                if cues_match(&future_scene.cues, &norm, &tokens, None, confidence) {
                    self.recent_chunks.clear();
                    return self.record(
                        timestamp_ms,
                        scene_before,
                        DecisionReason::SpoilerBlocked,
                        Vec::new(),
                    );
                }
            }
        }

        // 3. Spontaneous scripture reference (not reserved as a future scene spoiler).
        // Avoid re-projecting if this exact passage is already active (preserves word highlights).
        if let Some((start_id, end_id)) = parsed_ref {
            let already_active = self
                .aligner
                .as_ref()
                .is_some_and(|a| a.start_id == start_id && a.end_id == end_id);
            if !already_active {
                self.recent_chunks.clear();
                self.aligner =
                    PassageAligner::from_store(self.bible.borrow(), start_id, end_id, &[]);
                self.passage_is_manual = false;
                self.passage_shown_ms = timestamp_ms;
                return self.record(
                    timestamp_ms,
                    scene_before,
                    DecisionReason::PassageProjected,
                    vec![StageDelta::ShowPassage { start_id, end_id }],
                );
            }
        }

        // 4. Active passage alignment (HighlightWord) and continuous reading (idx + 1).
        //    - When `require_emphasis_for_highlight` is true (default), words are only highlighted
        //      when the preacher uses an explicit emphasis phrase ("observemos", "miremos esa palabra",
        //      "importante", "subrayemos", etc.), keeping the stage calm and distraction-free.
        //    - Continuous verse advance (`idx + 1`) still works seamlessly when reading into the next verse.
        let has_intent = has_intent_trigger(&rolling_text);
        let has_emphasis = has_emphasis_trigger(&rolling_text);
        if !has_intent {
            if let Some(aligner) = self.aligner.as_mut() {
                if !self.config.require_emphasis_for_highlight || has_emphasis {
                    let highlights = aligner.align_chunk(&tokens);
                    if !highlights.is_empty() {
                        let deltas = highlights
                            .into_iter()
                            .map(StageDelta::HighlightWord)
                            .collect();
                        return self.record(
                            timestamp_ms,
                            scene_before,
                            DecisionReason::KeywordHighlighted,
                            deltas,
                        );
                    }
                }

                if let Some(next_verse_id) = aligner.matches_next_verse(self.bible.borrow(), &tokens)
                {
                    self.aligner = PassageAligner::from_store(
                        self.bible.borrow(),
                        next_verse_id,
                        next_verse_id,
                        &[],
                    );
                    let deltas = vec![StageDelta::ShowPassage {
                        start_id: next_verse_id,
                        end_id: next_verse_id,
                    }];
                    return self.record(
                        timestamp_ms,
                        scene_before,
                        DecisionReason::ContinuousVerseAdvanced,
                        deltas,
                    );
                }

                // Passage-lock stability: while a verse is already projected and the preacher
                // is reading/explaining it without an explicit new intent trigger, do NOT jump
                // to a different verse by accident!
                return self.record(timestamp_ms, scene_before, DecisionReason::NoMatch, Vec::new());
            }
        }

        // 5. Lexical idea/content match via zero-copy FST index:
        //    - When `has_intent` is true ("en la escritura dice...", "la palabra de Dios nos dice...",
        //      "escrito está..."), strip the intro connector so words like "palabra"/"dios" NEVER
        //      trigger a random Old Testament verse while the preacher is still mid-sentence!
        //    - If the chunk is ONLY the connector (nothing spoken after it yet), wait for the next
        //      chunk in the 4-second rolling window (`NoMatch`).
        //    - PPTX FIRST: always check the loaded presentation's CSR subgraph (`sermon_scope`) first.
        //      Only fall back to the full 31k-verse RVR1960 if the presentation has NO match.
        let allow_global_search = !self.config.require_intent_for_idea_match || has_intent;
        let query_tokens_for_idea: Vec<String> = if has_intent {
            if let Some(clause) = extract_intent_clause(&rolling_text) {
                let clause_toks = tokenize_spanish(clause);
                if clause_toks.len() < 2 {
                    // Preacher only said the connector + 1 word so far; wait for the next chunk!
                    return self.record(timestamp_ms, scene_before, DecisionReason::NoMatch, Vec::new());
                }
                clause_toks
            } else if rolling_text.contains("la palabra de dios es ") {
                // Subject-of-verse exception: "la palabra de Dios es viva y eficaz" (Hebreos 4:12)
                rolling_tokens.clone()
            } else {
                // Chunk is ONLY a bare connector ("la palabra de Dios nos dice", "la Escritura dice")
                // — do NOT search "palabra" + "dios" in the Old Testament; wait for the next chunk!
                return self.record(timestamp_ms, scene_before, DecisionReason::NoMatch, Vec::new());
            }
        } else {
            rolling_tokens.clone()
        };

        let scoped_match = if !self.sermon_scope.is_empty() {
            self.bible
                .borrow()
                .find_best_lexical_match_in_scope(&query_tokens_for_idea, Some(&self.sermon_scope))
                .map(|(vid, hits)| (vid, hits, true))
        } else {
            None
        };

        // PPTX is the primary filter: sermon_scope wins on ties and +1; global RVR1960 only
        // overrides if it has a decisively stronger exact quote (`g_hits >= s_hits + 2`, e.g.
        // 4/4 words in Hebreos 4:12 vs only "palabra"+"dios" in a sermon verse).
        let global_match = if allow_global_search {
            self.bible
                .borrow()
                .find_best_lexical_match_in_scope(&query_tokens_for_idea, None)
                .map(|(vid, hits)| (vid, hits, false))
        } else {
            None
        };
        let lexical_match = match (scoped_match, global_match) {
            (Some(s), Some(g)) => {
                if g.1 > s.1 {
                    Some(g)
                } else {
                    Some(s)
                }
            }
            (Some(s), None) => Some(s),
            (None, Some(g)) => Some(g),
            (None, None) => None,
        };

        if let Some((matched_verse_id, hits, from_sermon_scope)) = lexical_match {
            // Anti-jitter guard: when the preacher is just reading the current slide's own title
            // (e.g. "En el Poder de Su Fuerza" on Slide 1) without an explicit intent trigger,
            // do NOT cover the cover slide with a spontaneous verse overlay!
            let is_current_title_echo = !has_intent
                && self
                    .sermon
                    .scenes
                    .get(self.current_scene as usize)
                    .is_some_and(|s| {
                        let t_norm = normalize_spanish(&s.title);
                        !t_norm.is_empty() && (t_norm == norm || t_norm.contains(&norm))
                    });
            // Connector-driven precision:
            // - When `require_intent_for_idea_match` is true (default), spontaneous verse projection
            //   requires an explicit biblical connector ("la Escritura dice", "la palabra de Dios",
            //   "la Biblia nos enseña", "escrito está") so free-form talk NEVER triggers accidental verses.
            // - With a connector: >= 2 hits inside the PPTX CSR subgraph, or >= 2 strong hits globally.
            let enough_evidence = if has_intent {
                hits >= 2
            } else if !self.config.require_intent_for_idea_match {
                hits >= 2
            } else {
                false
            };
            if !is_current_title_echo && enough_evidence && (from_sermon_scope || allow_global_search) {
                // Only block as spoiler when NOT explicitly requested via intent trigger.
                let is_future_spoiler = !has_intent
                    && self
                        .sermon
                        .scenes
                        .iter()
                        .skip(next_idx + 1)
                        .any(|s| match s.media {
                            SceneMedia::Passage {
                                start_id, end_id, ..
                            } => matched_verse_id >= start_id && matched_verse_id <= end_id,
                            _ => false,
                        });

                if is_future_spoiler {
                    return self.record(
                        timestamp_ms,
                        scene_before,
                        DecisionReason::SpoilerBlocked,
                        Vec::new(),
                    );
                }

                // If matched verse belongs to N + 1, advance cleanly N -> N + 1!
                if let Some(next_scene) = self.sermon.scenes.get(next_idx) {
                    if let SceneMedia::Passage {
                        start_id, end_id, ..
                    } = next_scene.media
                    {
                        if matched_verse_id >= start_id && matched_verse_id <= end_id {
                            self.recent_chunks.clear();
                            let mut deltas = self.commit_scene(next_scene.index);
                            if let Some(aligner) = self.aligner.as_mut() {
                                for w in aligner.align_chunk(&tokens) {
                                    deltas.push(StageDelta::HighlightWord(w));
                                }
                            }
                            return self.record(
                                timestamp_ms,
                                scene_before,
                                DecisionReason::SceneAdvanced,
                                deltas,
                            );
                        }
                    }
                }

                // Otherwise, project the matched verse spontaneously and highlight spoken words!
                let already_active = self.aligner.as_ref().is_some_and(|a| {
                    matched_verse_id >= a.start_id && matched_verse_id <= a.end_id
                });
                if !already_active {
                    self.recent_chunks.clear();
                    self.aligner = PassageAligner::from_store(
                        self.bible.borrow(),
                        matched_verse_id,
                        matched_verse_id,
                        &[],
                    );
                    let mut deltas = vec![StageDelta::ShowPassage {
                        start_id: matched_verse_id,
                        end_id: matched_verse_id,
                    }];
                    if let Some(aligner) = self.aligner.as_mut() {
                        for w in aligner.align_chunk(&tokens) {
                            deltas.push(StageDelta::HighlightWord(w));
                        }
                    }
                    return self.record(
                        timestamp_ms,
                        scene_before,
                        DecisionReason::PassageProjected,
                        deltas,
                    );
                }
            }
        }

        self.record(timestamp_ms, scene_before, DecisionReason::NoMatch, Vec::new())
    }

    /// Manual preacher safety latch: freezes/unfreezes autonomous progression.
    pub fn set_freeze(&mut self, frozen: bool, timestamp_ms: u64) -> DecisionTrace {
        let before = self.current_scene;
        self.frozen = frozen;
        self.pending = None;
        self.record(
            timestamp_ms,
            before,
            DecisionReason::ManualOverride,
            vec![StageDelta::Freeze(frozen)],
        )
    }

    /// Manual undo: restores previous scene from history.
    pub fn undo(&mut self, timestamp_ms: u64) -> Option<DecisionTrace> {
        let prev = self.history.pop()?;
        let before = self.current_scene;
        self.pending = None;
        self.current_scene = prev;
        let deltas = self.sync_scene_media(prev);
        Some(self.record(timestamp_ms, before, DecisionReason::ManualOverride, deltas))
    }

    /// Manual jump to any valid scene index.
    pub fn manual_jump(&mut self, target: SceneId, timestamp_ms: u64) -> Option<DecisionTrace> {
        if (target as usize) >= self.sermon.scenes.len() {
            return None;
        }
        let before = self.current_scene;
        self.pending = None;
        let deltas = self.commit_scene(target);
        Some(self.record(timestamp_ms, before, DecisionReason::ManualOverride, deltas))
    }

    /// Updates the active theme configuration in real time.
    pub fn update_theme(&mut self, theme: ThemeConfig, timestamp_ms: u64) -> DecisionTrace {
        let before = self.current_scene;
        let clean = theme.sanitized();
        self.theme = clean;
        self.record(
            timestamp_ms,
            before,
            DecisionReason::ManualOverride,
            vec![StageDelta::UpdateTheme(clean)],
        )
    }

    /// Clears active scripture overlay.
    pub fn clear_overlay(&mut self, timestamp_ms: u64) -> DecisionTrace {
        let before = self.current_scene;
        self.aligner = None;
        self.passage_is_manual = false;
        self.record(
            timestamp_ms,
            before,
            DecisionReason::ManualOverride,
            vec![StageDelta::ClearOverlay],
        )
    }

    fn commit_scene(&mut self, target: SceneId) -> Vec<StageDelta> {
        self.history.push(self.current_scene);
        self.current_scene = target;
        self.passage_is_manual = false;
        self.sync_scene_media(target)
    }

    fn sync_scene_media(&mut self, scene_id: SceneId) -> Vec<StageDelta> {
        let mut deltas = vec![StageDelta::JumpToScene(scene_id)];
        if let Some(scene) = self.sermon.scenes.get(scene_id as usize) {
            match &scene.media {
                SceneMedia::Passage {
                    start_id,
                    end_id,
                    keywords,
                } => {
                    self.aligner = PassageAligner::from_store(
                        self.bible.borrow(),
                        *start_id,
                        *end_id,
                        keywords,
                    );
                    deltas.push(StageDelta::ShowPassage {
                        start_id: *start_id,
                        end_id: *end_id,
                    });
                }
                _ => {
                    self.aligner = None;
                }
            }
        }
        deltas
    }

    fn record(
        &mut self,
        timestamp_ms: u64,
        scene_before: SceneId,
        reason: DecisionReason,
        deltas: Vec<StageDelta>,
    ) -> DecisionTrace {
        let trace = DecisionTrace {
            timestamp_ms,
            scene_before,
            scene_after: self.current_scene,
            reason,
            deltas,
        };
        self.traces.push(trace.clone());
        trace
    }
}

/// Builds the Sermon's CSR subgraph: all verses referenced in scenes, their pericopes,
/// their CSR cross-references, and ±2 contiguous chapter neighbors.
fn compute_sermon_scope(bible: &BibleStore, sermon: &Sermon) -> BTreeSet<u32> {
    let mut scope = BTreeSet::new();
    let max_id = bible.verse_count().saturating_sub(1) as u32;

    for scene in &sermon.scenes {
        match &scene.media {
            SceneMedia::Passage {
                start_id, end_id, ..
            } => {
                for vid in *start_id..=*end_id {
                    add_verse_and_graph_neighbors(bible, vid, max_id, &mut scope);
                }
            }
            SceneMedia::TitleCard { title, subtitle } => {
                let combined = format!("{} {}", title, subtitle.as_deref().unwrap_or(""));
                if let Some(pr) = parse_spanish_reference(&combined) {
                    if let Ok((s, e)) = bible.resolve_reference(&pr) {
                        for vid in s..=e {
                            add_verse_and_graph_neighbors(bible, vid, max_id, &mut scope);
                        }
                    }
                }
            }
            _ => {}
        }
        for cue in &scene.cues {
            if let CueKind::ScriptureRef { start_id, end_id } = cue.kind {
                for vid in start_id..=end_id {
                    add_verse_and_graph_neighbors(bible, vid, max_id, &mut scope);
                }
            }
        }
    }
    scope
}

fn add_verse_and_graph_neighbors(
    bible: &BibleStore,
    vid: u32,
    max_id: u32,
    scope: &mut BTreeSet<u32>,
) {
    let Some(v) = bible.verse(vid) else {
        return;
    };
    scope.insert(vid);

    // 1. Static CSR cross-references
    for xref_id in bible.cross_references(vid) {
        scope.insert(xref_id);
    }

    // 2. Pericope span (if present)
    let pid = v.pericope_id.to_native();
    if pid > 0 {
        if let Some(p) = bible.pericope(pid) {
            for id in p.start_verse_id.to_native()..=p.end_verse_id.to_native() {
                scope.insert(id);
            }
        }
    }

    // 3. ±2 contiguous verses in the same chapter (columnar O(1) locality)
    let lo = vid.saturating_sub(2);
    let hi = (vid + 2).min(max_id);
    for neighbor in lo..=hi {
        if let Some(nv) = bible.verse(neighbor) {
            if nv.book_id == v.book_id && nv.chapter == v.chapter {
                scope.insert(neighbor);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VoiceNavCommand {
    NextSlide,
    PrevSlide,
    ReturnToSlide,
}

/// Helper checking whole-word presence in a whitespace-separated normalized Spanish string.
fn contains_word(norm_text: &str, word: &str) -> bool {
    norm_text.split_whitespace().any(|w| w == word)
}

/// Detects explicit Spanish voice navigation commands to return to, advance, or rewind the slide deck.
/// Handles common Whisper Spanish transcriptions (including "dispositiva" for "diapositiva").
fn detect_voice_nav_command(norm_text: &str) -> Option<VoiceNavCommand> {
    const RETURN_CMDS: &[&str] = &[
        "volvamos a la diapositiva",
        "volver a la diapositiva",
        "volviendo a la diapositiva",
        "volvamos a la dispositiva",
        "volver a la dispositiva",
        "volviendo a la dispositiva",
        "regresa a la diapositiva",
        "volvamos a la presentacion",
        "volver a la presentacion",
        "volvamos a la imagen",
        "volver a la imagen",
        "miremos la imagen",
        "muestra la imagen",
        "mostrar la imagen",
        "mostrar imagen",
        "volvamos al slide",
        "volver al slide",
        "quita el versiculo",
        "quitar versiculo",
    ];
    const PREV_PHRASES: &[&str] = &[
        "miremos la imagen anterior",
        "diapositiva anterior",
        "dispositiva anterior",
        "anterior diapositiva",
        "anterior dispositiva",
        "imagen anterior",
        "lamina anterior",
        "slide anterior",
        "la anterior",
        "regresemos a la anterior",
        "volver a la anterior",
        "volver atras",
        "regresar atras",
        "hacia atras",
        "para atras",
        "dar atras",
        "ir atras",
    ];
    const PREV_WORDS: &[&str] = &[
        "atras",
        "anterior",
        "retroceder",
        "retrocede",
        "retrocedamos",
        "devolver",
        "devuelvete",
    ];
    const NEXT_PHRASES: &[&str] = &[
        "miremos la siguiente imagen",
        "miremos la siguiente diapositiva",
        "veamos la siguiente imagen",
        "veamos la siguiente diapositiva",
        "pasemos a la siguiente imagen",
        "pasemos a la siguiente diapositiva",
        "pasa a la siguiente diapositiva",
        "en la siguiente diapositiva",
        "en la siguiente imagen",
        "continuemos en la siguiente",
        "pasemos a la siguiente",
        "pasa a la siguiente",
        "diapositiva siguiente",
        "siguiente diapositiva",
        "dispositiva siguiente",
        "siguiente dispositiva",
        "la siguiente diapositiva",
        "la siguiente dispositiva",
        "la siguiente imagen",
        "imagen siguiente",
        "siguiente imagen",
        "siguiente lamina",
        "lamina siguiente",
        "siguiente slide",
        "slide siguiente",
        "la siguiente",
        "a continuacion",
    ];
    const NEXT_WORDS: &[&str] = &[
        "adelante",
        "siguiente",
        "continuemos",
        "avancemos",
        "avanza",
        "avanzar",
        "sigamos",
    ];

    if RETURN_CMDS.iter().any(|c| norm_text.contains(c)) {
        return Some(VoiceNavCommand::ReturnToSlide);
    }
    // Single-word nav triggers ("adelante", "siguiente", "atras", "anterior") ONLY fire
    // when the utterance is short (<= 3 words) so normal preaching sentences like
    // "Para salir adelante, no para salir de esa condición" NEVER jump slides!
    let short_utterance = norm_text.split_whitespace().count() <= 3;
    if PREV_PHRASES.iter().any(|c| norm_text.contains(c))
        || (short_utterance && PREV_WORDS.iter().any(|w| contains_word(norm_text, w)))
    {
        return Some(VoiceNavCommand::PrevSlide);
    }
    if NEXT_PHRASES.iter().any(|c| norm_text.contains(c))
        || (short_utterance && NEXT_WORDS.iter().any(|w| contains_word(norm_text, w)))
    {
        return Some(VoiceNavCommand::NextSlide);
    }
    None
}

/// Explicit Spanish emphasis triggers that intentionally highlight a word in the active verse.
fn has_emphasis_trigger(norm_text: &str) -> bool {
    const EMPHASIS: &[&str] = &[
        "observemos",
        "observe",
        "miremos",
        "miren esa palabra",
        "miren esta palabra",
        "fijense",
        "fijate",
        "noten",
        "nota la palabra",
        "esa palabra",
        "esta palabra",
        "palabra clave",
        "la importancia",
        "importante",
        "subrayemos",
        "subraya",
        "resaltemos",
        "resalta",
        "enfatizo",
        "destaquemos",
    ];
    EMPHASIS.iter().any(|t| norm_text.contains(t))
}

/// Explicit Spanish preacher intent phrases that arm spontaneous scripture idea search.
const INTENT_TRIGGERS: &[&str] = &[
    "en la palabra de dios dice",
    "miremos lo que dice la palabra de dios",
    "miremos lo que dice la palabra",
    "miremos lo que dice la escritura",
    "miremos en la palabra de dios",
    "miremos en la escritura",
    "la palabra de dios nos habla",
    "la palabra de dios nos dice",
    "la palabra de dios dice",
    "la palabra de dios ensena",
    "en la palabra de dios",
    "la palabra nos habla",
    "la palabra nos dice",
    "la palabra dice",
    "dice la palabra",
    "la escritura nos habla",
    "la escritura nos dice",
    "en la escritura dice",
    "la escritura dice",
    "dice la escritura",
    "en la escritura",
    "la biblia nos habla",
    "la biblia nos ensena",
    "la biblia nos dice",
    "en la biblia dice",
    "la biblia dice",
    "dice la biblia",
    "en la biblia",
    "busquemos en la escritura",
    "busquemos en la biblia",
    "busquemos en la palabra",
    "busquemos en",
    "vamos a leer",
    "leamos en",
    "abramos en",
    "abran sus biblias",
    "abre tu biblia",
    "como esta escrito",
    "escrito esta",
    "esta escrito",
    "como dice el senor",
    "como dice la palabra",
    "dice el senor",
    "dice el apostol",
];

pub fn has_intent_trigger(norm_text: &str) -> bool {
    INTENT_TRIGGERS.iter().any(|t| norm_text.contains(t))
}

/// Extracts the spoken scripture clause *after* an explicit intent trigger
/// (e.g. `"en la palabra de dios dice que no temas"` -> `Some("que no temas")`),
/// so words like `"palabra"` or `"dios"` in the intro never pollute the FST query.
pub fn extract_intent_clause(norm_text: &str) -> Option<&str> {
    for trigger in INTENT_TRIGGERS {
        if let Some(idx) = norm_text.find(trigger) {
            let after = norm_text[idx + trigger.len()..].trim();
            // Do not strip "la palabra de dios" when it is the subject of a verse itself
            // (e.g. "la palabra de dios es viva y eficaz" -> Hebreos 4:12).
            if *trigger == "la palabra de dios" && after.starts_with("es ") {
                return None;
            }
            if !after.is_empty() {
                return Some(after);
            }
        }
    }
    None
}

fn cues_match(
    cues: &[Cue],
    norm_transcript: &str,
    tokens: &[String],
    parsed_ref: Option<(VerseId, VerseId)>,
    confidence: f32,
) -> bool {
    for cue in cues {
        if confidence < cue.min_confidence {
            continue;
        }
        match &cue.kind {
            CueKind::TriggerPhrase(phrase) => {
                let norm_phrase = normalize_spanish(phrase);
                if !norm_phrase.is_empty() && norm_transcript.contains(&norm_phrase) {
                    return true;
                }
            }
            CueKind::ScriptureRef { start_id, end_id } => {
                if parsed_ref == Some((*start_id, *end_id)) {
                    return true;
                }
            }
            CueKind::KeywordSequence(kws) => {
                // Bag-of-words overlap: matches when >= 2 distinctive slide keywords are spoken
                // regardless of exact word order (ideal for NotebookLM OCR slides).
                if kws.is_empty() {
                    continue;
                }
                let matched_count = kws
                    .iter()
                    .filter(|kw| {
                        let norm_kw = normalize_spanish(kw);
                        tokens.iter().any(|t| *t == norm_kw)
                    })
                    .count();
                let needed = kws.len().min(2);
                if matched_count >= needed {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use kf_bible::{build_sample_rvr1960_kfb, BibleStore};
    use kf_domain::{
        Cue, CueKind, DecisionReason, HighlightStyle, Scene, SceneMedia, Sermon, StageDelta,
        TemplateId, ThemeConfig,
    };
    use tempfile::NamedTempFile;

    use super::*;

    fn fixture_store() -> (NamedTempFile, BibleStore) {
        let tmp = NamedTempFile::new().unwrap();
        build_sample_rvr1960_kfb(tmp.path()).unwrap();
        let store = BibleStore::open(tmp.path()).unwrap();
        (tmp, store)
    }

    fn fixture_sermon(store: &BibleStore) -> Sermon {
        let eph_22 = store.find_verse_id(49, 1, 22).unwrap();
        let eph_23 = store.find_verse_id(49, 1, 23).unwrap();
        let jn_3_16 = store.find_verse_id(43, 3, 16).unwrap();

        Sermon {
            id: "sermon-001".to_string(),
            title: "Cristo, Cabeza de la Iglesia".to_string(),
            speaker: "Pastor Demo".to_string(),
            default_theme: ThemeConfig::for_template(TemplateId::CinematicStory),
            scenes: vec![
                Scene {
                    index: 0,
                    title: "Portada".to_string(),
                    media: SceneMedia::TitleCard {
                        title: "Cristo, Cabeza de la Iglesia".to_string(),
                        subtitle: Some("Efesios 1:22-23".to_string()),
                    },
                    cues: vec![],
                },
                Scene {
                    index: 1,
                    title: "Lectura Efesios 1:22-23".to_string(),
                    media: SceneMedia::Passage {
                        start_id: eph_22,
                        end_id: eph_23,
                        keywords: vec![
                            "sometió".to_string(),
                            "cabeza".to_string(),
                            "iglesia".to_string(),
                            "plenitud".to_string(),
                        ],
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
                    title: "Ilustración del Cuerpo".to_string(),
                    media: SceneMedia::ImageAsset {
                        asset_key: "img_body_light".to_string(),
                        vignette: 0.45,
                    },
                    cues: vec![Cue {
                        id: 2,
                        kind: CueKind::TriggerPhrase("un solo cuerpo vivo".to_string()),
                        min_confidence: 0.70,
                    }],
                },
                Scene {
                    index: 3,
                    title: "Llamado Final Juan 3:16".to_string(),
                    media: SceneMedia::Passage {
                        start_id: jn_3_16,
                        end_id: jn_3_16,
                        keywords: vec!["amó".to_string(), "vida".to_string(), "eterna".to_string()],
                    },
                    cues: vec![Cue {
                        id: 3,
                        kind: CueKind::TriggerPhrase("porque de tal manera".to_string()),
                        min_confidence: 0.80,
                    }],
                },
            ],
        }
    }

    #[test]
    fn enforces_no_spoiler_invariant_and_hysteresis() {
        let (_tmp, store) = fixture_store();
        let sermon = fixture_sermon(&store);
        let mut engine = KerygmaEngine::new(&store, sermon, EngineConfig::default());

        // Speaking Scene 2's cue while on Scene 0 MUST be blocked (no spoilers).
        let spoiler = engine.ingest_transcript("somos un solo cuerpo vivo", 0.95, 100);
        assert_eq!(spoiler.reason, DecisionReason::SpoilerBlocked);
        assert!(spoiler.deltas.is_empty());
        assert_eq!(engine.current_scene(), 0);

        // Speaking Scene 1's scripture cue arms hysteresis at t=1000ms.
        let armed = engine.ingest_transcript(
            "abramos en Efesios uno del veintidós al veintitrés",
            0.92,
            1_000,
        );
        assert_eq!(armed.reason, DecisionReason::HysteresisPending);
        assert!(armed.deltas.is_empty());
        assert_eq!(engine.current_scene(), 0);

        // At t=1150ms (< 300ms), still pending.
        let still_pending = engine.ingest_transcript(
            "Efesios uno del veintidós al veintitrés",
            0.94,
            1_150,
        );
        assert_eq!(still_pending.reason, DecisionReason::HysteresisPending);
        assert_eq!(engine.current_scene(), 0);

        // At t=1320ms (>= 300ms), commits Scene 0 -> Scene 1 and projects passage.
        let committed = engine.ingest_transcript(
            "Efesios uno del veintidós al veintitrés",
            0.95,
            1_320,
        );
        assert_eq!(committed.reason, DecisionReason::SceneAdvanced);
        assert_eq!(engine.current_scene(), 1);
        assert_eq!(committed.deltas.len(), 2);
        assert!(matches!(committed.deltas[0], StageDelta::JumpToScene(1)));
        assert!(matches!(
            committed.deltas[1],
            StageDelta::ShowPassage { .. }
        ));
    }

    #[test]
    fn highlights_keywords_and_advances_continuous_reading() {
        let (_tmp, store) = fixture_store();
        let sermon = fixture_sermon(&store);
        let mut engine = KerygmaEngine::new(
            &store,
            sermon,
            EngineConfig {
                hysteresis_ms: 0,
                ..Default::default()
            },
        );

        // Advance to Scene 1 (Efesios 1:22-23).
        let t1 = engine.ingest_transcript("Efesios uno del veintidós al veintitrés", 0.95, 100);
        assert_eq!(t1.reason, DecisionReason::SceneAdvanced);

        // Normal reading stays calm and stable (no distracting karaoke highlight).
        let calm = engine.ingest_transcript("y sometió todas las cosas bajo sus pies", 0.95, 400);
        assert_eq!(calm.reason, DecisionReason::NoMatch);

        // Explicit emphasis phrase ("observemos la palabra...") highlights ONLY the emphasized words!
        let t2 = engine.ingest_transcript(
            "observemos las palabras sometió cabeza e iglesia que aparecen allí",
            0.95,
            600,
        );
        assert_eq!(t2.reason, DecisionReason::KeywordHighlighted);
        assert_eq!(t2.deltas.len(), 3);
        assert!(t2
            .deltas
            .iter()
            .all(|d| matches!(d, StageDelta::HighlightWord(_))));

        // Now test spontaneous passage + continuous reading (idx + 1): Salmos 23:1 -> 23:2.
        let ps1 = store.find_verse_id(19, 23, 1).unwrap();
        let ps2 = store.find_verse_id(19, 23, 2).unwrap();

        let t3 = engine.ingest_transcript("miren Salmo veintitrés uno", 0.95, 1_000);
        assert_eq!(t3.reason, DecisionReason::PassageProjected);
        assert_eq!(
            t3.deltas,
            vec![StageDelta::ShowPassage {
                start_id: ps1,
                end_id: ps1
            }]
        );

        // Preacher continues reading Salmos 23:2 without announcing the verse number!
        let t4 = engine.ingest_transcript(
            "en lugares de delicados pastos me hará descansar junto a aguas de reposo",
            0.93,
            2_000,
        );
        assert_eq!(t4.reason, DecisionReason::ContinuousVerseAdvanced);
        assert_eq!(
            t4.deltas[0],
            StageDelta::ShowPassage {
                start_id: ps2,
                end_id: ps2
            }
        );
        assert_eq!(engine.active_passage(), Some((ps2, ps2)));
    }

    #[test]
    fn freeze_undo_and_live_theme_updates_work_deterministically() {
        let (_tmp, store) = fixture_store();
        let sermon = fixture_sermon(&store);
        let mut engine = KerygmaEngine::new(
            &store,
            sermon,
            EngineConfig {
                hysteresis_ms: 0,
                ..Default::default()
            },
        );

        // Freeze suppresses autonomous transitions.
        let f = engine.set_freeze(true, 100);
        assert_eq!(f.deltas, vec![StageDelta::Freeze(true)]);
        let suppressed =
            engine.ingest_transcript("Efesios uno del veintidós al veintitrés", 0.99, 200);
        assert_eq!(suppressed.reason, DecisionReason::FrozenSuppressed);
        assert_eq!(engine.current_scene(), 0);

        // Unfreeze & advance, then undo.
        engine.set_freeze(false, 300);
        engine.ingest_transcript("Efesios uno del veintidós al veintitrés", 0.99, 400);
        assert_eq!(engine.current_scene(), 1);

        let undone = engine.undo(500).unwrap();
        assert_eq!(engine.current_scene(), 0);
        assert_eq!(undone.deltas, vec![StageDelta::JumpToScene(0)]);

        // Update theme live.
        let mut editorial = ThemeConfig::for_template(TemplateId::ExpositoryEditorial);
        editorial.highlight_style = HighlightStyle::FocusDim;
        let theme_trace = engine.update_theme(editorial, 600);
        assert_eq!(
            theme_trace.deltas,
            vec![StageDelta::UpdateTheme(editorial)]
        );
        assert_eq!(engine.theme(), editorial);
    }

    #[test]
    fn resolves_scripture_reference_split_across_natural_pause() {
        let (_tmp, store) = fixture_store();
        let sermon = fixture_sermon(&store);
        let mut engine = KerygmaEngine::new(
            &store,
            sermon,
            EngineConfig {
                hysteresis_ms: 0,
                ..Default::default()
            },
        );

        let part1 = engine.ingest_transcript("abramos en Efesios uno", 0.90, 1_000);
        assert_eq!(part1.reason, DecisionReason::NoMatch);

        let part2 = engine.ingest_transcript("del veintidós al veintitrés", 0.92, 1_500);
        assert_eq!(part2.reason, DecisionReason::SceneAdvanced);
        assert_eq!(engine.current_scene(), 1);
    }

    #[test]
    fn matches_verse_by_spoken_idea_via_fst_without_citation() {
        let (_tmp, store) = fixture_store();
        let sermon = fixture_sermon(&store);
        let mut engine = KerygmaEngine::new(
            &store,
            sermon,
            EngineConfig {
                hysteresis_ms: 0,
                ..Default::default()
            },
        );

        // Preacher quotes Filipenses 4:13 with intent phrase "la escritura dice".
        let trace = engine.ingest_transcript(
            "la escritura dice todo lo puedo en Cristo que me fortalece",
            0.94,
            500,
        );
        let phil_4_13 = store.find_verse_id(50, 4, 13).unwrap();
        assert_eq!(trace.reason, DecisionReason::PassageProjected);
        assert_eq!(
            trace.deltas[0],
            StageDelta::ShowPassage {
                start_id: phil_4_13,
                end_id: phil_4_13
            }
        );
        // Should also immediately highlight spoken words!
        assert!(trace
            .deltas
            .iter()
            .any(|d| matches!(d, StageDelta::HighlightWord(_))));

        // Preacher says "en la escritura dice que tanto amó Dios al mundo" -> infers Juan 3:16!
        let jn_trace = engine.ingest_transcript(
            "en la escritura dice que tanto amó Dios al mundo",
            0.94,
            5_000,
        );
        let jn_3_16 = store.find_verse_id(43, 3, 16).unwrap();
        assert_eq!(jn_trace.reason, DecisionReason::PassageProjected);
        assert_eq!(
            jn_trace.deltas[0],
            StageDelta::ShowPassage {
                start_id: jn_3_16,
                end_id: jn_3_16
            }
        );

        // Casual speech without intent trigger does NOT accidentally jump slides!
        let casual = engine.ingest_transcript("hoy hace buen clima en la ciudad", 0.95, 10_000);
        assert_eq!(casual.reason, DecisionReason::NoMatch);

        // Long sentence containing "adelante" MUST NOT accidentally advance slides!
        let salir_adelante = engine.ingest_transcript(
            "Para salir adelante, no para salir de esa condición económica",
            0.95,
            15_000,
        );
        assert_eq!(salir_adelante.reason, DecisionReason::NoMatch);
    }
}
