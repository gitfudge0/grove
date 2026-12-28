//! Typed targets shared by the trusted comment sidebar and transcript receipts.
use super::*;
use gpui::{relative, Div};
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

impl Area {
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
