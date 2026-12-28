//! Inline working-tree review. Only the active file owns rendered rows and
//! input subscriptions. Other paths retain small, checkout-scoped bookmarks.
mod controls;
mod rows;
#[cfg(test)]
mod tests;

use crate::{
    theme as c,
    views::{
        components, rpx,
        sidebar::{session_history::history_match_ranges, Sidebar},
        tokens::*,
    },
};
use gpui::{
    div, prelude::*, px, AnyElement, Context, Entity, FocusHandle, Focusable, ListAlignment,
    ListOffset, ListState, Pixels, ScrollHandle, Window,
};
use gpui_component::input::{InputEvent, InputState};
use grove_core::diff::{Hunk, LineKind, Patch};
use std::{cell::Cell, collections::HashMap, ops::Range, rc::Rc};

#[derive(Default)]
pub(super) struct Reader {
    active: Option<Page>,
    focus_on_open: bool,
    places: HashMap<String, Bookmark>,
}

impl Reader {
    pub(super) fn focus_on_open(&mut self) {
        self.focus_on_open = true;
    }
}

#[derive(Default)]
struct Bookmark {
    top: ListOffset,
    x: Pixels,
    // The working tree's line number stays fixed when a preceding hunk
    // gets committed, unlike the hunk's ordinal and old-side coordinates.
    anchor: Option<(u32, usize)>,
    selected: Option<u32>,
    query: Option<String>,
    match_index: usize,
    line: Option<usize>,
}

struct Page {
    path: String,
    patch: Rc<Patch>,
    headers: Vec<usize>,
    count: usize,
    added: u32,
    removed: u32,
    index: usize,
    scroll: ListState,
    scrolled: Rc<Cell<bool>>,
    pan: ScrollHandle,
    width: Pixels,
    rem: Pixels,
    focus: FocusHandle,
    search: Option<Field>,
    jump: Option<Field>,
    line: Option<usize>,
    hits: Rc<Vec<Hit>>,
    hit: usize,
}

struct Field {
    input: Entity<InputState>,
    _subscription: gpui::Subscription,
}

struct Hit {
    row: usize,
    bytes: Range<usize>,
}

fn hunks(patch: &Patch) -> &[Hunk] {
    match patch {
        Patch::Text { hunks, .. } => hunks,
        _ => &[],
    }
}

fn hunk_at(headers: &[usize], row: usize) -> usize {
    headers.partition_point(|&i| i <= row).saturating_sub(1)
}

fn locate(hunks: &[Hunk], line: u32) -> Option<usize> {
    hunks.iter().position(|h| h.new_start == line)
}

impl Page {
    fn bookmark(&self, cx: &gpui::App) -> Bookmark {
        let top = self.scroll.logical_scroll_top();
        let index = hunk_at(&self.headers, top.item_ix);
        let hunks = hunks(&self.patch);
        Bookmark {
            top,
            x: self.pan.offset().x,
            anchor: hunks
                .get(index)
                .map(|h| (h.new_start, top.item_ix - self.headers[index])),
            selected: hunks.get(self.index).map(|h| h.new_start),
            query: self
                .search
                .as_ref()
                .map(|field| field.input.read(cx).value().to_string()),
            match_index: self.hit,
            line: self.line,
        }
    }

    fn new(
        path: &str,
        patch: Rc<Patch>,
        mut bookmark: Bookmark,
        window: &mut Window,
        cx: &mut Context<Sidebar>,
    ) -> Self {
        let hunks = hunks(&patch);
        let mut count = 0;
        let headers = hunks
            .iter()
            .map(|h| {
                let index = count;
                count += 1 + h.lines.len();
                index
            })
            .collect::<Vec<_>>();
        let (added, removed) = match patch.as_ref() {
            Patch::TooLarge { added, removed } => (*added, *removed),
            _ => hunks
                .iter()
                .flat_map(|h| &h.lines)
                .fold((0, 0), |(a, d), l| {
                    (
                        a + u32::from(l.kind == LineKind::Add),
                        d + u32::from(l.kind == LineKind::Del),
                    )
                }),
        };
        if let Some((anchor, offset)) = bookmark.anchor {
            if let Some(index) = locate(hunks, anchor) {
                bookmark.top.item_ix = headers[index] + offset.min(hunks[index].lines.len());
            }
        }
        bookmark.top.item_ix = bookmark.top.item_ix.min(count.saturating_sub(1));
        let index = bookmark
            .selected
            .and_then(|line| locate(hunks, line))
            .unwrap_or_else(|| hunk_at(&headers, bookmark.top.item_ix));
        // A width change clears GPUI’s height estimates. Keep one page
        // measured beyond the viewport so wheel and Page Down still move.
        let scroll = ListState::new(count, ListAlignment::Top, window.viewport_size().height)
            .with_uniform_item_height(rpx(DIFF_BODY_LINE_H).to_pixels(window.rem_size()));
        scroll.scroll_to(bookmark.top);
        let scrolled = Rc::new(Cell::new(false));
        let flag = scrolled.clone();
        scroll.set_scroll_handler(move |_, _, _| flag.set(true));
        let pan = ScrollHandle::new();
        pan.set_offset(gpui::point(bookmark.x, px(0.)));
        let jumpable = matches!(hunks, [h] if h.new_start == 1 && h.lines.len() >= 64 && h.lines.len() == added as usize);
        let line = bookmark.line.filter(|&n| jumpable && n > 0 && n < count);
        let jump = jumpable.then(|| {
            Field::new(
                true,
                line.unwrap_or(bookmark.top.item_ix.max(1)).to_string(),
                window,
                cx,
            )
        });
        let width = rows::width(hunks, window);
        let mut page = Self {
            path: path.to_owned(),
            patch,
            headers,
            count,
            added,
            removed,
            index,
            scroll,
            scrolled,
            pan,
            width,
            rem: window.rem_size(),
            focus: cx.focus_handle(),
            search: None,
            jump,
            line,
            hits: Rc::default(),
            hit: 0,
        };
        if let Some(query) = bookmark.query {
            page.find(&query);
            page.hit = bookmark.match_index.min(page.hits.len().saturating_sub(1));
            page.search = Some(Field::new(false, query, window, cx));
        }
        page
    }

    fn sync_scroll(&mut self, window: &mut Window, cx: &mut Context<Sidebar>) {
        if !self.scrolled.replace(false) {
            return;
        }
        let top = self.scroll.logical_scroll_top().item_ix;
        self.index = if self.scroll.is_scrolled_to_end() == Some(true) {
            self.headers.len().saturating_sub(1)
        } else {
            hunk_at(&self.headers, top)
        };
        self.line = None;
        self.sync_jump(window, cx);
    }

    fn sync_jump(&self, window: &mut Window, cx: &mut Context<Sidebar>) {
        if let Some(field) = &self.jump {
            let value = self
                .line
                .unwrap_or_else(|| {
                    self.scroll
                        .logical_scroll_top()
                        .item_ix
                        .clamp(1, self.count - 1)
                })
                .to_string();
            if !field.focused(window, cx) && field.input.read(cx).value().as_ref() != value {
                field
                    .input
                    .update(cx, |input, cx| input.set_value(value, window, cx));
            }
        }
    }

    fn hunk(&mut self, index: usize) {
        if let Some(&row) = self.headers.get(index) {
            self.index = index;
            self.reveal(row);
        }
    }

    fn reveal(&mut self, row: usize) {
        self.scrolled.set(false);
        self.scroll.scroll_to(ListOffset {
            item_ix: row,
            ..Default::default()
        });
        self.pan.set_offset(gpui::Point::default());
    }

    fn jump_to(&mut self, row: usize) {
        if (1..self.count).contains(&row) {
            self.line = Some(row);
            self.reveal(row.saturating_sub(self.context_rows(0.28)));
        }
    }

    fn context_rows(&self, fraction: f32) -> usize {
        let height = self.scroll.viewport_bounds().size.height;
        (height * fraction / rpx(DIFF_BODY_LINE_H).to_pixels(self.rem)) as usize
    }

    fn find(&mut self, query: &str) {
        let query = query.to_lowercase();
        let mut hits = Vec::new();
        if !query.is_empty() {
            for (h, header) in hunks(&self.patch).iter().zip(&self.headers) {
                for (offset, line) in h.lines.iter().enumerate() {
                    let row = header + 1 + offset;
                    hits.extend(
                        history_match_ranges(&line.text, &query)
                            .into_iter()
                            .map(|bytes| Hit { row, bytes }),
                    );
                }
            }
        }
        self.hits = Rc::new(hits);
        self.hit = 0;
    }

    fn next_match(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Sidebar>) {
        if self.hits.is_empty() {
            return;
        }
        self.hit = (self.hit as isize + delta).rem_euclid(self.hits.len() as isize) as usize;
        let hit = &self.hits[self.hit];
        self.index = hunk_at(&self.headers, hit.row);
        let header = self.headers[self.index];
        let line = &hunks(&self.patch)[self.index].lines[hit.row - header - 1];
        let x = rows::match_pan(line, &hit.bytes, self.pan.bounds().size.width, window);
        // Never let the previous hunk become the staging target for a match.
        self.reveal(hit.row.saturating_sub(self.context_rows(0.32)).max(header));
        self.pan.set_offset(gpui::point(-x, px(0.)));
        self.line = None;
        self.sync_jump(window, cx);
    }

    fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Sidebar>) {
        if self.search.take().is_some() {
            self.find("");
            self.focus.focus(window, cx);
        } else {
            let field = Field::new(false, String::new(), window, cx);
            field.input.update(cx, |input, cx| input.focus(window, cx));
            self.search = Some(field);
        }
        cx.notify();
    }
}

fn active(this: &mut Sidebar) -> Option<&mut Page> {
    this.checkout_panel.changes.reader.active.as_mut()
}

impl Field {
    fn focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }

    fn new(is_jump: bool, value: String, window: &mut Window, cx: &mut Context<Sidebar>) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(if is_jump { "" } else { "Find in diff" })
                .default_value(value)
        });
        let subscription =
            cx.subscribe_in(&input, window, move |this, input, event, window, cx| {
                let Some(page) = active(this) else { return };
                let field = if is_jump { &page.jump } else { &page.search };
                if field.as_ref().is_none_or(|f| &f.input != input) {
                    return;
                }
                let value = input.read(cx).value();
                match event {
                    InputEvent::Change if is_jump => {
                        if input.read(cx).focus_handle(cx).is_focused(window) {
                            if let Ok(n) = value.parse::<usize>() {
                                page.jump_to(n);
                            }
                        }
                    }
                    InputEvent::Change => {
                        page.find(&value);
                        page.next_match(0, window, cx);
                    }
                    InputEvent::PressEnter { .. } if is_jump => page.focus.focus(window, cx),
                    InputEvent::PressEnter { shift, .. } => {
                        page.next_match(if *shift { -1 } else { 1 }, window, cx);
                    }
                    InputEvent::Focus if is_jump => {
                        input.update(cx, |input, cx| input.set_selected_range(0..value.len(), cx));
                    }
                    InputEvent::Blur if is_jump => page.sync_jump(window, cx),
                    _ => {}
                }
                cx.notify();
            });
        Self {
            input,
            _subscription: subscription,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Activity {
    pub busy: bool,
    pub spinning: bool,
}

pub(super) fn render(
    reader: &mut Reader,
    path: &str,
    patch: Rc<Patch>,
    staged: &[Option<bool>],
    activity: Activity,
    window: &mut Window,
    cx: &mut Context<Sidebar>,
) -> AnyElement {
    if reader.active.as_ref().is_none_or(|p| {
        p.path != path
            || p.rem != window.rem_size()
            || !Rc::ptr_eq(&p.patch, &patch) && p.patch != patch
    }) {
        if let Some(page) = reader.active.take() {
            reader.places.insert(page.path.clone(), page.bookmark(cx));
        }
        let bookmark = reader.places.remove(path).unwrap_or_default();
        reader.active = Some(Page::new(path, patch, bookmark, window, cx));
    }
    let page = reader.active.as_mut().unwrap();
    if std::mem::take(&mut reader.focus_on_open) {
        page.focus.focus(window, cx);
    }
    page.sync_scroll(window, cx);
    controls::view(page, staged, activity.busy, activity.spinning, window, cx)
}
