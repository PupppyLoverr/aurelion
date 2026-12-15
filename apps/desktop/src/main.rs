mod openui_view;

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aurelion_core::{Command, CommandKind};
use aurelion_integrations::{OpenAiCompatibleConfig, OpenUiNode, parse_openui_lang};
use aurelion_memory::MemoryStore;
use aurelion_orchestration::{AppConfig, GuestOs, VmManager};
use aurelion_semantic::{SemanticGraph, capture_frontmost};
use aurelion_ui_model::{
    AppearanceHistory, ControlMode, ExecutionSpace, PillState, ThemeKind, suggest_for_draft,
};
use aurelion_voice::{LocalWhisper, record_utterance};
use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    Point, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, div, prelude::*, px, rgba, size,
};
use gpui_platform::application;

use crate::openui_view::render_openui_node;

const PILL_WIDTH: f32 = 520.0;
const PILL_HEIGHT: f32 = 62.0;
const CARD_GAP: f32 = 10.0;
const BOTTOM_MARGIN: f32 = 96.0;

#[cfg(target_os = "macos")]
const UI_FONT: &str = ".SystemUIFont";
#[cfg(not(target_os = "macos"))]
const UI_FONT: &str = "Roboto";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActivePanel {
    None,
    Response,
    Settings,
    OpenUi,
}

type PendingResult = Arc<Mutex<Option<(String, Option<OpenUiNode>, f32)>>>;

struct AurelionModel {
    state: PillState,
    config: AppConfig,
    history: AppearanceHistory,
    response_text: Option<String>,
    elapsed_secs: Option<f32>,
    panel: ActivePanel,
    openui_card: Option<OpenUiNode>,
    pending_result: PendingResult,
    voice_stop: Arc<AtomicBool>,
    card_window: Option<WindowHandle<CardWindow>>,
}

impl AurelionModel {
    fn new(initial_panel: ActivePanel, initial_draft: String) -> Self {
        let config = AppConfig::load_or_default(&AppConfig::default_path());
        let mut state = PillState {
            space: config.default_space,
            mode: config.default_mode,
            appearance: config.appearance.clone(),
            draft: initial_draft,
            listening: false,
            busy: false,
        };
        let history = AppearanceHistory::new(state.appearance.clone());
        let (response_text, elapsed_secs, openui_card) = match initial_panel {
            ActivePanel::Response => (
                Some(
                    "Observed Simulator (16 semantic nodes) in Ghost Mode — ready without vision."
                        .into(),
                ),
                Some(0.14),
                None,
            ),
            ActivePanel::OpenUi => (None, Some(0.11), Some(sample_status_card(&state, &config))),
            ActivePanel::Settings => {
                state.draft.clear();
                (None, None, None)
            }
            ActivePanel::None => (None, None, None),
        };
        Self {
            state,
            config,
            history,
            response_text,
            elapsed_secs,
            panel: initial_panel,
            openui_card,
            pending_result: Arc::new(Mutex::new(None)),
            voice_stop: Arc::new(AtomicBool::new(false)),
            card_window: None,
        }
    }

    fn save_config(&mut self) {
        self.config.appearance = self.state.appearance.clone();
        self.config.default_space = self.state.space;
        self.config.default_mode = self.state.mode;
        let _ = self.config.save(&AppConfig::default_path());
    }

    fn card_height(&self) -> Option<f32> {
        let suggestions = suggest_for_draft(&self.state.draft, 5);
        if !suggestions.is_empty() {
            return Some(56.0 + (suggestions.len() as f32 * 36.0));
        }
        match self.panel {
            ActivePanel::None => None,
            ActivePanel::Response => Some(112.0),
            ActivePanel::Settings => Some(216.0),
            ActivePanel::OpenUi => Some(304.0),
        }
    }

    fn sync_card_window(entity: &Entity<Self>, cx: &mut App) {
        let desired_height = entity.read(cx).card_height();
        let existing = entity.read(cx).card_window;

        match (desired_height, existing) {
            (None, Some(handle)) => {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
                entity.update(cx, |m, _| m.card_window = None);
            }
            (Some(height), Some(handle)) => {
                let _ = handle.update(cx, |_, window, cx| {
                    window.resize(size(px(PILL_WIDTH), px(height)));
                    cx.notify();
                });
            }
            (Some(height), None) => {
                let bounds = card_window_bounds(PILL_WIDTH, height, cx);
                let model = entity.clone();
                let store_entity = entity.clone();
                let open_task = cx.open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        titlebar: None,
                        kind: WindowKind::PopUp,
                        is_resizable: false,
                        is_minimizable: false,
                        focus: false,
                        window_background: WindowBackgroundAppearance::Blurred,
                        ..Default::default()
                    },
                    move |_, cx| cx.new(|_| CardWindow { model }),
                );
                cx.spawn(async move |cx| {
                    if let Ok(handle) = open_task.await {
                        store_entity.update(cx, |m, _| m.card_window = Some(handle));
                    }
                })
                .detach();
            }
            (None, None) => {}
        }
    }

    fn cycle_space(&mut self) {
        self.state.space = match self.state.space {
            ExecutionSpace::Local => ExecutionSpace::LocalVm,
            ExecutionSpace::LocalVm => ExecutionSpace::Cloud,
            ExecutionSpace::Cloud => ExecutionSpace::Local,
        };
        self.save_config();
    }

    fn toggle_mode(&mut self) {
        self.state.mode = match self.state.mode {
            ControlMode::Live => ControlMode::Ghost,
            ControlMode::Ghost => ControlMode::Live,
        };
        self.save_config();
    }

    fn set_theme(&mut self, theme: ThemeKind) {
        let mut next = self.state.appearance.clone();
        next.theme = theme;
        if self.history.apply(next).is_ok() {
            self.state.appearance = self.history.current().clone();
            self.save_config();
        }
    }

    fn adjust_opacity(&mut self, delta: i16) {
        let mut next = self.state.appearance.clone();
        next.opacity = (i16::from(next.opacity) + delta).clamp(35, 100) as u8;
        if self.history.apply(next).is_ok() {
            self.state.appearance = self.history.current().clone();
            self.save_config();
        }
    }

    fn adjust_blur(&mut self, delta: i16) {
        let mut next = self.state.appearance.clone();
        next.blur = (i16::from(next.blur) + delta).clamp(0, 100) as u8;
        if self.history.apply(next).is_ok() {
            self.state.appearance = self.history.current().clone();
            self.save_config();
        }
    }

    fn undo_appearance(&mut self) {
        if self.history.undo() {
            self.state.appearance = self.history.current().clone();
            self.save_config();
        }
    }

    fn dismiss(&mut self) {
        self.panel = ActivePanel::None;
        self.response_text = None;
        self.openui_card = None;
        self.elapsed_secs = None;
    }

    fn toggle_voice(&mut self) {
        if self.state.listening {
            self.voice_stop.store(true, Ordering::Relaxed);
            self.state.listening = false;
            return;
        }
        self.state.listening = true;
        self.voice_stop.store(false, Ordering::Relaxed);
        self.response_text = Some("Listening locally with silence detection…".into());
        self.elapsed_secs = None;
        self.panel = ActivePanel::Response;

        let pending = Arc::clone(&self.pending_result);
        let stop = Arc::clone(&self.voice_stop);
        let started = Instant::now();
        std::thread::spawn(move || {
            let model = default_data_dir()
                .join("models")
                .join("ggml-tiny.en-q5_1.bin");
            let msg = match record_utterance(Duration::from_secs(6), Some(stop)) {
                Ok(samples) => {
                    let whisper = LocalWhisper::new("whisper-cli", model);
                    match whisper.transcribe_samples(&samples, 16_000) {
                        Ok(text) if !text.is_empty() => format!("Heard: \"{text}\""),
                        Ok(_) => "No speech detected (0 tokens used).".into(),
                        Err(err) => format!("Voice error: {err}"),
                    }
                }
                Err(err) => format!("Mic unavailable: {err}"),
            };
            if let Ok(mut slot) = pending.lock() {
                *slot = Some((msg, None, started.elapsed().as_secs_f32()));
            }
        });
    }

    fn apply_suggestion(&mut self, insert: &str) {
        let mut parts: Vec<&str> = self.state.draft.split_whitespace().collect();
        if parts.is_empty() {
            self.state.draft = format!("{insert} ");
        } else {
            *parts.last_mut().unwrap() = insert;
            self.state.draft = format!("{} ", parts.join(" "));
        }
    }

    fn submit(&mut self) {
        let started = Instant::now();
        let input = std::mem::take(&mut self.state.draft);
        match Command::parse(&input) {
            Ok(command) => match command.kind {
                Some(CommandKind::Ghost) => {
                    self.state.mode = ControlMode::Ghost;
                    self.response_text =
                        Some("Switched to Ghost Mode (zero cursor hijack).".into());
                    self.elapsed_secs = Some(started.elapsed().as_secs_f32());
                    self.panel = ActivePanel::Response;
                    self.save_config();
                }
                Some(CommandKind::Live) => {
                    self.state.mode = ControlMode::Live;
                    self.response_text = Some("Switched to Live Cursor (instant takeover).".into());
                    self.elapsed_secs = Some(started.elapsed().as_secs_f32());
                    self.panel = ActivePanel::Response;
                    self.save_config();
                }
                Some(CommandKind::Vm) => {
                    self.state.space = ExecutionSpace::LocalVm;
                    self.openui_card = Some(vm_overview_card());
                    self.elapsed_secs = Some(started.elapsed().as_secs_f32());
                    self.panel = ActivePanel::OpenUi;
                    self.save_config();
                }
                Some(CommandKind::Cloud) => {
                    self.state.space = ExecutionSpace::Cloud;
                    self.openui_card = Some(cloud_overview_card());
                    self.elapsed_secs = Some(started.elapsed().as_secs_f32());
                    self.panel = ActivePanel::OpenUi;
                    self.save_config();
                }
                Some(CommandKind::Ui) | Some(CommandKind::Model) => {
                    self.panel = if self.panel == ActivePanel::Settings {
                        ActivePanel::None
                    } else {
                        ActivePanel::Settings
                    };
                }
                Some(CommandKind::Swarm) => {
                    self.openui_card = Some(swarm_overview_card(&command.prompt));
                    self.elapsed_secs = Some(started.elapsed().as_secs_f32());
                    self.panel = ActivePanel::OpenUi;
                }
                Some(CommandKind::Status) => {
                    self.openui_card = Some(sample_status_card(&self.state, &self.config));
                    self.elapsed_secs = Some(started.elapsed().as_secs_f32());
                    self.panel = ActivePanel::OpenUi;
                }
                Some(CommandKind::Undo) => {
                    let msg = if self.history.undo() {
                        self.state.appearance = self.history.current().clone();
                        self.save_config();
                        "Reverted last appearance change."
                    } else {
                        "Nothing to undo."
                    };
                    self.response_text = Some(msg.into());
                    self.elapsed_secs = Some(started.elapsed().as_secs_f32());
                    self.panel = ActivePanel::Response;
                }
                Some(CommandKind::Stop) => {
                    self.state.busy = false;
                    self.state.listening = false;
                    self.voice_stop.store(true, Ordering::Relaxed);
                    self.dismiss();
                }
                _ => self.dispatch_agent_prompt(input),
            },
            Err(error) => {
                self.response_text = Some(error.to_string());
                self.elapsed_secs = Some(started.elapsed().as_secs_f32());
                self.panel = ActivePanel::Response;
            }
        }
    }

    fn dispatch_agent_prompt(&mut self, prompt: String) {
        self.state.busy = true;
        self.response_text = Some("Observing semantic screen & planning…".into());
        self.elapsed_secs = None;
        self.panel = ActivePanel::Response;

        let pending = Arc::clone(&self.pending_result);
        let openui_enabled = self.config.openui_enabled;
        let started = Instant::now();
        std::thread::spawn(move || {
            let semantic_context = capture_frontmost(1, 30)
                .ok()
                .and_then(|snap| SemanticGraph::from_snapshot(snap).ok())
                .map(|g| g.compact_text(25))
                .unwrap_or_default();

            let memory_context = MemoryStore::open(default_data_dir().join("memory.db"))
                .ok()
                .and_then(|store| store.search(&prompt, 3).ok())
                .map(|hits| {
                    hits.into_iter()
                        .map(|m| m.content)
                        .collect::<Vec<_>>()
                        .join("; ")
                })
                .unwrap_or_default();

            let base_url = std::env::var("AURELION_BASE_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:18080/v1".into());
            let model = std::env::var("AURELION_MODEL").unwrap_or_else(|_| "qwen2.5-0.5b".into());
            let mut llm = OpenAiCompatibleConfig::local_llama(base_url, model);
            llm.api_key = std::env::var("AURELION_API_KEY").ok();
            llm.system_prompt =
                Some("You are Aurelion, a fast vision-free desktop agent. Be concise.".into());

            let full_prompt = format!(
                "User request: {prompt}\nMemory: {memory_context}\nSemantic screen:\n{semantic_context}"
            );
            let elapsed = started.elapsed().as_secs_f32();
            let outcome = match llm.chat(&full_prompt) {
                Ok(reply) => {
                    let card = if openui_enabled {
                        parse_openui_lang(&reply).ok()
                    } else {
                        None
                    };
                    (reply, card, elapsed)
                }
                Err(err) => (
                    format!(
                        "Local model offline ({err}); start llama-server or connect a harness."
                    ),
                    None,
                    elapsed,
                ),
            };
            if let Ok(mut slot) = pending.lock() {
                *slot = Some(outcome);
            }
        });
    }

    fn poll_background(&mut self) -> bool {
        if let Ok(mut slot) = self.pending_result.lock()
            && let Some((msg, card, elapsed)) = slot.take()
        {
            self.state.busy = false;
            self.state.listening = false;
            self.elapsed_secs = Some(elapsed);
            if let Some(card) = card {
                self.openui_card = Some(card);
                self.panel = ActivePanel::OpenUi;
            } else {
                self.response_text = Some(msg);
                self.panel = ActivePanel::Response;
            }
            return true;
        }
        false
    }
}

struct PillWindow {
    model: Entity<AurelionModel>,
    focus: FocusHandle,
}

impl PillWindow {
    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.clone();
        model.update(cx, |m, cx| {
            match event.keystroke.key.as_str() {
                "backspace" => {
                    m.state.draft.pop();
                }
                "escape" => {
                    m.state.draft.clear();
                    m.state.busy = false;
                    m.state.listening = false;
                    m.voice_stop.store(true, Ordering::Relaxed);
                    m.dismiss();
                }
                "enter" => m.submit(),
                "tab" => {
                    let suggestions = suggest_for_draft(&m.state.draft, 1);
                    if let Some(first) = suggestions.first() {
                        m.apply_suggestion(&first.insert);
                    } else {
                        m.panel = if m.panel == ActivePanel::Settings {
                            ActivePanel::None
                        } else {
                            ActivePanel::Settings
                        };
                    }
                }
                _ => {
                    if let Some(character) = &event.keystroke.key_char
                        && !event.keystroke.modifiers.control
                        && !event.keystroke.modifiers.platform
                        && !event.keystroke.modifiers.alt
                    {
                        m.state.draft.push_str(character);
                    }
                }
            }
            cx.notify();
        });
        AurelionModel::sync_card_window(&model, cx);
        cx.notify();
    }
}

impl Focusable for PillWindow {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn waveform_bars(listening: bool) -> impl IntoElement {
    let heights = if listening {
        [10.0, 20.0, 14.0, 22.0, 10.0]
    } else {
        [7.0, 14.0, 20.0, 14.0, 7.0]
    };
    let mut row = div().flex().items_center().justify_center().gap(px(3.0));
    for h in heights {
        row = row.child(
            div()
                .w(px(2.5))
                .h(px(h))
                .rounded_full()
                .bg(rgba(0xffffffff)),
        );
    }
    row
}

impl Render for PillWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let updated = self.model.update(cx, |m, _| m.poll_background());
        if updated {
            AurelionModel::sync_card_window(&self.model, cx);
        }

        let m = self.model.read(cx);
        let palette = m.state.appearance.theme.palette();
        let surface = m.state.appearance.effective_surface();
        let draft = m.state.draft.clone();
        let listening = m.state.listening;
        let is_settings = m.panel == ActivePanel::Settings;

        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::handle_key))
            .flex()
            .items_center()
            .gap(px(12.0))
            .w_full()
            .h_full()
            .pl(px(18.0))
            .pr(px(9.0))
            .rounded(px(PILL_HEIGHT / 2.0))
            .bg(rgba(surface))
            .border_1()
            .border_color(rgba(palette.border))
            .font_family(UI_FONT)
            .child(
                div()
                    .id("drawer-chevron")
                    .cursor_pointer()
                    .px_1()
                    .text_size(px(15.0))
                    .text_color(rgba(palette.muted_text))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            let model = this.model.clone();
                            model.update(cx, |m, cx| {
                                m.panel = if m.panel == ActivePanel::Settings {
                                    ActivePanel::None
                                } else {
                                    ActivePanel::Settings
                                };
                                cx.notify();
                            });
                            AurelionModel::sync_card_window(&model, cx);
                            cx.notify();
                        }),
                    )
                    .child(if is_settings { "⌃" } else { "⌄" }),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(px(17.0))
                    .text_color(rgba(if draft.is_empty() {
                        palette.muted_text
                    } else {
                        palette.text
                    }))
                    .child(if draft.is_empty() {
                        "Speak or type".to_string()
                    } else {
                        draft
                    }),
            )
            .child(
                div()
                    .id("voice-button")
                    .cursor_pointer()
                    .size(px(44.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(rgba(palette.accent))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            let model = this.model.clone();
                            model.update(cx, |m, cx| {
                                m.toggle_voice();
                                cx.notify();
                            });
                            AurelionModel::sync_card_window(&model, cx);
                            cx.notify();
                        }),
                    )
                    .child(waveform_bars(listening)),
            )
    }
}

struct CardWindow {
    model: Entity<AurelionModel>,
}

impl Render for CardWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let palette = m.state.appearance.theme.palette();
        let surface = m.state.appearance.effective_surface();
        let space = match m.state.space {
            ExecutionSpace::Local => "Local",
            ExecutionSpace::LocalVm => "VM",
            ExecutionSpace::Cloud => "Cloud",
        };
        let mode = match m.state.mode {
            ControlMode::Live => "Live",
            ControlMode::Ghost => "Ghost",
        };
        let elapsed_label = m
            .elapsed_secs
            .map(|s| format!("{s:.2} s"))
            .unwrap_or_default();
        let suggestions = suggest_for_draft(&m.state.draft, 5);
        let panel = m.panel;
        let response_text = m.response_text.clone();
        let openui_card = m.openui_card.clone();
        let active_theme = m.state.appearance.theme;
        let opacity = m.state.appearance.opacity;
        let blur = m.state.appearance.blur;
        let active_harness = m.config.active_harness.clone();
        let openui_enabled = m.config.openui_enabled;
        let vision_allowed = m.config.vision_allowed;

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(rgba(palette.accent))
                            .child("➤"),
                    )
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(palette.text))
                            .child("aurelion"),
                    )
                    .child(
                        div()
                            .id("card-space-label")
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .text_color(rgba(palette.muted_text))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.model.update(cx, |m, cx| {
                                        m.cycle_space();
                                        cx.notify();
                                    });
                                    cx.notify();
                                }),
                            )
                            .child(format!("·  {space} · {mode}")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(rgba(palette.muted_text))
                            .child(elapsed_label),
                    )
                    .child(
                        div()
                            .id("close-card")
                            .cursor_pointer()
                            .text_size(px(15.0))
                            .text_color(rgba(palette.muted_text))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    let model = this.model.clone();
                                    model.update(cx, |m, cx| {
                                        m.dismiss();
                                        cx.notify();
                                    });
                                    AurelionModel::sync_card_window(&model, cx);
                                }),
                            )
                            .child("×"),
                    ),
            );

        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .w_full()
            .h_full()
            .px(px(20.0))
            .py(px(16.0))
            .rounded(px(22.0))
            .bg(rgba(surface))
            .border_1()
            .border_color(rgba(palette.border))
            .font_family(UI_FONT)
            .text_color(rgba(palette.text))
            .child(header);

        if !suggestions.is_empty() {
            let mut list = div().flex().flex_col().gap(px(4.0));
            for (idx, item) in suggestions.into_iter().enumerate() {
                let insert_value = item.insert.clone();
                list = list.child(
                    div()
                        .id(("suggestion", idx))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py(px(6.0))
                        .rounded(px(10.0))
                        .bg(rgba(if idx == 0 { palette.input } else { 0x00000000 }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                let model = this.model.clone();
                                model.update(cx, |m, cx| {
                                    m.apply_suggestion(&insert_value);
                                    cx.notify();
                                });
                                AurelionModel::sync_card_window(&model, cx);
                            }),
                        )
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgba(palette.text))
                                .child(item.insert),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(rgba(palette.muted_text))
                                .child(item.description),
                        ),
                );
            }
            card = card.child(list);
        } else if panel == ActivePanel::Response
            && let Some(text) = response_text
        {
            card = card.child(
                div()
                    .text_size(px(14.5))
                    .line_height(px(21.0))
                    .text_color(rgba(palette.text))
                    .child(text),
            );
        } else if panel == ActivePanel::Settings {
            let mut theme_row = div().flex().items_center().gap(px(6.0));
            for (idx, theme) in ThemeKind::ALL.into_iter().enumerate() {
                let selected = active_theme == theme;
                theme_row = theme_row.child(
                    div()
                        .id(("theme-btn", idx))
                        .cursor_pointer()
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded_full()
                        .bg(rgba(if selected {
                            palette.accent
                        } else {
                            palette.input
                        }))
                        .text_size(px(12.0))
                        .font_weight(if selected {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(rgba(if selected { 0xffffffff } else { palette.text }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.model.update(cx, |m, cx| {
                                    m.set_theme(theme);
                                    cx.notify();
                                });
                                cx.notify();
                            }),
                        )
                        .child(theme.label()),
                );
            }

            let mut harness_row = div().flex().items_center().gap(px(6.0));
            for (idx, name) in [
                "local-llama",
                "codex",
                "claude",
                "antigravity",
                "opencode",
                "pi",
            ]
            .into_iter()
            .enumerate()
            {
                let selected = active_harness == name;
                let chosen = name.to_string();
                harness_row = harness_row.child(
                    div()
                        .id(("harness-btn", idx))
                        .cursor_pointer()
                        .px(px(9.0))
                        .py(px(5.0))
                        .rounded(px(8.0))
                        .bg(rgba(if selected {
                            palette.accent
                        } else {
                            palette.input
                        }))
                        .text_size(px(12.0))
                        .text_color(rgba(if selected { 0xffffffff } else { palette.text }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.model.update(cx, |m, cx| {
                                    m.config.active_harness = chosen.clone();
                                    m.save_config();
                                    cx.notify();
                                });
                                cx.notify();
                            }),
                        )
                        .child(name),
                );
            }

            let controls_row = div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(rgba(palette.muted_text))
                                .child(format!("Opacity {opacity}%")),
                        )
                        .child(
                            div()
                                .id("op-minus")
                                .cursor_pointer()
                                .px_2()
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .bg(rgba(palette.input))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.model.update(cx, |m, cx| {
                                            m.adjust_opacity(-10);
                                            cx.notify();
                                        });
                                        cx.notify();
                                    }),
                                )
                                .child("-"),
                        )
                        .child(
                            div()
                                .id("op-plus")
                                .cursor_pointer()
                                .px_2()
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .bg(rgba(palette.input))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.model.update(cx, |m, cx| {
                                            m.adjust_opacity(10);
                                            cx.notify();
                                        });
                                        cx.notify();
                                    }),
                                )
                                .child("+"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(rgba(palette.muted_text))
                                .child(format!("Blur {blur}%")),
                        )
                        .child(
                            div()
                                .id("blur-minus")
                                .cursor_pointer()
                                .px_2()
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .bg(rgba(palette.input))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.model.update(cx, |m, cx| {
                                            m.adjust_blur(-10);
                                            cx.notify();
                                        });
                                        cx.notify();
                                    }),
                                )
                                .child("-"),
                        )
                        .child(
                            div()
                                .id("blur-plus")
                                .cursor_pointer()
                                .px_2()
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .bg(rgba(palette.input))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.model.update(cx, |m, cx| {
                                            m.adjust_blur(10);
                                            cx.notify();
                                        });
                                        cx.notify();
                                    }),
                                )
                                .child("+"),
                        ),
                )
                .child(
                    div()
                        .id("undo-ui")
                        .cursor_pointer()
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(rgba(palette.input))
                        .text_size(px(12.0))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.model.update(cx, |m, cx| {
                                    m.undo_appearance();
                                    cx.notify();
                                });
                                cx.notify();
                            }),
                        )
                        .child("Undo"),
                );

            let toggles_row = div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id("toggle-mode")
                        .cursor_pointer()
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(8.0))
                        .bg(rgba(palette.input))
                        .text_size(px(12.0))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.model.update(cx, |m, cx| {
                                    m.toggle_mode();
                                    cx.notify();
                                });
                                cx.notify();
                            }),
                        )
                        .child(format!("Control: {mode}")),
                )
                .child(
                    div()
                        .id("toggle-openui")
                        .cursor_pointer()
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(8.0))
                        .bg(rgba(palette.input))
                        .text_size(px(12.0))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.model.update(cx, |m, cx| {
                                    m.config.openui_enabled = !m.config.openui_enabled;
                                    m.save_config();
                                    cx.notify();
                                });
                                cx.notify();
                            }),
                        )
                        .child(format!(
                            "OpenUI: {}",
                            if openui_enabled { "On" } else { "Off" }
                        )),
                )
                .child(
                    div()
                        .id("toggle-vision")
                        .cursor_pointer()
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(8.0))
                        .bg(rgba(palette.input))
                        .text_size(px(12.0))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.model.update(cx, |m, cx| {
                                    m.config.vision_allowed = !m.config.vision_allowed;
                                    m.save_config();
                                    cx.notify();
                                });
                                cx.notify();
                            }),
                        )
                        .child(format!(
                            "Vision: {}",
                            if vision_allowed {
                                "Allowed"
                            } else {
                                "Fallback Only"
                            }
                        )),
                );

            card = card
                .child(theme_row)
                .child(controls_row)
                .child(harness_row)
                .child(toggles_row);
        } else if panel == ActivePanel::OpenUi
            && let Some(node) = openui_card
        {
            card = card.child(render_openui_node(&node, palette));
        }

        card
    }
}

fn default_data_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".aurelion")
}

fn sample_status_card(state: &PillState, config: &AppConfig) -> OpenUiNode {
    OpenUiNode::Card {
        title: "Vision-Free Semantic Core".into(),
        children: vec![
            OpenUiNode::Table {
                columns: vec!["Subsystem".into(), "Setting".into(), "State".into()],
                rows: vec![
                    vec![
                        "Space".into(),
                        format!("{:?}", state.space),
                        format!("{:?}", state.mode),
                    ],
                    vec![
                        "Harness".into(),
                        config.active_harness.clone(),
                        if config.vision_allowed {
                            "Vision Allowed".into()
                        } else {
                            "Semantic First".into()
                        },
                    ],
                    vec![
                        "Theme".into(),
                        state.appearance.theme.label().into(),
                        format!("{}% opacity", state.appearance.opacity),
                    ],
                ],
            },
            OpenUiNode::Confirm {
                id: "openui-ready".into(),
                title: "Native OpenUI Ready".into(),
                detail: "Cards, tables, forms & confirmations render natively in gpui-fast.".into(),
                confirm_label: "Run /swarm".into(),
                destructive: false,
            },
        ],
    }
}

fn swarm_overview_card(prompt: &str) -> OpenUiNode {
    let task = if prompt.trim().is_empty() {
        "Ready to dispatch parallel teammates across spaces.".to_string()
    } else {
        format!("Task: {prompt}")
    };
    OpenUiNode::Card {
        title: "Swarm Mission Control".into(),
        children: vec![
            OpenUiNode::Text { text: task },
            OpenUiNode::Table {
                columns: vec!["Teammate".into(), "Role".into(), "Space".into()],
                rows: vec![
                    vec!["@atlas".into(), "Systems & Code".into(), "Local".into()],
                    vec!["@nova".into(), "Research & Plan".into(), "Cloud".into()],
                    vec!["@pixel".into(), "UI/UX & Review".into(), "Local".into()],
                    vec!["@ops".into(), "VMs & Releases".into(), "Local VM".into()],
                ],
            },
        ],
    }
}

fn vm_overview_card() -> OpenUiNode {
    let dir = default_data_dir().join("vms");
    let rows = match VmManager::open(dir.join("vms.json")) {
        Ok(mgr) if !mgr.list().is_empty() => mgr
            .list()
            .into_iter()
            .map(|(cfg, status)| {
                vec![
                    cfg.name,
                    format!("{:?}", cfg.guest),
                    format!("{} vCPU · {} MiB · {:?}", cfg.cpus, cfg.memory_mib, status),
                ]
            })
            .collect(),
        _ => vec![
            vec![
                "omarchy-dev".into(),
                "Omarchy".into(),
                "4 vCPU · 4096 MiB".into(),
            ],
            vec![
                "linux-box".into(),
                "Linux".into(),
                "2 vCPU · 2048 MiB".into(),
            ],
            vec![
                "win-agent".into(),
                "Windows".into(),
                "4 vCPU · 8192 MiB".into(),
            ],
        ],
    };
    let _ = GuestOs::Omarchy;
    OpenUiNode::Card {
        title: "Isolated Local VM Spaces".into(),
        children: vec![OpenUiNode::Table {
            columns: vec!["Name".into(), "Guest".into(), "Resources".into()],
            rows,
        }],
    }
}

fn cloud_overview_card() -> OpenUiNode {
    OpenUiNode::Card {
        title: "Cloud Spaces · InstaBox & SSH".into(),
        children: vec![OpenUiNode::Table {
            columns: vec!["Provider".into(), "Spec".into(), "Connection".into()],
            rows: vec![
                vec![
                    "InstaBox ($0/mo)".into(),
                    "4 vCPU · 8 GiB · 20 GiB".into(),
                    "API Key / Auto-Resume".into(),
                ],
                vec![
                    "BYO SSH / Tailscale".into(),
                    "Any remote host".into(),
                    "aurelion-daemon :7842".into(),
                ],
            ],
        }],
    }
}

fn pill_window_bounds(width: f32, height: f32, cx: &App) -> Bounds<gpui::Pixels> {
    if let Some(display) = cx.primary_display() {
        let screen = display.bounds();
        let x = screen.origin.x + (screen.size.width - px(width)) / 2.0;
        let y = screen.origin.y + screen.size.height - px(height) - px(BOTTOM_MARGIN);
        Bounds::new(Point { x, y }, size(px(width), px(height)))
    } else {
        Bounds::centered(None, size(px(width), px(height)), cx)
    }
}

fn card_window_bounds(width: f32, height: f32, cx: &App) -> Bounds<gpui::Pixels> {
    if let Some(display) = cx.primary_display() {
        let screen = display.bounds();
        let x = screen.origin.x + (screen.size.width - px(width)) / 2.0;
        let y = screen.origin.y + screen.size.height
            - px(BOTTOM_MARGIN + PILL_HEIGHT + CARD_GAP + height);
        Bounds::new(Point { x, y }, size(px(width), px(height)))
    } else {
        Bounds::centered(None, size(px(width), px(height)), cx)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (initial_panel, initial_draft) = match args.first().map(String::as_str) {
        Some("--response") => (ActivePanel::Response, String::new()),
        Some("--settings") => (ActivePanel::Settings, String::new()),
        Some("--openui") => (ActivePanel::OpenUi, String::new()),
        Some("--autocomplete") => (ActivePanel::None, "/s".into()),
        _ => (ActivePanel::None, String::new()),
    };

    application().run(move |cx: &mut App| {
        cx.text_system()
            .add_fonts(
                [Cow::Borrowed(
                    include_bytes!("../assets/Roboto-Regular.ttf").as_slice(),
                )]
                .into(),
            )
            .expect("load bundled font");

        let model = cx.new(|_| AurelionModel::new(initial_panel, initial_draft.clone()));
        let pill_bounds = pill_window_bounds(PILL_WIDTH, PILL_HEIGHT, cx);
        let pill_model = model.clone();

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(pill_bounds)),
                titlebar: None,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Blurred,
                ..Default::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| PillWindow {
                    model: pill_model,
                    focus: cx.focus_handle(),
                });
                let focus = view.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
                view
            },
        )
        .detach_and_log_err(cx);

        AurelionModel::sync_card_window(&model, cx);
        cx.activate(true);
    });
}
