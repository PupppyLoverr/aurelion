use aurelion_integrations::OpenUiNode;
use aurelion_ui_model::ThemePalette;
use gpui::{AnyElement, FontWeight, div, prelude::*, px, rgba};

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

/// Renders a validated `OpenUiNode` tree natively into `gpui-fast` elements
/// with Linear/Apple editorial restraint: hairline dividers, zero nested-box clutter.
pub fn render_openui_node(node: &OpenUiNode, palette: ThemePalette) -> AnyElement {
    match node {
        OpenUiNode::Text { text } => div()
            .text_size(px(14.0))
            .line_height(px(21.0))
            .text_color(rgba(palette.text))
            .child(text.clone())
            .into_any_element(),

        OpenUiNode::Card { title, children } => {
            let mut card = div().flex().flex_col().gap(px(12.0));
            if !title.is_empty() {
                card = card.child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(palette.muted_text))
                        .child(title.clone()),
                );
            }
            for child in children {
                card = card.child(render_openui_node(child, palette));
            }
            card.into_any_element()
        }

        OpenUiNode::Table { columns, rows } => {
            let mut table = div().flex().flex_col();

            let mut header = div()
                .flex()
                .gap_4()
                .pb(px(8.0))
                .border_b_1()
                .border_color(rgba(palette.border));
            for col in columns {
                header = header.child(
                    div()
                        .flex_1()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(palette.muted_text))
                        .child(col.clone()),
                );
            }
            table = table.child(header);

            let row_count = rows.len();
            for (idx, row) in rows.iter().enumerate() {
                let mut row_el = div().flex().gap_4().py(px(8.0));
                if idx + 1 < row_count {
                    row_el = row_el.border_b_1().border_color(rgba(palette.border));
                }
                for (c_idx, cell) in row.iter().enumerate() {
                    row_el = row_el.child(
                        div()
                            .flex_1()
                            .text_size(px(13.0))
                            .font_weight(if c_idx == 0 {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgba(if c_idx == 0 {
                                palette.muted_text
                            } else {
                                palette.text
                            }))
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
                .gap_4()
                .pt(px(12.0))
                .border_t_1()
                .border_color(rgba(palette.border))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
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
                        .flex_shrink_0()
                        .px(px(14.0))
                        .py(px(7.0))
                        .rounded_full()
                        .bg(rgba(button_bg))
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(contrast_on(button_bg)))
                        .child(confirm_label.clone()),
                )
                .into_any_element()
        }

        OpenUiNode::Form {
            fields,
            submit_label,
            ..
        } => {
            let mut form = div().flex().flex_col().gap(px(8.0));
            for field in fields {
                form = form.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .py(px(6.0))
                        .border_b_1()
                        .border_color(rgba(palette.border))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(rgba(palette.muted_text))
                                .child(field.label.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(rgba(palette.text))
                                .child(field.value.clone().unwrap_or_else(|| "—".into())),
                        ),
                );
            }
            form.child(
                div()
                    .self_end()
                    .mt_1()
                    .px(px(14.0))
                    .py(px(7.0))
                    .rounded_full()
                    .bg(rgba(palette.accent))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(contrast_on(palette.accent)))
                    .child(submit_label.clone()),
            )
            .into_any_element()
        }
    }
}
