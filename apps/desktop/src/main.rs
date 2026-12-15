use std::borrow::Cow;

use aurelion_ui_model::{ControlMode, ExecutionSpace, PillState};
use gpui::{
    App, Bounds, Context, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, div, prelude::*, px, rgb, rgba, size,
};
use gpui_platform::application;

struct AurelionPill {
    state: PillState,
}

impl Render for AurelionPill {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let space = match self.state.space {
            ExecutionSpace::Local => "Local",
            ExecutionSpace::LocalVm => "VM",
            ExecutionSpace::Cloud => "Cloud",
        };
        let mode = match self.state.mode {
            ControlMode::Live => "Live",
            ControlMode::Ghost => "Ghost",
        };

        div()
            .flex()
            .items_center()
            .gap_3()
            .w_full()
            .h_full()
            .px_4()
            .bg(rgba(0x121316e8))
            .border_1()
            .border_color(rgba(0xffffff18))
            .rounded(px(self.state.appearance.radius))
            .text_color(rgb(0xf7f7f8))
            .text_size(px(14.0))
            .font_family("Roboto")
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .child(div().size_2().rounded_full().bg(rgba(0x56c596ff)))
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
                    .bg(rgba(0xffffff0b))
                    .text_color(rgb(0xa7a8ac))
                    .child("Speak or type…"),
            )
            .child(
                div()
                    .size_10()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(rgba(0xffffff16))
                    .child("●"),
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
            .expect("load bundled Inter font");
        let bounds = Bounds::centered(None, size(px(700.0), px(72.0)), cx);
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
            |_, cx| {
                cx.new(|_| AurelionPill {
                    state: PillState::default(),
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
