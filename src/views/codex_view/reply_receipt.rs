//! Present local reference envelopes without interpreting quoted text as Markdown.
use super::{action_key, c, codex, feedback_receipt, measured_slot::MessageFrame, rpx, CodexView};
use crate::views::{inline_html::Area, tokens::*};
use gpui::{div, prelude::*, Context, Div};
use markdown::mdast::Node;
use std::collections::HashSet;

pub(super) struct SourceTable(Vec<Vec<String>>);

fn tables(source: &str) -> Vec<SourceTable> {
    fn visit(node: &Node, out: &mut Vec<SourceTable>) {
        if let Node::Table(table) = node {
            let rows = table
                .children
                .iter()
                .filter_map(Node::children)
                .map(|row| row.iter().map(ToString::to_string).collect())
                .collect();
            out.push(SourceTable(rows));
        } else if let Some(children) = node.children() {
            for child in children {
                visit(child, out);
            }
        }
    }
    let mut out = Vec::new();
    if source.contains('|') {
        if let Ok(root) = markdown::to_mdast(source, &markdown::ParseOptions::gfm()) {
            visit(&root, &mut out);
        }
    }
    out
}

struct Cell<'a> {
    table: &'a SourceTable,
    row: usize,
    column: usize,
}

// Older drafts store the quote and message ID but no coordinates. Never guess
// a cell for a repeated excerpt or a passage spanning several owners.
fn source_cell<'a>(
    frame: &'a MessageFrame,
    passage: &codex::ReferenceDraft,
    index: usize,
) -> Option<Cell<'a>> {
    let [source] = passage.sources.as_slice() else {
        return None;
    };
    if passage.thread_id != frame.state.saved.thread_id
        || passage.text.trim().is_empty()
        || passage.text.contains(['\n', '\t'])
    {
        return None;
    }
    let &at = frame.prepared.id_index.get(&source.message_id)?;
    if at >= index {
        return None;
    }
    let item = &frame.prepared.item_data[at];
    if !matches!(
        item.source["type"].as_str(),
        Some("agentMessage" | "userMessage")
    ) {
        return None;
    }
    let mut found = None;
    for table in item.reply_tables.get_or_init(|| tables(&item.text)) {
        for (row, cells) in table.0.iter().enumerate() {
            for (column, value) in cells.iter().enumerate() {
                if value.contains(&passage.text) {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(Cell { table, row, column });
                }
            }
        }
    }
    found
}

impl Cell<'_> {
    fn label(&self) -> String {
        let header = self.table.0[0]
            .get(self.column)
            .filter(|v| !v.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("Column {}", self.column + 1));
        if self.row == 0 {
            format!("Header · {header}")
        } else {
            format!("Row {} · {header}", self.row)
        }
    }
    fn map(&self) -> Div {
        // A bounded schematic, independent of wrapping, zoom or horizontal scroll.
        const WIDTH: f32 = 100.;
        const HEIGHT: f32 = 52.;
        let rows = self.table.0.len().min(6);
        let cols = self.table.0[0].len().max(self.column + 1).min(6);
        let offset = |n: usize, len: usize, total: usize| {
            n.saturating_sub(len / 2).min(total.saturating_sub(len))
        };
        let y = offset(self.row, rows, self.table.0.len());
        let x = offset(self.column, cols, self.table.0[0].len());
        let mut boxes = Vec::new();
        for r in 0..rows {
            for col in 0..cols {
                boxes.push([(col * 100 + 12) as i32, (r * 100 + 32) as i32, 76, 22]);
            }
        }
        Area {
            viewport: [(cols * 100) as u32, (rows * 100) as u32],
            selection: [
                ((self.column - x) * 100) as u32,
                ((self.row - y) * 100) as u32,
                100,
                100,
            ],
            boxes,
        }
        .thumbnail_at(WIDTH, HEIGHT)
    }
}

impl CodexView {
    // Each answer has a separate native text layout, but all belong to the same
    // transcript item. Keep the selection eligible for Copy and another Reply.
    fn receipt_answer(
        &mut self,
        owner_key: &str,
        position: usize,
        text: &str,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> super::TextView {
        let owner =
            window.use_keyed_state(format!("receipt-{owner_key}-{position}"), cx, |_, cx| {
                super::TextViewState::markdown(text, cx)
            });
        owner.update(cx, |state, cx| state.set_text(text, cx));
        self.receipt_owners
            .insert(owner.entity_id(), owner_key.to_owned());
        super::TextView::new(&owner)
            .style(super::markdown_style(window))
            .selectable(true)
    }

    pub(super) fn render_reply_receipt(
        &mut self,
        frame: &MessageFrame,
        index: usize,
        id: &str,
        (draft, shared): (&codex::ReferenceDraft, &str),
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let owner_key = format!(
            "{}:{}",
            frame.state.saved.thread_id.as_deref().unwrap_or(""),
            id
        );
        let count = 1 + draft.additional.len();
        let messages = draft
            .passages()
            .flat_map(|p| &p.sources)
            .map(|s| &s.message_id)
            .collect::<HashSet<_>>()
            .len();
        let provider = frame.state.saved.provider.label();
        let mut roles = vec![];
        for source in draft.passages().flat_map(|p| &p.sources) {
            let role = match source.role.as_str() {
                "Assistant" | "assistant" => provider,
                "User" | "user" => "yourself",
                _ => "command output",
            };
            if !roles.contains(&role) {
                roles.push(role);
            }
        }
        let title = format!(
            "{} to {}",
            if count == 1 { "Reply" } else { "Replies" },
            roles.join(" and ")
        );
        let meta = format!(
            "{count} passage{} from {messages} message{}",
            if count == 1 { "" } else { "s" },
            if messages == 1 { "" } else { "s" }
        );
        let key = format!("reply-details-{id}");
        let open = self.expanded.contains(&key);
        let mut list = feedback_receipt::receipt_list();
        let mut details = div()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_LG))
            .debug_selector(move || format!("reply-passages-{index}"));
        for (i, passage) in draft.passages().enumerate() {
            let cell = source_cell(frame, passage, index);
            let quoted = passage.reply.is_empty();
            let context = if quoted {
                "Selected text".into()
            } else {
                passage
                    .text
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let mut body = div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_SM))
                .child(
                    div()
                        .debug_selector(move || format!("reply-excerpt-{index}-{i}"))
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .truncate()
                        .child(context),
                )
                .child(
                    div()
                        .debug_selector(move || format!("reply-answer-{index}-{i}"))
                        .text_size(rpx(TEXT_TITLE))
                        .child(if quoted {
                            passage.text.clone().into_any_element()
                        } else {
                            self.receipt_answer(&owner_key, i, &passage.reply, window, cx)
                                .into_any_element()
                        }),
                );
            let preview = if let Some(cell) = &cell {
                let target = format!("reply-cell-{id}-{i}");
                let shown = self.expanded.contains(&target);
                if shown {
                    body = body.child(
                        div()
                            .debug_selector(move || format!("reply-source-{index}-{i}"))
                            .pt(rpx(SPACE_SM))
                            .border_t_1()
                            .border_color(c::BORDER())
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG_DIM())
                            .child(cell.label())
                            .child(
                                div()
                                    .text_color(c::FG())
                                    .child(cell.table.0[cell.row][cell.column].clone()),
                            ),
                    );
                }
                let keyboard = target.clone();
                Some(
                    div()
                        .id(format!("reply-map-{index}-{i}"))
                        .debug_selector(move || format!("reply-map-{index}-{i}"))
                        .tab_index(0)
                        .aria_label(format!("Show source cell for passage {}", i + 1))
                        .aria_expanded(shown)
                        .cursor_pointer()
                        .rounded(rpx(RADIUS_CONTROL))
                        .border_1()
                        .border_color(if shown { c::BORDER_STRONG() } else { c::BG() })
                        .hover(|s| s.border_color(c::BORDER_STRONG()))
                        .focus_visible(|s| s.border_color(c::FG()))
                        .child(cell.map())
                        .on_key_down(cx.listener(move |this, e, _, cx| {
                            if action_key(e) {
                                this.toggle_expansion(&keyboard, cx);
                                cx.stop_propagation();
                            }
                        }))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.toggle_expansion(&target, cx)),
                        )
                        .into_any_element(),
                )
            } else {
                None
            };
            list = list.child(feedback_receipt::numbered_row(
                i,
                (i + 1) as u32,
                body,
                preview,
            ));
            if open {
                let label = cell.map_or_else(|| "Selected text".into(), |cell| cell.label());
                details = details.child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(format!("{} · {label}", i + 1))
                        .child(
                            div()
                                .text_size(rpx(TEXT_BODY))
                                .text_color(c::FG())
                                .child(passage.text.clone()),
                        ),
                );
            }
        }
        feedback_receipt::receipt_header("reply", title, meta)
            .debug_selector(move || format!("reply-receipt-{index}"))
            .child(list)
            .when(!shared.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(rpx(TEXT_TITLE))
                        .child(self.receipt_answer(&owner_key, count, shared, window, cx)),
                )
            })
            .child(feedback_receipt::disclosure(
                "reply",
                index,
                key,
                "Passage details",
                open,
                cx,
            ))
            .when(open, |d| d.child(details))
    }
}
