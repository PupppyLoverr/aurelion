use aurelion_integrations::OpenUiNode;
use aurelion_ui_model::ThemePalette;
use gpui::{AnyElement, div, prelude::*, px, rgba};

/// Renders a validated `OpenUiNode` tree natively into `gpui-fast` elements
/// with strict minimalist restraint (no gradients, no decorative clutter).
pub fn render_openui_node(node: &OpenUiNode, palette: ThemePalette) -> AnyElement {
    match node {
        OpenUiNode::Text { text } => div()
            .text_size(px(13.0))
            .text_color(rgba(palette.text))
            .child(text.clone())
            .into_any_element(),

        OpenUiNode::Card { title, children } => {
            let mut card = div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_lg()
                .bg(rgba(palette.input))
                .border_1()
                .border_color(rgba(palette.border))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgba(palette.text))
                        .child(title.clone()),
                );
            for child in children {
                card = card.child(render_openui_node(child, palette));
            }
            card.into_any_element()
        }

        OpenUiNode::Table { columns, rows } => {
            let mut table = div()
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(rgba(palette.border));

            let mut header = div()
                .flex()
                .gap_3()
                .pb_1()
                .border_b_1()
                .border_color(rgba(palette.border));
            for col in columns {
                header = header.child(
                    div()
                        .flex_1()
                        .text_size(px(12.0))
                        .text_color(rgba(palette.muted_text))
                        .child(col.clone()),
                );
            }
            table = table.child(header);

            for row in rows {
                let mut row_el = div().flex().gap_3().py_1();
                for cell in row {
                    row_el = row_el.child(
                        div()
                            .flex_1()
                            .text_size(px(12.0))
                            .text_color(rgba(palette.text))
                            .child(cell.clone()),
                    );
                }
                table = table.child(row_el);
            }
            table.into_any_element()
        }

        OpenUiNode::Confirm {
            title,
            detail,
            confirm_label,
            destructive,
            ..
        } => {
            let button_bg = if *destructive {
                0xd94848ff
            } else {
                palette.accent
            };
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(rgba(palette.border))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(rgba(palette.text))
                                .child(title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(rgba(palette.muted_text))
                                .child(detail.clone()),
                        ),
                )
                .child(
                    div()
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(rgba(button_bg))
                        .text_size(px(12.0))
                        .text_color(rgba(0x0b0d10ff))
                        .child(confirm_label.clone()),
                )
                .into_any_element()
        }

        OpenUiNode::Form {
            fields,
            submit_label,
            ..
        } => {
            let mut form = div().flex().flex_col().gap_2();
            for field in fields {
                form = form.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(rgba(palette.border))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(rgba(palette.muted_text))
                                .child(field.label.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(rgba(palette.text))
                                .child(field.value.clone().unwrap_or_else(|| "—".into())),
                        ),
                );
            }
            form.child(
                div()
                    .self_end()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .bg(rgba(palette.accent))
                    .text_size(px(12.0))
                    .text_color(rgba(0x0b0d10ff))
                    .child(submit_label.clone()),
            )
            .into_any_element()
        }
    }
}
