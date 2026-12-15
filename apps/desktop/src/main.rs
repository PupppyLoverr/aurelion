mod openui_view;

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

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
    App, Bounds, Context, FocusHandle, Focusable, KeyDownEvent, MouseButton, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, prelude::*, px, rgba,
    size,
};
use gpui_platform::application;

use crate::openui_view::render_openui_node;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActivePanel {
    None,
    Settings,
    OpenUi,
}

type PendingResult = Arc<Mutex<Option<(String, Option<OpenUiNode>)>>>;

struct AurelionPill {
    state: PillState,
    config: AppConfig,
    history: AppearanceHistory,
    focus: FocusHandle,
    status: String,
    panel: ActivePanel,
    openui_card: Option<OpenUiNode>,
    pending_result: PendingResult,
    voice_stop: Arc<AtomicBool>,
}

impl AurelionPill {
    fn new(cx: &mut Context<Self>, initial_panel: ActivePanel, initial_draft: String) -> Self {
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
        let openui_card = if initial_panel == ActivePanel::OpenUi {
            Some(sample_status_card(&state, &config))
        } else {
            None
        };
        if initial_panel == ActivePanel::Settings {
            state.draft.clear();
        }
        Self {
            state,
            config,
            history,
            focus: cx.focus_handle(),
            status: "Speak or type… (/ @ #)".into(),
            panel: initial_panel,
            openui_card,
            pending_result: Arc::new(Mutex::new(None)),
            voice_stop: Arc::new(AtomicBool::new(false)),
        }
    }

    fn save_config(&mut self) {
        self.config.appearance = self.state.appearance.clone();
        self.config.default_space = self.state.space;
        self.config.default_mode = self.state.mode;
        let _ = self.config.save(&AppConfig::default_path());
    }

    fn sync_window_height(&self, window: &mut Window) {
        let suggestions = suggest_for_draft(&self.state.draft, 5);
        let target_height = if !suggestions.is_empty() {
            72.0 + (suggestions.len() as f32 * 36.0) + 18.0
        } else {
            match self.panel {
                ActivePanel::None => 72.0,
                ActivePanel::Settings => 316.0,
                ActivePanel::OpenUi => 296.0,
            }
        };
        window.resize(size(px(720.0), px(target_height)));
    }

    fn cycle_space(&mut self, cx: &mut Context<Self>) {
        self.state.space = match self.state.space {
            ExecutionSpace::Local => ExecutionSpace::LocalVm,
            ExecutionSpace::LocalVm => ExecutionSpace::Cloud,
            ExecutionSpace::Cloud => ExecutionSpace::Local,
        };
        self.save_config();
        cx.notify();
    }

    fn toggle_mode(&mut self, cx: &mut Context<Self>) {
        self.state.mode = match self.state.mode {
            ControlMode::Live => ControlMode::Ghost,
            ControlMode::Ghost => ControlMode::Live,
        };
        self.save_config();
        cx.notify();
    }

    fn set_theme(&mut self, theme: ThemeKind, cx: &mut Context<Self>) {
        let mut next = self.state.appearance.clone();
        next.theme = theme;
        if self.history.apply(next).is_ok() {
            self.state.appearance = self.history.current().clone();
            self.status = format!("Theme: {}", theme.label());
            self.save_config();
        }
        cx.notify();
    }

    fn adjust_opacity(&mut self, delta: i16, cx: &mut Context<Self>) {
        let mut next = self.state.appearance.clone();
        let updated = (i16::from(next.opacity) + delta).clamp(20, 100) as u8;
        next.opacity = updated;
        if self.history.apply(next).is_ok() {
            self.state.appearance = self.history.current().clone();
            self.save_config();
        }
        cx.notify();
    }

    fn adjust_blur(&mut self, delta: i16, cx: &mut Context<Self>) {
        let mut next = self.state.appearance.clone();
        let updated = (i16::from(next.blur) + delta).clamp(0, 100) as u8;
        next.blur = updated;
        if self.history.apply(next).is_ok() {
            self.state.appearance = self.history.current().clone();
            self.save_config();
        }
        cx.notify();
    }

    fn undo_appearance(&mut self, cx: &mut Context<Self>) {
        if self.history.undo() {
            self.state.appearance = self.history.current().clone();
            self.status = "Reverted UI appearance".into();
            self.save_config();
            cx.notify();
        }
    }

    fn toggle_voice(&mut self, cx: &mut Context<Self>) {
        if self.state.listening {
            self.voice_stop.store(true, Ordering::Relaxed);
            self.state.listening = false;
            self.status = "Voice stopped".into();
            cx.notify();
            return;
        }
        self.state.listening = true;
        self.voice_stop.store(false, Ordering::Relaxed);
        self.status = "Listening locally (VAD)…".into();
        let pending = Arc::clone(&self.pending_result);
        let stop = Arc::clone(&self.voice_stop);
        std::thread::spawn(move || {
            let model = default_data_dir()
                .join("models")
                .join("ggml-tiny.en-q5_1.bin");
            let msg = match record_utterance(Duration::from_secs(6), Some(stop)) {
                Ok(samples) => {
                    let whisper = LocalWhisper::new("whisper-cli", model);
                    match whisper.transcribe_samples(&samples, 16_000) {
                        Ok(text) if !text.is_empty() => format!("Heard: {text}"),
                        Ok(_) => "No speech detected (0 tokens used)".into(),
                        Err(err) => format!("Voice error: {err}"),
                    }
                }
                Err(err) => format!("Mic unavailable: {err}"),
            };
            if let Ok(mut slot) = pending.lock() {
                *slot = Some((msg, None));
            }
        });
        cx.notify();
    }

    fn apply_suggestion(&mut self, insert: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut parts: Vec<&str> = self.state.draft.split_whitespace().collect();
        if parts.is_empty() {
            self.state.draft = format!("{insert} ");
        } else {
            *parts.last_mut().unwrap() = insert;
            self.state.draft = format!("{} ", parts.join(" "));
        }
        self.sync_window_height(window);
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "backspace" => {
                self.state.draft.pop();
            }
            "escape" => {
                self.state.draft.clear();
                self.state.busy = false;
                self.state.listening = false;
                self.voice_stop.store(true, Ordering::Relaxed);
                self.panel = ActivePanel::None;
                self.status = "Stopped".into();
            }
            "enter" => self.submit(window),
            "tab" => {
                let suggestions = suggest_for_draft(&self.state.draft, 1);
                if let Some(first) = suggestions.first() {
                    self.apply_suggestion(&first.insert, window, cx);
                    return;
                }
                self.panel = if self.panel == ActivePanel::Settings {
                    ActivePanel::None
                } else {
                    ActivePanel::Settings
                };
            }
            _ => {
                if let Some(character) = &event.keystroke.key_char
                    && !event.keystroke.modifiers.control
                    && !event.keystroke.modifiers.platform
                    && !event.keystroke.modifiers.alt
                {
                    self.state.draft.push_str(character);
                }
            }
        }
        self.sync_window_height(window);
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window) {
        let input = std::mem::take(&mut self.state.draft);
        match Command::parse(&input) {
            Ok(command) => match command.kind {
                Some(CommandKind::Ghost) => {
                    self.state.mode = ControlMode::Ghost;
                    self.status = "Ghost Mode active (zero cursor hijack)".into();
                    self.save_config();
                }
                Some(CommandKind::Live) => {
                    self.state.mode = ControlMode::Live;
                    self.status = "Live Cursor active (instant takeover)".into();
                    self.save_config();
                }
                Some(CommandKind::Vm) => {
                    self.state.space = ExecutionSpace::LocalVm;
                    self.openui_card = Some(vm_overview_card());
                    self.panel = ActivePanel::OpenUi;
                    self.status = "Switched to Local VM space".into();
                    self.save_config();
                }
                Some(CommandKind::Cloud) => {
                    self.state.space = ExecutionSpace::Cloud;
                    self.openui_card = Some(cloud_overview_card());
                    self.panel = ActivePanel::OpenUi;
                    self.status = "Switched to Cloud space (InstaBox / SSH)".into();
                    self.save_config();
                }
                Some(CommandKind::Ui) | Some(CommandKind::Model) => {
                    self.panel = if self.panel == ActivePanel::Settings {
                        ActivePanel::None
                    } else {
                        ActivePanel::Settings
                    };
                    self.status = "Appearance & harness settings".into();
                }
                Some(CommandKind::Swarm) => {
                    self.openui_card = Some(swarm_overview_card(&command.prompt));
                    self.panel = ActivePanel::OpenUi;
                    self.status = "Swarm Mission Control ready".into();
                }
                Some(CommandKind::Status) => {
                    self.openui_card = Some(sample_status_card(&self.state, &self.config));
                    self.panel = ActivePanel::OpenUi;
                    self.status = "System status".into();
                }
                Some(CommandKind::Undo) => {
                    if self.history.undo() {
                        self.state.appearance = self.history.current().clone();
                        self.status = "Undid last appearance change".into();
                        self.save_config();
                    } else {
                        self.status = "Nothing to undo".into();
                    }
                }
                Some(CommandKind::Stop) => {
                    self.state.busy = false;
                    self.state.listening = false;
                    self.voice_stop.store(true, Ordering::Relaxed);
                    self.panel = ActivePanel::None;
                    self.status = "Stopped".into();
                }
                _ => {
                    self.dispatch_agent_prompt(input);
                }
            },
            Err(error) => {
                self.status = error.to_string();
            }
        }
        self.sync_window_height(window);
    }

    fn dispatch_agent_prompt(&mut self, prompt: String) {
        self.state.busy = true;
        self.status = "Observing screen & planning…".into();
        let pending = Arc::clone(&self.pending_result);
        let openui_enabled = self.config.openui_enabled;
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
            let outcome = match llm.chat(&full_prompt) {
                Ok(reply) => {
                    let card = if openui_enabled {
                        parse_openui_lang(&reply).ok().or_else(|| {
                            Some(OpenUiNode::Card {
                                title: "Aurelion".into(),
                                children: vec![OpenUiNode::Text {
                                    text: reply.clone(),
                                }],
                            })
                        })
                    } else {
                        None
                    };
                    (reply, card)
                }
                Err(err) => (
                    format!("Local model offline ({err}); start llama-server or configure harness"),
                    None,
                ),
            };
            if let Ok(mut slot) = pending.lock() {
                *slot = Some(outcome);
            }
        });
    }

    fn poll_background(&mut self, window: &mut Window) {
        if let Ok(mut slot) = self.pending_result.lock()
            && let Some((msg, card)) = slot.take()
        {
            self.state.busy = false;
            self.state.listening = false;
            self.status = msg;
            if let Some(card) = card {
                self.openui_card = Some(card);
                self.panel = ActivePanel::OpenUi;
            }
            self.sync_window_height(window);
        }
    }
}

impl Focusable for AurelionPill {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for AurelionPill {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.poll_background(window);

        let palette = self.state.appearance.theme.palette();
        let surface = self.state.appearance.effective_surface();
        let space = match self.state.space {
            ExecutionSpace::Local => "Local",
            ExecutionSpace::LocalVm => "VM",
            ExecutionSpace::Cloud => "Cloud",
        };
        let mode = match self.state.mode {
            ControlMode::Live => "Live",
            ControlMode::Ghost => "Ghost",
        };
        let display_text = if self.state.draft.is_empty() {
            self.status.clone()
        } else {
            self.state.draft.clone()
        };
        let suggestions = suggest_for_draft(&self.state.draft, 5);

        let pill_row = div()
            .flex()
            .items_center()
            .gap_3()
            .w_full()
            .h(px(72.0))
            .px_4()
            .child(
                div()
                    .id("space-button")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .h_9()
                    .rounded_full()
                    .bg(rgba(palette.input))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.cycle_space(cx)),
                    )
                    .child(div().size_2().rounded_full().bg(rgba(palette.accent)))
                    .child(format!("{space} · {mode}")),
            )
            .child(
                div()
                    .flex_1()
                    .h_10()
                    .flex()
                    .items_center()
                    .px_3()
                    .rounded_lg()
                    .bg(rgba(palette.input))
                    .text_color(rgba(if self.state.draft.is_empty() {
                        palette.muted_text
                    } else {
                        palette.text
                    }))
                    .child(display_text),
            )
            .child(
                div()
                    .id("settings-button")
                    .cursor_pointer()
                    .px_2()
                    .h_9()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(rgba(palette.input))
                    .text_size(px(12.0))
                    .text_color(rgba(palette.muted_text))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.panel = if this.panel == ActivePanel::Settings {
                                ActivePanel::None
                            } else {
                                ActivePanel::Settings
                            };
                            this.sync_window_height(window);
                            cx.notify();
                        }),
                    )
                    .child("UI"),
            )
            .child(
                div()
                    .id("voice-button")
                    .cursor_pointer()
                    .size_10()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(rgba(if self.state.listening {
                        palette.accent
                    } else {
                        palette.input
                    }))
                    .text_color(rgba(if self.state.listening {
                        0x0b0d10ff
                    } else {
                        palette.text
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.toggle_voice(cx)),
                    )
                    .child(if self.state.listening { "■" } else { "●" }),
            );

        let mut root = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::handle_key))
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .bg(rgba(surface))
            .border_1()
            .border_color(rgba(palette.border))
            .rounded(px(self.state.appearance.radius))
            .text_color(rgba(palette.text))
            .text_size(px(14.0))
            .font_family("Roboto")
            .child(pill_row);

        if !suggestions.is_empty() {
            let mut list = div()
                .flex()
                .flex_col()
                .gap_1()
                .px_4()
                .pb_3()
                .border_t_1()
                .border_color(rgba(palette.border));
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
                        .py_1()
                        .rounded_md()
                        .bg(rgba(if idx == 0 { palette.input } else { 0x00000000 }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                this.apply_suggestion(&insert_value, window, cx);
                            }),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(rgba(palette.text))
                                .child(item.insert),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(rgba(palette.muted_text))
                                .child(item.description),
                        ),
                );
            }
            root = root.child(list);
        } else if self.panel == ActivePanel::Settings {
            let mut theme_row = div().flex().items_center().gap_2();
            for (idx, theme) in ThemeKind::ALL.into_iter().enumerate() {
                let selected = self.state.appearance.theme == theme;
                theme_row = theme_row.child(
                    div()
                        .id(("theme-btn", idx))
                        .cursor_pointer()
                        .px_3()
                        .py_1()
                        .rounded_full()
                        .bg(rgba(if selected {
                            palette.accent
                        } else {
                            palette.input
                        }))
                        .text_size(px(12.0))
                        .text_color(rgba(if selected { 0x0b0d10ff } else { palette.text }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| this.set_theme(theme, cx)),
                        )
                        .child(theme.label()),
                );
            }

            let mut harness_row = div().flex().items_center().gap_2();
            let harness_names = [
                "local-llama",
                "codex",
                "claude",
                "antigravity",
                "opencode",
                "pi",
            ];
            for (idx, name) in harness_names.into_iter().enumerate() {
                let selected = self.config.active_harness == name;
                let chosen = name.to_string();
                harness_row = harness_row.child(
                    div()
                        .id(("harness-btn", idx))
                        .cursor_pointer()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(rgba(if selected {
                            palette.accent
                        } else {
                            palette.input
                        }))
                        .text_size(px(12.0))
                        .text_color(rgba(if selected { 0x0b0d10ff } else { palette.text }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.config.active_harness = chosen.clone();
                                this.status = format!("Harness: {}", this.config.active_harness);
                                this.save_config();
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
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(rgba(palette.muted_text))
                                .child(format!("Opacity {}%", self.state.appearance.opacity)),
                        )
                        .child(
                            div()
                                .id("op-minus")
                                .cursor_pointer()
                                .px_2()
                                .rounded_md()
                                .bg(rgba(palette.input))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| this.adjust_opacity(-10, cx)),
                                )
                                .child("-"),
                        )
                        .child(
                            div()
                                .id("op-plus")
                                .cursor_pointer()
                                .px_2()
                                .rounded_md()
                                .bg(rgba(palette.input))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| this.adjust_opacity(10, cx)),
                                )
                                .child("+"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(rgba(palette.muted_text))
                                .child(format!("Blur {}%", self.state.appearance.blur)),
                        )
                        .child(
                            div()
                                .id("blur-minus")
                                .cursor_pointer()
                                .px_2()
                                .rounded_md()
                                .bg(rgba(palette.input))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| this.adjust_blur(-10, cx)),
                                )
                                .child("-"),
                        )
                        .child(
                            div()
                                .id("blur-plus")
                                .cursor_pointer()
                                .px_2()
                                .rounded_md()
                                .bg(rgba(palette.input))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| this.adjust_blur(10, cx)),
                                )
                                .child("+"),
                        ),
                )
                .child(
                    div()
                        .id("undo-ui")
                        .cursor_pointer()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(rgba(palette.input))
                        .text_size(px(12.0))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| this.undo_appearance(cx)),
                        )
                        .child("Undo"),
                );

            let toggles_row = div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .id("toggle-mode")
                        .cursor_pointer()
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(rgba(palette.input))
                        .text_size(px(12.0))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| this.toggle_mode(cx)),
                        )
                        .child(format!("Control: {mode}")),
                )
                .child(
                    div()
                        .id("toggle-openui")
                        .cursor_pointer()
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(rgba(palette.input))
                        .text_size(px(12.0))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.config.openui_enabled = !this.config.openui_enabled;
                                this.save_config();
                                cx.notify();
                            }),
                        )
                        .child(format!(
                            "OpenUI: {}",
                            if self.config.openui_enabled {
                                "On"
                            } else {
                                "Off"
                            }
                        )),
                )
                .child(
                    div()
                        .id("toggle-vision")
                        .cursor_pointer()
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(rgba(palette.input))
                        .text_size(px(12.0))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.config.vision_allowed = !this.config.vision_allowed;
                                this.save_config();
                                cx.notify();
                            }),
                        )
                        .child(format!(
                            "Vision: {}",
                            if self.config.vision_allowed {
                                "Allowed"
                            } else {
                                "Fallback Only"
                            }
                        )),
                );

            root = root.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(rgba(palette.border))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgba(palette.muted_text))
                            .child("Theme"),
                    )
                    .child(theme_row)
                    .child(controls_row)
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgba(palette.muted_text))
                            .child("Harness / Provider"),
                    )
                    .child(harness_row)
                    .child(toggles_row),
            );
        } else if self.panel == ActivePanel::OpenUi
            && let Some(card) = &self.openui_card
        {
            root = root.child(
                div()
                    .px_4()
                    .pb_3()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgba(palette.border))
                    .child(render_openui_node(card, palette)),
            );
        }

        root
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
        title: "Aurelion Status · Vision-Free Semantic Core".into(),
        children: vec![
            OpenUiNode::Table {
                columns: vec!["Subsystem".into(), "Active Setting".into(), "State".into()],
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
                title: "Native OpenUI Renderer Active".into(),
                detail: "Interactive cards, tables, forms, and confirmations render natively in gpui-fast.".into(),
                confirm_label: "Run /swarm".into(),
                destructive: false,
            },
        ],
    }
}

fn swarm_overview_card(prompt: &str) -> OpenUiNode {
    let task = if prompt.trim().is_empty() {
        "Idle — ready to dispatch parallel teammates".to_string()
    } else {
        format!("Task: {prompt}")
    };
    OpenUiNode::Card {
        title: "Swarm Mission Control".into(),
        children: vec![
            OpenUiNode::Text { text: task },
            OpenUiNode::Table {
                columns: vec!["Teammate".into(), "Role".into(), "Default Space".into()],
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
                "4 vCPU · 4096 MiB · Preset".into(),
            ],
            vec![
                "linux-box".into(),
                "Linux".into(),
                "2 vCPU · 2048 MiB · Preset".into(),
            ],
            vec![
                "win-agent".into(),
                "Windows".into(),
                "4 vCPU · 8192 MiB · Preset".into(),
            ],
        ],
    };
    let _ = GuestOs::Omarchy;
    OpenUiNode::Card {
        title: "Isolated Local VM Spaces (Optional Runtime)".into(),
        children: vec![OpenUiNode::Table {
            columns: vec!["Name".into(), "Guest OS".into(), "Resources".into()],
            rows,
        }],
    }
}

fn cloud_overview_card() -> OpenUiNode {
    OpenUiNode::Card {
        title: "Cloud Spaces · InstaBox Free Tier & BYO SSH/Tailscale".into(),
        children: vec![OpenUiNode::Table {
            columns: vec!["Provider".into(), "Spec".into(), "Connection".into()],
            rows: vec![
                vec![
                    "InstaBox ($0/mo)".into(),
                    "4 vCPU · 8 GiB RAM · 20 GiB".into(),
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (initial_panel, initial_draft, initial_height) = match args.first().map(String::as_str) {
        Some("--settings") => (ActivePanel::Settings, String::new(), 316.0),
        Some("--openui") => (ActivePanel::OpenUi, String::new(), 296.0),
        Some("--autocomplete") => (ActivePanel::None, "/s".into(), 270.0),
        _ => (ActivePanel::None, String::new(), 72.0),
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
        let bounds = Bounds::centered(None, size(px(720.0), px(initial_height)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Blurred,
                ..Default::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| AurelionPill::new(cx, initial_panel, initial_draft.clone()));
                let focus = view.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
                view
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
