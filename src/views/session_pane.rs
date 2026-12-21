//! Conversation-scoped navigation. The host owns access, data, tools and mutations.
//! A pane has one top bar and one scroll owner, independent of the transcript.
use super::{components, motion, rpx, tokens::*};
use crate::{icons::icon, theme as c, ui_reference::compose::TabGroup};
use gpui::{div, prelude::*, AnyElement, App, Context, Div, FocusHandle, ScrollHandle, Window};
use std::{cell::OnceCell, rc::Rc};

pub(crate) mod artifacts;
pub(crate) mod tabs;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod usage;
const _: &str = tabs::LAYOUT_HASH;

pub(crate) const DEFAULT_WIDTH: f32 = 336.;
pub(crate) const MIN_WIDTH: f32 = 280.;
pub(crate) const MAX_WIDTH: f32 = 440.;
const CONVERSATION_MIN: f32 = 330.;
// At narrower widths the selected page replaces the chat until Back.
pub(crate) const SPLIT_MIN: f32 = 620.;
/// Below this width even glyph-only breadcrumbs crowd the session controls.
pub(crate) const HEADER_PATH_MIN: f32 = 320.;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Session,
    Changes,
    Artifacts,
}

impl Page {
    fn id(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Changes => "changes",
            Self::Artifacts => "artifacts",
        }
    }

    fn from_id(id: &str) -> Self {
        match id {
            "session" => Self::Session,
            "changes" => Self::Changes,
            "artifacts" => Self::Artifacts,
            _ => unreachable!("unknown tab in session-pane.json"),
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) enum Pages {
    #[default]
    All,
    Agents,
    View,
}

impl Pages {
    fn ids(self) -> &'static [&'static str] {
        match self {
            Self::All => &["session", "changes", "artifacts"],
            Self::Agents => &["session", "artifacts"],
            Self::View => &["artifacts"],
        }
    }

    pub(crate) fn allowed(self, page: Page) -> Page {
        if self.ids().contains(&page.id()) {
            page
        } else {
            Page::from_id(self.ids()[0])
        }
    }

    fn destination(self, id: &str, key: &str) -> Option<Page> {
        let ids = self.ids();
        let index = ids.iter().position(|&candidate| candidate == id)?;
        let next = match key {
            "left" => (index + ids.len() - 1) % ids.len(),
            "right" => (index + 1) % ids.len(),
            "home" => 0,
            "end" => ids.len() - 1,
            _ => return None,
        };
        Some(Page::from_id(ids[next]))
    }
}

#[derive(Clone, Default)]
pub(crate) struct PaneState {
    pub(crate) page: Page,
    pub(crate) outputs: artifacts::OutputState,
    scroll: [ScrollHandle; 3],
    focus: Rc<OnceCell<[FocusHandle; 3]>>,
}

/// Keep the preferred width when a smaller window temporarily constrains it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    pub(crate) width: f32,
    pub(crate) single: bool,
    limit: f32,
}

impl Frame {
    pub(crate) fn new(preferred: Option<f32>, available: f32) -> Self {
        let single = available < SPLIT_MIN;
        let limit = (available - CONVERSATION_MIN).clamp(MIN_WIDTH, MAX_WIDTH);
        Self {
            width: if single {
                available.max(0.)
            } else {
                preferred.unwrap_or(DEFAULT_WIDTH).clamp(MIN_WIDTH, limit)
            },
            single,
            limit,
        }
    }
}

pub(crate) enum Action {
    Select(Page),
    Resize(f32),
    Back,
}

type Dispatch = Rc<dyn Fn(&Action, &mut Window, &mut App)>;

fn tab_bindings(state: &PaneState, pages: Pages, dispatch: Dispatch, cx: &App) -> tabs::Bindings {
    let selected = pages.allowed(state.page).id();
    let handles = state
        .focus
        .get_or_init(|| std::array::from_fn(|_| cx.focus_handle()))
        .clone();
    let unseen = state.outputs.unseen();
    tabs::Bindings {
        tab_group: Some(TabGroup {
            selected,
            visible: pages.ids(),
            control: Rc::new(move |id, label, face| {
                let page = Page::from_id(id);
                let show_dot = page == Page::Artifacts && selected != id && unseen;
                let select = dispatch.clone();
                let navigate = dispatch.clone();
                let handles = handles.clone();
                div()
                    .id(("session-page", page as usize))
                    .debug_selector(move || format!("session-tab-{id}"))
                    .role(gpui::Role::Tab)
                    .aria_label(if show_dot {
                        "Artifacts, new outputs"
                    } else {
                        label
                    })
                    .aria_selected(selected == id)
                    .track_focus(
                        &handles[page as usize]
                            .clone()
                            .tab_index(0)
                            .tab_stop(selected == id),
                    )
                    .relative()
                    .w_full()
                    .min_w_0()
                    .group("neutral-control")
                    .cursor_pointer()
                    .child(face)
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(rpx(RADIUS_GROUP))
                            .group_hover("neutral-control", |s| {
                                s.border_1().border_color(c::BORDER_STRONG())
                            }),
                    )
                    .focus_visible(|s| {
                        s.shadow(vec![gpui::BoxShadow {
                            inset: false,
                            color: c::SEL_RING(),
                            offset: gpui::point(gpui::px(0.), gpui::px(0.)),
                            blur_radius: gpui::px(0.),
                            spread_radius: gpui::px(1.),
                        }])
                        .rounded(rpx(RADIUS_GROUP))
                    })
                    .when(show_dot, |tab| {
                        tab.child(
                            div()
                                .absolute()
                                .top_0()
                                .right_0()
                                .size(rpx(DOT_SM))
                                .rounded_full()
                                .bg(c::BLUE()),
                        )
                    })
                    .on_click(move |_, w, cx| select(&Action::Select(page), w, cx))
                    .on_key_down(move |event, w, cx| {
                        if event.keystroke.modifiers.modified() {
                            return;
                        }
                        if let Some(next) = pages.destination(id, &event.keystroke.key) {
                            cx.stop_propagation();
                            w.prevent_default();
                            navigate(&Action::Select(next), w, cx);
                            handles[next as usize].focus(w, cx);
                        }
                    })
                    .into_any_element()
            }),
        }),
    }
}

struct Resize;
impl Render for Resize {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn divider(
    frame: Frame,
    dispatch: Dispatch,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let (focus, edge) = window
        .use_keyed_state("session-pane-resize", cx, |_, cx| {
            (
                cx.focus_handle().tab_index(0).tab_stop(true),
                Rc::new(std::cell::Cell::new(0.0_f32)),
            )
        })
        .read(cx)
        .clone();
    let grab = edge.clone();
    let reset = dispatch.clone();
    let drag = dispatch.clone();
    div()
        .id("session-pane-divider")
        .debug_selector(|| "session-pane-divider".into())
        .role(gpui::Role::Splitter)
        .aria_label("Resize session pane. Use Left and Right arrows.")
        .track_focus(&focus)
        .aria_value(format!("{:.0} pixels", frame.width))
        .tab_index(0)
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(rpx(DIVIDER_DRAG_HIT_W))
        // Rows run to the edge. A splitter gesture must never activate one.
        .occlude()
        .cursor_col_resize()
        .hover(|s| s.bg(c::BG_HOVER()))
        .focus_visible(|s| s.bg(c::SEL_RING()))
        .on_mouse_down(gpui::MouseButton::Left, move |event, w, cx| {
            focus.focus(w, cx);
            let scale = f32::from(w.rem_size()) / crate::zoom::REM_BASE;
            grab.set(frame.width + f32::from(event.position.x) / scale);
            if event.click_count == 2 {
                reset(&Action::Resize(DEFAULT_WIDTH), w, cx);
            }
            cx.stop_propagation();
        })
        .on_drag(Resize, |_, _, _, cx| cx.new(|_| Resize))
        .on_drag_move::<Resize>(move |event, w, cx| {
            let scale = f32::from(w.rem_size()) / crate::zoom::REM_BASE;
            let width = (edge.get() - f32::from(event.event.position.x) / scale)
                .round()
                .clamp(MIN_WIDTH, frame.limit);
            drag(&Action::Resize(width), w, cx);
        })
        .on_key_down(move |event, w, cx| {
            let modifiers = event.keystroke.modifiers;
            if modifiers.control || modifiers.platform || modifiers.alt {
                return;
            }
            let step = if modifiers.shift { 32. } else { SPACE_LG };
            let width = match event.keystroke.key.as_str() {
                "left" => frame.width + step,
                "right" => frame.width - step,
                "home" => MIN_WIDTH,
                "end" => frame.limit,
                "enter" => DEFAULT_WIDTH,
                _ => return,
            };
            cx.stop_propagation();
            w.prevent_default();
            dispatch(&Action::Resize(width.clamp(MIN_WIDTH, frame.limit)), w, cx);
        })
}

pub(crate) fn stack() -> Div {
    div().flex().flex_col().w_full().min_w_0().flex_shrink_0()
}

pub(crate) fn rule() -> Div {
    div()
        .w_full()
        .h(gpui::px(1.))
        .flex_shrink_0()
        .bg(c::BORDER_SOFT())
}

fn back(
    label: &'static str,
    dispatch: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    components::focusable_inline_disclosure("session-pane-back", label)
        .debug_selector(|| "session-pane-back".into())
        .child(icon("arrow-left", ICON_LG, c::FG_DIM()))
        .focus_visible(|s| s.bg(c::BG_HOVER()).border_1().border_color(c::SEL_RING()))
        .on_click(dispatch)
}

pub(crate) fn task_shortcut(
    (done, total): (usize, usize),
    tight: bool,
    action: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    components::focusable_inline_disclosure(
        "session-task-progress",
        format!("Show tasks, {done} of {total} done"),
    )
    .debug_selector(|| "session-task-progress".into())
    .when(!tight, |d| {
        d.w_auto()
            .px(rpx(SPACE_MD))
            .gap(rpx(SPACE_SM))
            .text_size(rpx(TEXT_SMALL))
            .child(icon("list", ICON_SM, c::FG_DIM()))
            .child(format!("{done}/{total}"))
    })
    .when(tight, |d| d.child(icon("list", ICON_LG, c::FG_DIM())))
    .focus_visible(|s| s.bg(c::BG_HOVER()).border_1().border_color(c::SEL_RING()))
    .on_click(action)
}

pub(crate) fn tool(
    name: &'static str,
    frame: Frame,
    content: AnyElement,
    dispatch: impl Fn(&Action, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let dispatch: Dispatch = Rc::new(dispatch);
    let close = dispatch.clone();
    div()
        .debug_selector(|| "session-pane-tool".into())
        .relative()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .h_full()
        .min_h_0()
        .w(rpx(frame.width))
        .overflow_hidden()
        .bg(c::BG_RAIL())
        .border_l_1()
        .border_color(c::BORDER_SOFT())
        .child(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .h(rpx(APPBAR_TOTAL_H))
                .px(rpx(SPACE_LG))
                .gap(rpx(SPACE_MD))
                .border_b_1()
                .border_color(c::BORDER_SOFT())
                .child(back("Back", move |_, w, cx| close(&Action::Back, w, cx)))
                .text_size(rpx(TEXT_BODY))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(name),
        )
        .child(div().flex_1().min_h_0().w_full().child(content))
        .when(!frame.single, |d| {
            d.child(divider(frame, dispatch, window, cx))
        })
        .into_any_element()
}

pub(crate) fn render(
    state: &PaneState,
    pages: Pages,
    frame: Frame,
    content: AnyElement,
    dispatch: impl Fn(&Action, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let dispatch: Dispatch = Rc::new(dispatch);
    let close = dispatch.clone();
    let page = pages.allowed(state.page);
    let bindings = tab_bindings(state, pages, dispatch.clone(), cx);
    let header = div()
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .h(rpx(APPBAR_TOTAL_H))
        .px(rpx(if frame.width < DEFAULT_WIDTH {
            SPACE_SM
        } else {
            SPACE_LG
        }))
        .border_b_1()
        .border_color(c::BORDER_SOFT())
        .when(frame.single, |d| {
            d.child(back("Back to conversation", move |_, w, cx| {
                close(&Action::Back, w, cx);
            }))
        })
        .child(
            div()
                .id("session-pages")
                .role(gpui::Role::TabList)
                .aria_label("Session pages")
                .flex()
                .flex_1()
                .min_w_0()
                .child(tabs::render(&bindings, window, cx)),
        );
    let body = div()
        .id(("session-pane-page", page as usize))
        .debug_selector(move || format!("session-page-{}", page.id()))
        .role(gpui::Role::TabPanel)
        .aria_label(page.id())
        .w_full()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .overflow_y_scroll()
        .track_scroll(&state.scroll[page as usize])
        .child(content);
    div()
        .id("session-pane")
        .debug_selector(|| "session-pane".into())
        .relative()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .h_full()
        .w(rpx(frame.width))
        .min_h_0()
        .overflow_hidden()
        .bg(c::BG_RAIL())
        .border_l_1()
        .border_color(c::BORDER_SOFT())
        .child(header)
        .child(motion::fast(
            body,
            ("session-page-entrance", page as usize),
            cx,
        ))
        .when(!frame.single, |d| {
            d.child(divider(frame, dispatch, window, cx))
        })
        .into_any_element()
}
