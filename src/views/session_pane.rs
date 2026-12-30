//! Conversation-scoped navigation. The host owns access, data, tools and mutations.
//! The top bar, rail and optional footer stay outside the selected page’s scroll area.
use super::{components, motion, rpx, tokens::*};
use crate::{icons::icon, theme as c, ui_reference::compose::TabGroup};
use gpui::{div, prelude::*, AnyElement, App, Context, Div, FocusHandle, ScrollHandle, Window};
use std::{cell::OnceCell, rc::Rc};

pub(crate) mod artifacts;
pub(crate) mod header;
pub(crate) mod tabs;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod title;
pub(crate) mod usage;
const _: &str = tabs::LAYOUT_HASH;

pub(crate) const HEADER_H: f32 = 56.;
pub(crate) const RAIL_W: f32 = 40.;
const HEADING_INSET: f32 = 14.;
const RAIL_INSET: f32 = SPACE_SM;
const RAIL_INDICATOR_RADIUS: f32 = 2.;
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
    Home,
    Agents,
    View,
}

impl Pages {
    fn ids(self) -> &'static [&'static str] {
        match self {
            Self::All => &["session", "changes", "artifacts"],
            Self::Home => &["changes"],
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TaskProgress {
    pub(crate) done: usize,
    pub(crate) total: usize,
    pub(crate) step: Option<String>,
}

impl TaskProgress {
    pub(crate) fn counts(&self) -> (usize, usize) {
        (self.done, self.total)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    Files,
    SideChat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Page(Page),
    Tool(Tool),
}

impl Destination {
    fn id(self) -> &'static str {
        match self {
            Self::Page(page) => page.id(),
            Self::Tool(Tool::Files) => "files",
            Self::Tool(Tool::SideChat) => "chat",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Page(Page::Session) => "Session",
            Self::Page(Page::Changes) => "Changes",
            Self::Page(Page::Artifacts) => "Artifacts",
            Self::Tool(Tool::Files) => "Files",
            Self::Tool(Tool::SideChat) => "Side chat",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Page(Page::Session) => "list",
            Self::Page(Page::Changes) => "diff",
            Self::Page(Page::Artifacts) => "gallery",
            Self::Tool(Tool::Files) => "folder",
            Self::Tool(Tool::SideChat) => "message-circle",
        }
    }

    fn from_id(id: &str) -> Self {
        match id {
            "files" => Self::Tool(Tool::Files),
            "chat" => Self::Tool(Tool::SideChat),
            _ => Self::Page(Page::from_id(id)),
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Page(page) => page as usize,
            Self::Tool(tool) => 3 + tool as usize,
        }
    }

    fn action(self) -> Action {
        match self {
            Self::Page(page) => Action::Select(page),
            Self::Tool(tool) => Action::Open(tool),
        }
    }
}

/// Both the rail and the closed-pane shortcut resolve against the current
/// grant. A previously selected tool might no longer be available.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Navigation {
    pub(crate) pages: Pages,
    pub(crate) files: bool,
    pub(crate) chat: bool,
}

impl Navigation {
    pub(crate) fn allows(self, tool: Tool) -> bool {
        match tool {
            Tool::Files => matches!(self.pages, Pages::All | Pages::Home) && self.files,
            Tool::SideChat => matches!(self.pages, Pages::All | Pages::Agents) && self.chat,
        }
    }

    pub(crate) fn destination(self, page: Page, tool: Option<Tool>) -> Destination {
        match tool.filter(|&tool| self.allows(tool)) {
            Some(tool) => Destination::Tool(tool),
            None => Destination::Page(self.pages.allowed(page)),
        }
    }

    fn ids(self) -> Vec<&'static str> {
        let mut ids = self.pages.ids().to_vec();
        for tool in [Tool::Files, Tool::SideChat] {
            if self.allows(tool) {
                ids.push(Destination::Tool(tool).id());
            }
        }
        ids
    }

    fn adjacent(self, id: &str, key: &str) -> Option<Destination> {
        let ids = self.ids();
        let index = ids.iter().position(|&candidate| candidate == id)?;
        let next = match key {
            "up" | "left" => (index + ids.len() - 1) % ids.len(),
            "down" | "right" => (index + 1) % ids.len(),
            "home" => 0,
            "end" => ids.len() - 1,
            _ => return None,
        };
        Some(Destination::from_id(ids[next]))
    }
}

#[derive(Clone, Default)]
pub(crate) struct PaneState {
    pub(crate) page: Page,
    pub(crate) hidden_tool: Option<Tool>,
    pub(crate) outputs: artifacts::OutputState,
    scroll: [ScrollHandle; 3],
    focus: Rc<OnceCell<[FocusHandle; 5]>>,
    toggle: Rc<OnceCell<FocusHandle>>,
}

impl PaneState {
    /// Only one of Restore, Back and Hide is mounted at a time. Keep the
    /// keyboard target alive when one replaces another.
    pub(crate) fn toggle_focus(&self, cx: &App) -> &FocusHandle {
        self.toggle.get_or_init(|| cx.focus_handle())
    }
}

/// Keep the preferred width when a smaller window temporarily constrains it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    pub(crate) width: f32,
    pub(crate) single: bool,
    pub(crate) conversation_width: f32,
    pub(crate) header_inset: f32,
    limit: f32,
}

impl Frame {
    pub(crate) fn new(preferred: Option<f32>, available: f32) -> Self {
        let single = available < SPLIT_MIN;
        let limit = (available - CONVERSATION_MIN).clamp(MIN_WIDTH, MAX_WIDTH);
        let width = if single {
            available.max(0.)
        } else {
            preferred.unwrap_or(DEFAULT_WIDTH).clamp(MIN_WIDTH, limit)
        };
        Self {
            width,
            header_inset: 0.,
            conversation_width: if single { available } else { available - width },
            single,
            limit,
        }
    }

    pub(crate) fn with_header_inset(mut self, inset: f32) -> Self {
        self.header_inset = inset;
        self
    }
}

pub(crate) enum Action {
    Select(Page),
    Open(Tool),
    Hide,
    Resize(f32),
    Back,
}

type Dispatch = Rc<dyn Fn(&Action, &mut Window, &mut App)>;

fn tab_bindings(
    state: &PaneState,
    nav: Navigation,
    current: Destination,
    dispatch: Dispatch,
    cx: &App,
) -> tabs::Bindings {
    let selected = current.id();
    let handles = state
        .focus
        .get_or_init(|| std::array::from_fn(|_| cx.focus_handle()))
        .clone();
    let unseen = state.outputs.unseen();
    tabs::Bindings {
        tab_group: Some(TabGroup {
            selected,
            visible: nav.ids(),
            control: Rc::new(move |id, label, face| {
                let target = Destination::from_id(id);
                let show_dot =
                    target == Destination::Page(Page::Artifacts) && selected != id && unseen;
                let select = dispatch.clone();
                let navigate = dispatch.clone();
                let handles = handles.clone();
                div()
                    .id(("session-page", target.index()))
                    .debug_selector(move || format!("session-tab-{id}"))
                    .role(gpui::Role::Tab)
                    .aria_label(if show_dot {
                        "Artifacts, new outputs"
                    } else {
                        label
                    })
                    .aria_selected(selected == id)
                    .track_focus(
                        &handles[target.index()]
                            .clone()
                            .tab_index(0)
                            .tab_stop(selected == id),
                    )
                    .relative()
                    .w_full()
                    .min_w_0()
                    .group("neutral-control")
                    .flex_shrink_0()
                    .cursor_pointer()
                    .tooltip(move |w, cx| components::tooltip(label, w).build(w, cx))
                    .child(face)
                    .when(selected == id, |tab| {
                        tab.child(
                            div()
                                .absolute()
                                .left(-rpx(SPACE_SM))
                                .top(rpx(SPACE_MD))
                                .w(rpx(SPACE_XS))
                                .h(rpx(ICON_20))
                                .rounded_r(rpx(RAIL_INDICATOR_RADIUS))
                                .bg(c::FG()),
                        )
                    })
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
                        tab.child(new_output_dot().absolute().top_0().right_0())
                    })
                    .on_click(move |_, w, cx| select(&target.action(), w, cx))
                    .on_key_down(move |event, w, cx| {
                        if event.keystroke.modifiers.modified() {
                            return;
                        }
                        if let Some(next) = nav.adjacent(id, &event.keystroke.key) {
                            cx.stop_propagation();
                            w.prevent_default();
                            navigate(&next.action(), w, cx);
                            handles[next.index()].focus(w, cx);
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
                Rc::new(std::cell::Cell::new(None::<f32>)),
            )
        })
        .read(cx)
        .clone();
    let grab = edge.clone();
    let reset = dispatch.clone();
    let drag = dispatch.clone();
    // GPUI begins a drag after the first threshold-crossing move. Fast drags
    // can go straight from that event to release without a drag-move callback.
    let resize = move |x: gpui::Pixels, finish: bool, w: &mut Window, cx: &mut App| {
        let Some(origin) = (if finish { edge.take() } else { edge.get() }) else {
            return;
        };
        let scale = f32::from(w.rem_size()) / crate::zoom::REM_BASE;
        let width = (origin - f32::from(x) / scale)
            .round()
            .clamp(MIN_WIDTH, frame.limit);
        if (frame.width - width).abs() > f32::EPSILON {
            drag(&Action::Resize(width), w, cx);
        }
    };
    let release = {
        let resize = resize.clone();
        move |event: &gpui::MouseUpEvent, w: &mut Window, cx: &mut App| {
            resize(event.position.x, true, w, cx);
        }
    };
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
            if event.click_count == 2 {
                grab.set(None);
                reset(&Action::Resize(DEFAULT_WIDTH), w, cx);
            } else {
                grab.set(Some(frame.width + f32::from(event.position.x) / scale));
            }
            cx.stop_propagation();
        })
        .on_drag(Resize, |_, _, _, cx| cx.new(|_| Resize))
        .on_drag_move::<Resize>(move |event, w, cx| {
            resize(event.event.position.x, false, w, cx);
        })
        .on_mouse_up(gpui::MouseButton::Left, release.clone())
        .on_mouse_up_out(gpui::MouseButton::Left, release)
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

/// Let vertical insets shrink before the scrollable conversation gets too
/// short to show the complete composer controls at the end of its scroll range.
pub(crate) fn conversation_body(view: impl IntoElement) -> Div {
    let spacer = || div().h(rpx(SPACE_3XL));
    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .px(rpx(SPACE_3XL))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(spacer())
        .child(
            div()
                .h(rpx(super::codex_view::COMPOSER_MIN_H))
                .max_h_full()
                .flex_shrink_0()
                .flex_grow(1.)
                .min_h_0()
                .child(view),
        )
        .child(spacer())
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

fn new_output_dot() -> Div {
    div()
        .size(rpx(DOT_SM))
        .flex_shrink_0()
        .rounded_full()
        .bg(c::BLUE())
}

fn header_button(id: &'static str, label: impl Into<gpui::SharedString>) -> gpui::Stateful<Div> {
    components::focusable_inline_disclosure(id, label)
        .relative()
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(rpx(RADIUS_CONTROL))
                .group_hover("neutral-control", |s| s.bg(c::BG_HOVER())),
        )
}

pub(in crate::views) fn toggle_button(
    expanded: bool,
    label: impl Into<gpui::SharedString>,
) -> gpui::Stateful<Div> {
    let label = label.into();
    header_button("session-panel-toggle", label.clone())
        .debug_selector(|| "session-panel-toggle".into())
        .aria_expanded(expanded)
        .size(rpx(ICON_BTN_W))
        .focus_visible(|s| s.bg(c::BG_HOVER()).border_1().border_color(c::SEL_RING()))
        .tooltip(move |w, cx| components::tooltip(label.clone(), w).build(w, cx))
        .child(icon("panel-right", ICON_LG, c::FG_DIM()))
}

fn back(
    label: &'static str,
    dispatch: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<Div> {
    header_button("session-pane-back", label)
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
    header_button(
        "session-task-progress",
        format!("Show tasks, {done} of {total} done"),
    )
    .debug_selector(|| "session-task-progress".into())
    .h(rpx(CARD_LINE_SM_H))
    .when(!tight, |d| {
        d.w_auto()
            .px(rpx(SPACE_XS))
            .gap(rpx(SPACE_SM))
            .text_size(rpx(TEXT_SMALL))
            .child(icon("list", ICON_SM, c::FG_DIM()))
            .child(format!("{done}/{total}"))
    })
    .when(tight, |d| d.child(icon("list", ICON_LG, c::FG_DIM())))
    .focus_visible(|s| s.bg(c::BG_HOVER()).border_1().border_color(c::SEL_RING()))
    .on_click(action)
}

/// Primary pages own a scroll position. Tools supply their own scroll view
/// and leave the underlying page intact, including while the pane is hidden.
pub(crate) struct Pane<'a> {
    pub(crate) state: Option<&'a PaneState>,
    pub(crate) nav: Navigation,
    pub(crate) tool: Option<Tool>,
    pub(crate) footer: Option<AnyElement>,
    pub(crate) frame: Frame,
    pub(crate) has_location_header: bool,
}

impl Pane<'_> {
    pub(crate) fn render(
        self,
        content: AnyElement,
        dispatch: impl Fn(&Action, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let Self {
            state,
            nav,
            tool,
            footer,
            frame,
            has_location_header,
        } = self;
        let dispatch: Dispatch = Rc::new(dispatch);
        let close = dispatch.clone();
        let escape = dispatch.clone();
        let page = nav.pages.allowed(state.map_or(Page::Session, |s| s.page));
        let target = tool.map_or(Destination::Page(page), Destination::Tool);
        let back_only = frame.single || state.is_none();
        let header = div()
            .debug_selector(|| "session-pane-heading".into())
            .flex()
            .items_center()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .h(rpx(header::height(
                frame.conversation_width - frame.header_inset,
                !frame.single && has_location_header,
            )))
            .pl(rpx(if frame.single {
                SPACE_MD + frame.header_inset
            } else if back_only {
                SPACE_MD
            } else {
                HEADING_INSET
            }))
            .pr(rpx(
                SPACE_MD + crate::platform::window_chrome::trailing_inset(window)
            ))
            .gap(rpx(SPACE_LG))
            .border_b_1()
            .border_color(c::BORDER())
            .when(back_only, |d| {
                let close = close.clone();
                let label = if tool.is_some() && state.is_some() {
                    "Back to previous page"
                } else if nav.pages == Pages::Home {
                    "Back to composer"
                } else {
                    "Back to conversation"
                };
                d.child(
                    back(label, move |_, w, cx| close(&Action::Back, w, cx))
                        .when_some(state, |button, state| {
                            button.track_focus(state.toggle_focus(cx))
                        }),
                )
            })
            .child(
                icon(target.glyph(), ICON_LG, c::FG_DIM())
                    .flex_shrink_0()
                    .debug_selector(|| "session-pane-icon".into()),
            )
            .child(
                div()
                    .debug_selector(|| "session-pane-view-name".into())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_size(rpx(TEXT_TITLE))
                    .text_color(c::FG())
                    .child(target.label()),
            )
            .when(!back_only, |d| {
                d.child(
                    toggle_button(true, "Hide right pane")
                        .when_some(state, |button, state| {
                            button.track_focus(state.toggle_focus(cx))
                        })
                        .on_click(move |_, w, cx| close(&Action::Hide, w, cx)),
                )
            });
        let body = div()
            .id(("session-pane-page", target.index()))
            .debug_selector(move || format!("session-page-{}", target.id()))
            .role(gpui::Role::TabPanel)
            .aria_label(target.label())
            .flex_1()
            .h_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .when_some(state.filter(|_| tool.is_none()), |body, state| {
                body.overflow_y_scroll()
                    .track_scroll(&state.scroll[page as usize])
            })
            .child(content);
        let column = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .child(body)
            .children(footer);
        let rail = state.filter(|_| nav.ids().len() > 1).map(|state| {
            let bindings = tab_bindings(state, nav, target, dispatch.clone(), cx);
            div()
                .id("session-pages")
                .debug_selector(|| "session-pane-rail".into())
                .role(gpui::Role::TabList)
                .aria_label(if nav.pages == Pages::Home {
                    "Checkout views"
                } else {
                    "Session views"
                })
                .flex_shrink_0()
                .w(rpx(RAIL_W))
                .h_full()
                .min_h_0()
                .border_l_1()
                .border_color(c::BORDER_SOFT())
                .py(rpx(RAIL_INSET))
                .overflow_y_scroll()
                .child(tabs::render(&bindings, window, cx))
        });
        div()
            .id("session-pane")
            .debug_selector(|| "session-pane".into())
            .when(frame.single && state.is_some(), |pane| {
                // Bubble so a menu, editor or preview gets first refusal.
                pane.on_key_down(move |event, w, cx| {
                    if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                        w.prevent_default();
                        cx.stop_propagation();
                        if !event.is_held {
                            escape(&Action::Back, w, cx);
                        }
                    }
                })
            })
            .relative()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .h_full()
            .w(rpx(frame.width))
            .min_h_0()
            .overflow_hidden()
            .bg(c::BG_RAIL())
            .when(!frame.single, |panel| {
                panel.border_l_1().border_color(c::BORDER())
            })
            .child(header)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .child(motion::fast(
                        column,
                        ("session-page-entrance", target.index()),
                        cx,
                    ))
                    .children(rail),
            )
            .when(!frame.single, |d| {
                d.child(divider(frame, dispatch, window, cx))
            })
            .into_any_element()
    }
}
