//! The typed review is both the visible confirmation and the source of the session message.
use super::*;
use gpui::{relative, Div, Focusable, FontWeight};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Component,
    Text,
    Area,
    Whole,
}

#[derive(Deserialize)]
pub(super) struct Group {
    no: u32,
    kind: Kind,
    label: String,
    section: String,
    target: String,
    area: Option<Area>,
    notes: Vec<String>,
}

#[derive(Deserialize, Clone)]
pub(in crate::views) struct Area {
    pub(in crate::views) viewport: [u32; 2],
    pub(in crate::views) selection: [u32; 4],
    pub(in crate::views) boxes: Vec<[i32; 4]>,
}

// Keep the editor's layout hints on the reviewing computer. Older receipts
// and other devices can draw the exact selection from the viewport alone.
#[derive(Default)]
struct Layouts(std::collections::VecDeque<(String, u32, Area)>);
impl gpui::Global for Layouts {}

pub(super) fn remember_layouts(revision: &str, groups: &[Group], cx: &mut App) {
    for group in groups {
        if let Some(area) = &group.area {
            area.remember(revision, group.no, cx);
        }
    }
}
impl Area {
    pub(in crate::views) fn remember(&self, revision: &str, number: u32, cx: &mut App) {
        let cache = &mut cx.default_global::<Layouts>().0;
        cache.push_front((revision.to_owned(), number, self.clone()));
        cache.truncate(256);
    }
    pub(in crate::views) fn for_receipt<'a>(
        &'a self,
        revision: &str,
        number: u32,
        cx: &'a App,
    ) -> &'a Area {
        cx.try_global::<Layouts>()
            .and_then(|cache| {
                cache.0.iter().find(|(id, n, a)| {
                    id == revision
                        && *n == number
                        && a.viewport == self.viewport
                        && a.selection == self.selection
                })
            })
            .map_or(self, |(_, _, a)| a)
    }
}

pub(super) fn decode(text: &str) -> Option<Vec<Group>> {
    let groups: Vec<Group> = serde_json::from_str(text).ok()?;
    if groups.is_empty() {
        return None;
    }
    for g in &groups {
        if g.notes.is_empty()
            || g.notes.iter().any(|s| s.trim().is_empty())
            || matches!(g.kind, Kind::Area) != g.area.is_some()
        {
            return None;
        }
        if let Some(area) = &g.area {
            let [w, h] = area.viewport;
            let [x, y, width, height] = area.selection;
            if area.boxes.len() > 36
                || width == 0
                || height == 0
                || x >= w
                || y >= h
                || width > w
                || height > h
            {
                return None;
            }
        }
    }
    Some(groups)
}

impl Group {
    fn heading(&self) -> &'static str {
        match self.kind {
            Kind::Component => "Component",
            Kind::Text => "Selected text",
            Kind::Area => "Area",
            Kind::Whole => "Whole artifact",
        }
    }
}

fn count(groups: &[Group]) -> String {
    let n: usize = groups.iter().map(|g| g.notes.len()).sum();
    let t = groups.len();
    format!(
        "{n} comment{} on {t} target{}",
        if n == 1 { "" } else { "s" },
        if t == 1 { "" } else { "s" }
    )
}

pub(super) fn message(groups: &[Group]) -> String {
    use std::fmt::Write;
    let mut text = count(groups);
    for g in groups {
        let _ = write!(text, "\n\n{}. {} · {}", g.no, g.heading(), g.label);
        if !g.section.is_empty() {
            let _ = write!(text, "\nSection: {}", g.section);
        }
        if let Some(Area {
            viewport: [sw, sh],
            selection: [x, y, w, h],
            ..
        }) = &g.area
        {
            let _ = write!(
                text,
                "\nRegion at ({x}, {y}) · {w} × {h} px in {sw} × {sh} px"
            );
        }
        if !g.target.is_empty() {
            let _ = write!(text, "\nTarget: {}", g.target);
        }
        for note in &g.notes {
            let _ = write!(text, "\n• {}", note.replace('\n', "\n  "));
        }
    }
    text
}

const MAP_WIDTH: f32 = 146.;
const MAP_HEIGHT: f32 = 104.;
const SEND_WIDTH: f32 = 132.;
const REVIEW_WIDTH: f32 = 756.;

impl Area {
    // Match the editor's SVG viewport. Clip boxes crossing the screen edge.
    fn thumbnail(&self) -> Div {
        self.thumbnail_at(MAP_WIDTH, MAP_HEIGHT)
    }
    pub(in crate::views) fn thumbnail_at(&self, max_width: f32, max_height: f32) -> Div {
        let [sw, sh] = self.viewport.map(|x| x as f32);
        let scale = (max_width / sw).min(max_height / sh);
        let rect = |[x, y, w, h]: [f32; 4]| {
            let left = (x / sw).clamp(0., 1.);
            let top = (y / sh).clamp(0., 1.);
            div()
                .absolute()
                .left(relative(left))
                .top(relative(top))
                .w(relative(((x + w) / sw - left).clamp(0., 1. - left)))
                .h(relative(((y + h) / sh - top).clamp(0., 1. - top)))
        };
        div()
            .relative()
            .flex_shrink_0()
            .w(rpx(sw * scale))
            .h(rpx(sh * scale))
            .bg(c::BG_RAIL())
            .rounded(rpx(RADIUS_CONTROL))
            .border_1()
            .border_color(c::BORDER())
            .overflow_hidden()
            .children(self.boxes.iter().map(|b| {
                rect(b.map(|v| v as f32))
                    .bg(c::FG_MUTE().opacity(0.32))
                    .rounded(rpx(RADIUS_CONTROL))
            }))
            .child(
                rect(self.selection.map(|v| v as f32))
                    .border_2()
                    .border_color(c::BLUE())
                    .bg(c::BLUE().opacity(0.23)),
            )
    }
}

impl Group {
    fn row(&self, details: bool) -> Div {
        let badge = div()
            .flex()
            .items_center()
            .justify_center()
            .size(rpx(CONTROL_H))
            .flex_shrink_0()
            .rounded(rpx(RADIUS_FULL))
            .bg(c::BG_HL())
            .border_1()
            .border_color(c::BORDER())
            .text_color(c::FG())
            .text_size(rpx(TEXT_SMALL))
            .font_weight(FontWeight::SEMIBOLD)
            .child(self.no.to_string());
        let mut body = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_LG))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_LG))
                    .h(rpx(CONTROL_H))
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(rpx(TEXT_BODY))
                            .child(self.heading()),
                    )
                    .when(!self.section.is_empty(), |row| {
                        row.child(
                            div()
                                .truncate()
                                .text_size(rpx(TEXT_SMALL))
                                .text_color(c::FG_DIM())
                                .child(self.section.clone()),
                        )
                    }),
            );
        if let Some(a) = &self.area {
            let [x, y, w, h] = a.selection;
            let [sw, sh] = a.viewport;
            body = body.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(rpx(SPACE_2XL))
                    .child(a.thumbnail())
                    .child(
                        div()
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG_DIM())
                            .child(div().child(format!("{w} × {h} px")))
                            .child(div().child(format!("In {sw} × {sh} viewport")))
                            .when(details, |d| d.child(format!("At ({x}, {y})"))),
                    ),
            );
        } else if !matches!(self.kind, Kind::Whole) {
            body = body.child(
                div()
                    .border_l_2()
                    .border_color(c::SEL_RING())
                    .pl(rpx(SPACE_LG))
                    .text_color(c::FG_DIM())
                    .text_size(rpx(TEXT_BODY))
                    .child(self.label.clone()),
            );
        }
        if details && !self.target.is_empty() {
            body = body.child(
                div()
                    .text_color(c::FG_DIM())
                    .text_size(rpx(TEXT_MICRO))
                    .child(self.target.clone()),
            );
        }
        body = body.children(self.notes.iter().map(|note| {
            div()
                .rounded(rpx(RADIUS_GROUP))
                .bg(c::BG_RAIL())
                .px(rpx(SPACE_2XL))
                .py(rpx(SPACE_LG))
                .text_size(rpx(TEXT_BODY))
                .child(note.clone())
        }));
        div()
            .flex()
            .items_start()
            .gap(rpx(SPACE_2XL))
            .mt(rpx(SPACE_2XL))
            .p(rpx(SPACE_2XL))
            .rounded(rpx(RADIUS_PANEL))
            .border_1()
            .border_color(c::BORDER())
            .child(badge)
            .child(body)
    }
}
impl HtmlArtifact {
    fn return_to_comments(&mut self, cx: &mut Context<Self>) {
        if self.report_sending {
            return;
        }
        if let Some(input) = self.report_input.take() {
            self.annotations.overall = input.read(cx).value().to_string();
        }
        self.annotations.reviewing = false;
        self.workflow_status.clear();
        self.annotation_script("window.__groveAnnotations?.resume?.()");
        cx.notify();
    }

    // Keep the only submit action outside the untrusted web view. The user
    // reviews the same frozen text that will be dispatched by this window.
    pub(super) fn annotation_review(
        &self,
        input: &gpui::Entity<gpui_component::input::InputState>,
        title: String,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        use crate::views::components::{form_action, project_field_well};
        let sending = self.report_sending && !self.report_sent && self.workflow_status.is_empty();
        let (label, icon) = if self.report_sent {
            ("Sent", "icons/check.svg")
        } else if sending {
            ("Sending…", "icons/arrow-up.svg")
        } else {
            ("Send to session", "icons/arrow-up.svg")
        };
        let groups = &self.annotations.groups;
        let details = self.annotations.details;
        let rows = groups.iter().map(|group| group.row(details));
        let sent = &self.annotations.sent;
        let show_sent = self.annotations.show_sent;
        let history = div()
            .mt(rpx(SPACE_3XL))
            .pt(rpx(SPACE_LG))
            .border_t_1()
            .border_color(c::BORDER())
            .child(
                crate::views::components::dense_disclosure_action(
                    "review-sent",
                    format!("Previously sent ({})", sent.len()),
                    window,
                    cx,
                )
                .icon(gpui_component::Icon::default().path(if show_sent {
                    "icons/chev-down.svg"
                } else {
                    "icons/chev-right.svg"
                }))
                .debug_selector(|| "review-sent".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.annotations.show_sent = !this.annotations.show_sent;
                    cx.notify();
                })),
            )
            .when(show_sent, |list| {
                list.children(sent.iter().map(|(target, note)| {
                    div()
                        .py(rpx(SPACE_LG))
                        .px(rpx(SPACE_2XL))
                        .child(
                            div()
                                .truncate()
                                .text_size(rpx(TEXT_SMALL))
                                .text_color(c::FG_DIM())
                                .child(target.clone()),
                        )
                        .child(div().text_size(rpx(TEXT_BODY)).child(note.clone()))
                }))
            });
        let summary = div()
            .flex()
            .items_center()
            .justify_between()
            .flex_wrap()
            .gap(rpx(SPACE_SM))
            .child(
                div()
                    .child(
                        div()
                            .text_size(rpx(TEXT_DISPLAY))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("New feedback"),
                    )
                    .child(
                        div()
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG_DIM())
                            .child(count(groups)),
                    ),
            )
            .child(
                crate::views::components::dense_disclosure_action(
                    "review-details",
                    "Target details",
                    window,
                    cx,
                )
                .icon(gpui_component::Icon::default().path(if details {
                    "icons/chev-down.svg"
                } else {
                    "icons/chev-right.svg"
                }))
                .debug_selector(|| "review-details".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.annotations.details = !this.annotations.details;
                    cx.notify();
                })),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(c::BG())
            .text_color(c::FG())
            .track_focus(&self.expanded_focus)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.return_to_comments(cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .flex_shrink_0()
                    .p(rpx(SPACE_LG))
                    .border_b_1()
                    .border_color(c::BORDER())
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_LG))
                    .px(rpx(SPACE_3XL))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(rpx(TEXT_TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Review feedback"),
                    )
                    .child(
                        div()
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG_DIM())
                            .truncate()
                            .child(title),
                    ),
            )
            .child(
                div()
                    .id("annotation-review")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .mx_auto()
                            .max_w(rpx(REVIEW_WIDTH))
                            .p(rpx(SPACE_20))
                            .when(!groups.is_empty(), |body| body.child(summary))
                            .when(groups.is_empty(), |body| {
                                body.child(self.annotations.batch.clone())
                            })
                            .children(rows)
                            .child(
                                project_field_well(
                                    input.focus_handle(cx).is_focused(window),
                                    false,
                                )
                                .mt(rpx(SPACE_3XL))
                                .h_auto()
                                .py(rpx(SPACE_SM))
                                .child(
                                    gpui_component::input::Input::new(input)
                                        .file_drop_overlay(
                                            crate::views::components::file_drop_overlay(),
                                        )
                                        .aria_label("Overall note")
                                        .disabled(self.report_sending)
                                        .appearance(false)
                                        .bordered(false)
                                        .focus_bordered(false)
                                        .p_0(),
                                ),
                            )
                            .when(!sent.is_empty(), |body| body.child(history)),
                    ),
            )
            .when(!self.workflow_status.is_empty(), |view| {
                view.child(
                    div()
                        .px(rpx(SPACE_3XL))
                        .py(rpx(SPACE_LG))
                        .text_color(if self.report_sending {
                            c::FG_DIM()
                        } else {
                            c::FORM_ERROR()
                        })
                        .text_size(rpx(TEXT_SMALL))
                        .child(self.workflow_status.clone()),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .justify_between()
                    .gap(rpx(SPACE_SM))
                    .p(rpx(SPACE_LG))
                    .border_t_1()
                    .border_color(c::BORDER())
                    .child(
                        form_action("review-back", "Back to comments", false, window, cx)
                            .icon(gpui_component::Icon::default().path("icons/arrow-left.svg"))
                            .debug_selector(|| "review-back".into())
                            .disabled(self.report_sending)
                            .on_click(cx.listener(|this, _, _, cx| this.return_to_comments(cx))),
                    )
                    .child(
                        form_action("report-send", label, true, window, cx)
                            .w(rpx(SEND_WIDTH))
                            .flex_shrink_0()
                            .icon(gpui_component::Icon::default().path(icon))
                            .debug_selector(|| "review-send".into())
                            .loading(sending)
                            .disabled(self.report_sending && !sending)
                            .on_click(cx.listener(|this, _, _, cx| this.submit_feedback(cx))),
                    ),
            )
    }
}
