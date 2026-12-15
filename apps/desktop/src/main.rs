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

const PILL_WIDTH: f32 = 472.0;
const PILL_HEIGHT: f32 = 54.0;
const CARD_GAP: f32 = 9.0;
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
    card_window: Option<(WindowHandle<CardWindow>, f32)>,
    card_opening: bool,
    pill_window: Option<WindowHandle<PillWindow>>,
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
            card_opening: false,
            pill_window: None,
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
            ActivePanel::Response => Some(106.0),
            ActivePanel::Settings => Some(244.0),
            ActivePanel::OpenUi => Some(304.0),
        }
    }

    fn focus_pill(entity: &Entity<Self>, cx: &mut App) {
        if let Some(pill) = entity.read(cx).pill_window {
            let _ = pill.update(cx, |view, window, cx| {
                let focus = view.focus_handle(cx);
                window.activate_window();
                window.focus(&focus, cx);
                cx.notify();
            });
        }
    }

    fn sync_card_window(entity: &Entity<Self>, cx: &mut App) {
        let desired_height = entity.read(cx).card_height();
        let existing = entity.read(cx).card_window;
        let opening = entity.read(cx).card_opening;

        match (desired_height, existing) {
            (None, Some((handle, _))) => {
                entity.update(cx, |m, _| m.card_window = None);
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
            (Some(height), Some((handle, prev_height))) if (height - prev_height).abs() <= 0.5 => {
                let _ = handle.update(cx, |_, _, cx| {
                    cx.notify();
                });
            }
            (Some(height), Some((handle, _))) => {
                entity.update(cx, |m, _| m.card_window = None);
                let _ = handle.update(cx, |_, window, _| window.remove_window());
                Self::open_card_window(entity, height, cx);
            }
            (Some(height), None) => {
                if !opening {
                    Self::open_card_window(entity, height, cx);
                }
            }
            (None, None) => {}
        }
    }

    fn open_card_window(entity: &Entity<Self>, height: f32, cx: &mut App) {
        entity.update(cx, |m, _| m.card_opening = true);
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
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            },
            move |_, cx| {
                cx.new(|cx| CardWindow {
                    model,
                    focus: cx.focus_handle(),
                })
            },
        );
        cx.spawn(async move |cx| {
            if let Ok(handle) = open_task.await {
                let mut should_remove = false;
                store_entity.update(cx, |m, _| {
                    m.card_opening = false;
                    if m.card_height().is_some() {
                        m.card_window = Some((handle, height));
                    } else {
                        should_remove = true;
                    }
                });
                if should_remove {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                }
            } else {
                store_entity.update(cx, |m, _| m.card_opening = false);
            }
        })
        .detach();
    }

    fn set_theme(&mut self, theme: ThemeKind) {
        let mut next = self.state.appearance.clone();
        next.theme = theme;
        if self.history.apply(next).is_ok() {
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
        let active_harness = self.config.active_harness.clone();
        let harness_profile = self
            .config
            .harnesses
            .iter()
            .find(|h| h.name == active_harness)
            .cloned();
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

            let full_prompt = format!(
                "User request: {prompt}\nMemory: {memory_context}\nSemantic screen:\n{semantic_context}"
            );
            let reply_result: Result<String, String> = if active_harness != "local-llama"
                && let Some(profile) = harness_profile
            {
                profile
                    .run(&full_prompt)
                    .map(|res| res.text)
                    .map_err(|err| format!("Harness '{active_harness}' failed: {err}"))
            } else {
                let base_url = std::env::var("AURELION_BASE_URL")
                    .unwrap_or_else(|_| "http://127.0.0.1:18080/v1".into());
                let model =
                    std::env::var("AURELION_MODEL").unwrap_or_else(|_| "qwen2.5-0.5b".into());
                let mut llm = OpenAiCompatibleConfig::local_llama(base_url, model);
                llm.api_key = std::env::var("AURELION_API_KEY").ok();
                llm.system_prompt =
                    Some("You are Aurelion, a fast vision-free desktop agent. Be concise.".into());
                llm.chat(&full_prompt).map_err(|err| {
                    format!("Local model offline ({err}); start llama-server or connect a harness.")
                })
            };
            let elapsed = started.elapsed().as_secs_f32();
            let outcome = match reply_result {
                Ok(reply) => {
                    let card = if openui_enabled {
                        parse_openui_lang(&reply).ok()
                    } else {
                        None
                    };
                    (reply, card, elapsed)
                }
                Err(err) => (err, None, elapsed),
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

fn contrast_on(bg: u32) -> u32 {
    let r = (bg >> 24) & 0xff;
    let g = (bg >> 16) & 0xff;
    let b = (bg >> 8) & 0xff;
    if r * 299 + g * 587 + b * 114 > 150_000 {
        0x0e1014ff
    } else {
        0xffffffff
    }
}

fn waveform_bars(listening: bool, bar_color: u32) -> impl IntoElement {
    let heights = if listening {
        [8.0, 16.0, 12.0, 18.0, 8.0]
    } else {
        [6.0, 12.0, 17.0, 12.0, 6.0]
    };
    let mut row = div().flex().items_center().justify_center().gap(px(2.5));
    for h in heights {
        row = row.child(div().w(px(2.5)).h(px(h)).rounded_full().bg(rgba(bar_color)));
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
            .pr(px(8.0))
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
                    .text_size(px(15.0))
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
                    .size(px(38.0))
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
                    .child(waveform_bars(listening, contrast_on(palette.accent))),
            )
    }
}

struct CardWindow {
    model: Entity<AurelionModel>,
    focus: FocusHandle,
}

impl Focusable for CardWindow {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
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
                    .child(div().size(px(7.0)).rounded_full().bg(rgba(palette.accent)))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(palette.text))
                            .child("Aurelion"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgba(palette.muted_text))
                            .child(elapsed_label),
                    )
                    .child(
                        div()
                            .id("close-card")
                            .cursor_pointer()
                            .size(px(22.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(rgba(palette.input))
                            .text_size(px(13.0))
                            .text_color(rgba(palette.muted_text))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    let model = this.model.clone();
                                    model.update(cx, |m, cx| {
                                        m.dismiss();
                                        m.card_window = None;
                                        cx.notify();
                                    });
                                    window.remove_window();
                                    AurelionModel::focus_pill(&model, cx);
                                }),
                            )
                            .child("×"),
                    ),
            );

        let mut card = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    let model = this.model.clone();
                    model.update(cx, |m, cx| {
                        m.dismiss();
                        m.state.draft.clear();
                        m.card_window = None;
                        cx.notify();
                    });
                    window.remove_window();
                    AurelionModel::focus_pill(&model, cx);
                }
            }))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .w_full()
            .h_full()
            .px(px(18.0))
            .py(px(15.0))
            .rounded(px(18.0))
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
                            cx.listener(move |this, _, window, cx| {
                                let model = this.model.clone();
                                let prev_height = model.read(cx).card_window.map(|(_, h)| h);
                                model.update(cx, |m, cx| {
                                    m.apply_suggestion(&insert_value);
                                    cx.notify();
                                });
                                let next_height = model.read(cx).card_height();
                                if next_height.is_none()
                                    || prev_height
                                        .zip(next_height)
                                        .is_some_and(|(a, b)| (a - b).abs() > 0.5)
                                {
                                    model.update(cx, |m, _| m.card_window = None);
                                    window.remove_window();
                                    AurelionModel::sync_card_window(&model, cx);
                                }
                                AurelionModel::focus_pill(&model, cx);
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
            let light_surface = contrast_on(palette.surface) == 0x0e1014ff;
            let track_bg = if light_surface {
                0x00000014
            } else {
                0x08090cff
            };
            let active_bg = if light_surface {
                0xffffffff
            } else {
                0x242834ff
            };
            let current_space = m.state.space;
            let current_mode = m.state.mode;

            let mut space_seg = div()
                .flex()
                .items_center()
                .p(px(2.5))
                .rounded(px(9.0))
                .bg(rgba(track_bg))
                .border_1()
                .border_color(rgba(palette.border));
            for (idx, (sp, label)) in [
                (ExecutionSpace::Local, "Local"),
                (ExecutionSpace::LocalVm, "VM"),
                (ExecutionSpace::Cloud, "Cloud"),
            ]
            .into_iter()
            .enumerate()
            {
                let selected = current_space == sp;
                space_seg = space_seg.child(
                    div()
                        .id(("seg-space", idx))
                        .cursor_pointer()
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(6.5))
                        .bg(rgba(if selected { active_bg } else { 0x00000000 }))
                        .text_size(px(12.0))
                        .font_weight(if selected {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(rgba(if selected {
                            palette.text
                        } else {
                            palette.muted_text
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.model.update(cx, |m, cx| {
                                    m.state.space = sp;
                                    m.save_config();
                                    cx.notify();
                                });
                                cx.notify();
                            }),
                        )
                        .child(label),
                );
            }

            let mut mode_seg = div()
                .flex()
                .items_center()
                .p(px(2.5))
                .rounded(px(9.0))
                .bg(rgba(track_bg))
                .border_1()
                .border_color(rgba(palette.border));
            for (idx, (md, label)) in [(ControlMode::Live, "Live"), (ControlMode::Ghost, "Ghost")]
                .into_iter()
                .enumerate()
            {
                let selected = current_mode == md;
                mode_seg = mode_seg.child(
                    div()
                        .id(("seg-mode", idx))
                        .cursor_pointer()
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(6.5))
                        .bg(rgba(if selected { active_bg } else { 0x00000000 }))
                        .text_size(px(12.0))
                        .font_weight(if selected {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(rgba(if selected {
                            palette.text
                        } else {
                            palette.muted_text
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.model.update(cx, |m, cx| {
                                    m.state.mode = md;
                                    m.save_config();
                                    cx.notify();
                                });
                                cx.notify();
                            }),
                        )
                        .child(label),
                );
            }

            let mut harness_seg = div()
                .flex()
                .items_center()
                .p(px(2.5))
                .rounded(px(9.0))
                .bg(rgba(track_bg))
                .border_1()
                .border_color(rgba(palette.border));
            for (idx, (id_name, short)) in [
                ("devin", "Devin"),
                ("local-llama", "Local"),
                ("codex", "Codex"),
                ("claude", "Claude"),
                ("pi", "Pi"),
            ]
            .into_iter()
            .enumerate()
            {
                let selected = active_harness == id_name;
                let chosen = id_name.to_string();
                harness_seg = harness_seg.child(
                    div()
                        .id(("seg-harness", idx))
                        .cursor_pointer()
                        .px(px(9.0))
                        .py(px(4.0))
                        .rounded(px(6.5))
                        .bg(rgba(if selected { active_bg } else { 0x00000000 }))
                        .text_size(px(12.0))
                        .font_weight(if selected {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(rgba(if selected {
                            palette.text
                        } else {
                            palette.muted_text
                        }))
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
                        .child(short),
                );
            }

            let mut theme_seg = div()
                .flex()
                .items_center()
                .p(px(2.5))
                .rounded(px(9.0))
                .bg(rgba(track_bg))
                .border_1()
                .border_color(rgba(palette.border));
            for (idx, (theme, short)) in [
                (ThemeKind::Black, "Dark"),
                (ThemeKind::Normal, "Light"),
                (ThemeKind::LiquidGlass, "Glass"),
                (ThemeKind::FrostedGlass, "Frost"),
                (ThemeKind::Acrylic, "Acrylic"),
            ]
            .into_iter()
            .enumerate()
            {
                let selected = active_theme == theme;
                theme_seg = theme_seg.child(
                    div()
                        .id(("seg-theme", idx))
                        .cursor_pointer()
                        .px(px(9.0))
                        .py(px(4.0))
                        .rounded(px(6.5))
                        .bg(rgba(if selected { active_bg } else { 0x00000000 }))
                        .text_size(px(12.0))
                        .font_weight(if selected {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(rgba(if selected {
                            palette.text
                        } else {
                            palette.muted_text
                        }))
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
                        .child(short),
                );
            }

            let row = |label: &'static str, control: gpui::Div, divider: bool| {
                let mut r = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .py(px(7.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(palette.muted_text))
                            .child(label),
                    )
                    .child(control);
                if divider {
                    r = r.border_b_1().border_color(rgba(palette.border));
                }
                r
            };

            let _ = (space, mode, openui_enabled, vision_allowed);
            card = card.child(
                div()
                    .flex()
                    .flex_col()
                    .child(row("Space", space_seg, true))
                    .child(row("Control", mode_seg, true))
                    .child(row("Harness", harness_seg, true))
                    .child(row("Theme", theme_seg, false)),
            );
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
        let store_pill_model = model.clone();
        let open_pill = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(pill_bounds)),
                titlebar: None,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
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
        );
        cx.spawn(async move |cx| {
            if let Ok(handle) = open_pill.await {
                store_pill_model.update(cx, |m, _| m.pill_window = Some(handle));
            }
        })
        .detach();

        let poll_model = model.clone();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(80))
                    .await;
                let updated = poll_model.update(cx, |m, cx| {
                    let changed = m.poll_background();
                    if changed {
                        cx.notify();
                    }
                    changed
                });
                if updated {
                    cx.update(|cx| {
                        AurelionModel::sync_card_window(&poll_model, cx);
                    });
                }
            }
        })
        .detach();

        AurelionModel::sync_card_window(&model, cx);
        cx.activate(true);
    });
}
