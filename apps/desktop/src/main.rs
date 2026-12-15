use std::borrow::Cow;

use aurelion_core::{Command, CommandKind};
use aurelion_ui_model::{
    AppearanceHistory, ControlMode, ExecutionSpace, PillState, ThemeKind, suggest_for_draft,
};
use gpui::{
    App, Bounds, Context, FocusHandle, Focusable, KeyDownEvent, MouseButton, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, prelude::*, px, rgba,
    size,
};
use gpui_platform::application;

struct AurelionPill {
    state: PillState,
    history: AppearanceHistory,
    focus: FocusHandle,
    status: String,
    theme_index: usize,
}

impl AurelionPill {
    fn new(cx: &mut Context<Self>) -> Self {
        let state = PillState::default();
        let history = AppearanceHistory::new(state.appearance.clone());
        Self {
            state,
            history,
            focus: cx.focus_handle(),
            status: "Speak or type… (/ @ #)".into(),
            theme_index: 0,
        }
    }

    fn cycle_space(&mut self, cx: &mut Context<Self>) {
        self.state.space = match self.state.space {
            ExecutionSpace::Local => ExecutionSpace::LocalVm,
            ExecutionSpace::LocalVm => ExecutionSpace::Cloud,
            ExecutionSpace::Cloud => ExecutionSpace::Local,
        };
        cx.notify();
    }

    fn toggle_mode(&mut self, cx: &mut Context<Self>) {
        self.state.mode = match self.state.mode {
            ControlMode::Live => ControlMode::Ghost,
            ControlMode::Ghost => ControlMode::Live,
        };
        cx.notify();
    }

    fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        self.theme_index = (self.theme_index + 1) % ThemeKind::ALL.len();
        let mut next = self.state.appearance.clone();
        next.theme = ThemeKind::ALL[self.theme_index];
        if self.history.apply(next).is_ok() {
            self.state.appearance = self.history.current().clone();
            self.status = format!("Theme: {}", self.state.appearance.theme.label());
        }
        cx.notify();
    }

    fn apply_suggestion(&mut self, insert: &str, cx: &mut Context<Self>) {
        let mut parts: Vec<&str> = self.state.draft.split_whitespace().collect();
        if parts.is_empty() {
            self.state.draft = format!("{insert} ");
        } else {
            *parts.last_mut().unwrap() = insert;
            self.state.draft = format!("{} ", parts.join(" "));
        }
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "backspace" => {
                self.state.draft.pop();
            }
            "escape" => {
                self.state.draft.clear();
                self.state.busy = false;
                self.state.listening = false;
                self.status = "Stopped".into();
            }
            "enter" => self.submit(),
            "tab" => {
                let suggestions = suggest_for_draft(&self.state.draft, 1);
                if let Some(first) = suggestions.first() {
                    self.apply_suggestion(&first.insert, cx);
                    return;
                }
                self.cycle_theme(cx);
                return;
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
        cx.notify();
    }

    fn submit(&mut self) {
        let input = std::mem::take(&mut self.state.draft);
        match Command::parse(&input) {
            Ok(command) => {
                match command.kind {
                    Some(CommandKind::Ghost) => self.state.mode = ControlMode::Ghost,
                    Some(CommandKind::Live) => self.state.mode = ControlMode::Live,
                    Some(CommandKind::Vm) => self.state.space = ExecutionSpace::LocalVm,
                    Some(CommandKind::Cloud) => self.state.space = ExecutionSpace::Cloud,
                    Some(CommandKind::Stop) => {
                        self.state.busy = false;
                        self.state.listening = false;
                    }
                    Some(CommandKind::Undo) => {
                        if self.history.undo() {
                            self.state.appearance = self.history.current().clone();
                        }
                    }
                    Some(CommandKind::Ui) => {
                        self.theme_index = (self.theme_index + 1) % ThemeKind::ALL.len();
                        let mut next = self.state.appearance.clone();
                        next.theme = ThemeKind::ALL[self.theme_index];
                        if self.history.apply(next).is_ok() {
                            self.state.appearance = self.history.current().clone();
                        }
                    }
                    _ => {}
                }
                self.status = match command.kind {
                    Some(kind) => format!("Parsed /{kind:?}"),
                    None => format!("Prompt: {}", command.prompt),
                };
            }
            Err(error) => {
                self.status = error.to_string();
            }
        }
    }
}

impl Focusable for AurelionPill {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for AurelionPill {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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

        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::handle_key))
            .flex()
            .items_center()
            .gap_3()
            .w_full()
            .h_full()
            .px_4()
            .bg(rgba(surface))
            .border_1()
            .border_color(rgba(palette.border))
            .rounded(px(self.state.appearance.radius))
            .text_color(rgba(palette.text))
            .text_size(px(14.0))
            .font_family("Roboto")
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
                    .id("mode-button")
                    .cursor_pointer()
                    .size_10()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(rgba(palette.input))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.toggle_mode(cx)),
                    )
                    .child(if self.state.listening { "■" } else { "●" }),
            )
    }
}

fn main() {
    application().run(|cx: &mut App| {
        cx.text_system()
            .add_fonts(
                [Cow::Borrowed(
                    include_bytes!("../assets/Roboto-Regular.ttf").as_slice(),
                )]
                .into(),
            )
            .expect("load bundled font");
        let bounds = Bounds::centered(None, size(px(720.0), px(72.0)), cx);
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
            |window, cx| {
                let view = cx.new(AurelionPill::new);
                let focus = view.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
                view
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
