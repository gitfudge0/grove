//! Presentation only. Preserve the provider payload for copy, edit and fork.
//! Unknown formats fall back to the ordinary user message.
use super::{action_key, c, rpx, CodexView};
use crate::views::{components, inline_html::Area, tokens::*};
use gpui::{div, prelude::*, Context, Div, FontWeight};

struct Target {
    number: u32,
    context: String,
    area: Option<Area>,
    notes: Vec<String>,
}
pub(super) struct Feedback<'a> {
    hash: &'a str,
    title: &'a str,
    revision: &'a str,
    count: &'a str,
    targets: Vec<Target>,
    overall: Option<&'a str>,
    details: Vec<String>,
}
fn region(line: &str) -> Option<Area> {
    let (origin, rest) = line.strip_prefix("Region at (")?.split_once(") · ")?;
    let (size, screen) = rest.split_once(" px in ")?;
    let pair = |s: &str, sep: &str| -> Option<[u32; 2]> {
        let (a, b) = s.split_once(sep)?;
        Some([a.parse().ok()?, b.parse().ok()?])
    };
    let [x, y] = pair(origin, ", ")?;
    let [w, h] = pair(size, " × ")?;
    let [sw, sh] = pair(screen.strip_suffix(" px")?, " × ")?;
    if x >= sw || y >= sh || w == 0 || h == 0 || w > sw || h > sh {
        return None;
    }
    Some(Area {
        selection: [x, y, w, h],
        viewport: [sw, sh],
        boxes: Vec::new(),
    })
}

pub(super) fn parse(text: &str) -> Option<Feedback<'_>> {
    let (head, body) = text
        .strip_prefix("Feedback on artifact ")
        .or_else(|| text.strip_prefix("Feedback on report "))?
        .split_once("):\n\n")?;
    let (title, hash) = head.rsplit_once(" (revision ")?;
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let (title, revision) = title
        .rsplit_once(" · Revision ")
        .filter(|(_, n)| n.parse::<u32>().is_ok())
        .unwrap_or((title, ""));
    let (groups, overall) = body
        .split_once("\n\nOverall note\n")
        .map_or((body, None), |(g, o)| (g, Some(o)));
    let mut blocks = groups.split("\n\n");
    let count = blocks.next()?;
    let mut targets = vec![];
    let mut details = vec![];
    for block in blocks {
        let (header, notes) = block.split_once("\n• ")?;
        let (number, header) = header.split_once(". ")?;
        let number = number.parse::<u32>().ok()?;
        let mut lines = header.lines();
        let (kind, label) = lines.next()?.split_once(" · ")?;
        let mut area = None;
        let mut heading = false;
        for line in lines {
            if line.starts_with("Region at ") {
                area = Some(region(line)?);
            } else if let Some(selector) = line.strip_prefix("Target: ") {
                let tag = selector.rsplit(" > ").next()?.split(':').next()?;
                heading = matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
            } else if !line.starts_with("Section: ") {
                return None;
            }
            details.push(format!("{number} · {line}"));
        }
        if (kind == "Area") != area.is_some() {
            return None;
        }
        let context = match kind {
            "Area" => {
                let [_, _, w, h] = area.as_ref()?.selection;
                format!("Selected area · {w} × {h} px")
            }
            "Whole artifact" => kind.to_owned(),
            "Component" if heading => format!("Heading · “{label}”"),
            "Component" | "Selected text" => format!("{kind} · {label}"),
            _ => return None,
        };
        let notes = notes
            .split("\n• ")
            .map(|s| s.replace("\n  ", "\n"))
            .collect::<Vec<_>>();
        targets.push(Target {
            number,
            context,
            area,
            notes,
        });
    }
    let n = targets.iter().map(|t| t.notes.len()).sum::<usize>();
    let t = targets.len();
    if t == 0
        || count
            != format!(
                "{n} comment{} on {t} target{}",
                if n == 1 { "" } else { "s" },
                if t == 1 { "" } else { "s" }
            )
    {
        return None;
    }
    details.push(format!("Revision · {hash}"));
    Some(Feedback {
        hash,
        title,
        revision,
        count,
        targets,
        overall,
        details,
    })
}

const PREVIEW_W: f32 = 100.;
const PREVIEW_H: f32 = 76.;
impl Feedback<'_> {
    fn content(&self, cx: &gpui::App) -> Div {
        let meta = if self.revision.is_empty() {
            self.count.to_owned()
        } else {
            format!("Revision {} · {}", self.revision, self.count)
        };
        let mut list = div()
            .w_full()
            .flex()
            .flex_col()
            .bg(c::BG())
            .border_1()
            .border_color(c::BORDER())
            .rounded(rpx(RADIUS_CONTROL))
            .px(rpx(SPACE_2XL));
        for (i, t) in self.targets.iter().enumerate() {
            let body = div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_SM))
                .child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(t.context.clone()),
                )
                .children(
                    t.notes
                        .iter()
                        .map(|note| div().text_size(rpx(TEXT_TITLE)).child(note.clone())),
                );
            list = list.child(
                div()
                    .flex()
                    .items_start()
                    .gap(rpx(SPACE_XL))
                    .py(rpx(SPACE_2XL))
                    .when(i > 0, |d| d.border_t_1().border_color(c::BORDER()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .size(rpx(SPACE_20))
                            .rounded(rpx(RADIUS_FULL))
                            .bg(c::BG_RAIL())
                            .border_1()
                            .border_color(c::BORDER())
                            .text_size(rpx(TEXT_MICRO))
                            .child(t.number.to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(rpx(SPACE_LG))
                            .child(body.min_w(rpx(PREVIEW_W)))
                            .children(t.area.as_ref().map(|area| {
                                area.for_receipt(self.hash, t.number, cx)
                                    .thumbnail_at(PREVIEW_W, PREVIEW_H)
                            })),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_2XL))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_XL))
                    .child(
                        div()
                            .bg(c::BG())
                            .p(rpx(SPACE_LG))
                            .border_1()
                            .border_color(c::BORDER())
                            .rounded(rpx(RADIUS_CONTROL))
                            .child(crate::icons::icon("file", ICON_MD, c::FG())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(rpx(TEXT_BRAND))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(self.title.to_owned()),
                            )
                            .child(
                                div()
                                    .text_size(rpx(TEXT_SMALL))
                                    .text_color(c::FG_DIM())
                                    .child(meta),
                            ),
                    ),
            )
            .child(list)
            .children(
                self.overall
                    .map(|note| div().text_size(rpx(TEXT_TITLE)).child(note.to_owned())),
            )
    }
    pub(super) fn render(
        &self,
        view: &CodexView,
        index: usize,
        id: &str,
        cx: &Context<CodexView>,
    ) -> Div {
        let key = format!("feedback-details-{id}");
        let open = view.expanded.contains(&key);
        let keyboard = key.clone();
        self.content(cx)
            .child(
                components::focusable_inline_disclosure(
                    ("feedback-details", index),
                    "Target details",
                )
                .debug_selector(move || format!("feedback-toggle-{index}"))
                .w_auto()
                .justify_start()
                .gap(rpx(SPACE_SM))
                .text_size(rpx(TEXT_SMALL))
                .aria_expanded(open)
                .focus_visible(|s| s.bg(c::BG_HOVER()))
                .child(crate::icons::icon(
                    if open { "chev-down" } else { "chev-right" },
                    ICON_SM,
                    c::FG_DIM(),
                ))
                .child("Target details")
                .on_key_down(cx.listener(move |this, event, _, cx| {
                    if action_key(event) {
                        this.toggle_expansion(&keyboard, cx);
                        cx.stop_propagation()
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_expansion(&key, cx))),
            )
            .when(open, |d| {
                d.child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .debug_selector(move || format!("feedback-targets-{index}"))
                        .child(self.details.join("\n")),
                )
            })
    }
}
pub(super) fn status() -> Div {
    div()
        .flex()
        .items_center()
        .gap(rpx(SPACE_SM))
        .text_size(rpx(TEXT_SMALL))
        .text_color(c::FG_DIM())
        .child(crate::icons::icon("check", ICON_SM, c::GREEN()))
        .child("Feedback sent")
}

#[cfg(test)]
pub(super) fn example() -> String {
    format!("Feedback on artifact A morning at low tide · Revision 2 (revision {}):\n\n2 comments on 2 targets\n\n1. Component · A morning at low tide\nTarget: header:nth-child(2) > h1:nth-child(2)\n• Shorten the title to “Low tide”.\n\n2. Area · Area · Artifact\nRegion at (270, 297) · 350 × 263 px in 1278 × 757 px\nTarget:  · scroll 0,0\n• Bring the opening paragraph closer to the subtitle.","a".repeat(64))
}

#[test]
fn feedback_receipt_preserves_context_and_rejects_invalid_messages() {
    let text = example()
        .replace("2 comments", "3 comments")
        .replace("• Shorten", "• First\n  second\n• Shorten")
        + "\n\nOverall note\nKeep the subtitle.";
    let parsed = parse(&text).unwrap();
    assert_eq!(parsed.revision, "2");
    assert_eq!(parsed.targets[0].notes[0], "First\nsecond");
    assert!(parsed.targets[0].context.starts_with("Heading"));
    assert_eq!(
        parsed.targets[1].area.as_ref().unwrap().selection,
        [270, 297, 350, 263]
    );
    assert_eq!(parsed.overall, Some("Keep the subtitle."));
    assert!(parse(&text.replace("1278", "0")).is_none());
    assert!(parse(&text.replace("3 comments", "4 comments")).is_none());
    assert!(parse("Feedback on artifact x").is_none());
}
