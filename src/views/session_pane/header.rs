//! Conversation chrome shared by local sessions and connected mirrors.
use super::{components, icon, rpx, Destination, Page, TaskProgress};
use crate::{theme as c, views::tokens::*};
use gpui::{div, prelude::*, AnyElement, App, ClickEvent, Div, Window};

pub(crate) const PROVIDER_SIZE: f32 = 18.;
pub(crate) const COMPACT_WIDTH: f32 = 446.;
pub(crate) const METER_MIN_WIDTH: f32 = 531.;
pub(crate) const STATUS_MIN_WIDTH: f32 = 331.;
const TITLE_HEIGHT: f32 = 22.;
const TASK_LINE_HEIGHT: f32 = 18.;
const SEGMENT_LIMIT: usize = 10;
const SEGMENT_WIDTH: f32 = 6.;

pub(crate) struct Header {
    pub(crate) width: f32,
    pub(crate) destination: Destination,
    pub(crate) shown: bool,
    pub(crate) unseen: bool,
    pub(crate) progress: Option<TaskProgress>,
}

impl Header {
    pub(crate) fn compact(&self) -> bool {
        self.width < COMPACT_WIDTH
    }

    pub(crate) fn identity(
        &self,
        provider: impl IntoElement,
        title: AnyElement,
        status: Option<AnyElement>,
        show_tasks: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Div {
        let session = self.destination == Destination::Page(Page::Session);
        div()
            .flex()
            .flex_col()
            .justify_center()
            .flex_1()
            .min_w_0()
            .gap(gpui::px(1.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .w_full()
                    .when(status.is_some(), |d| d.h(rpx(TITLE_HEIGHT)))
                    .gap(rpx(SPACE_LG))
                    .text_size(rpx(TEXT_TITLE))
                    .text_color(c::FG())
                    .child(provider)
                    .child(title),
            )
            .when_some(status, |column, status| {
                column.child(
                    div()
                        .debug_selector(|| "session-header-activity".into())
                        .flex()
                        .items_center()
                        .w_full()
                        .min_w_0()
                        .h(rpx(TASK_LINE_HEIGHT))
                        .pl(rpx(PROVIDER_SIZE + SPACE_LG))
                        .gap(rpx(SPACE_LG))
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(status)
                        .when_some(self.progress.as_ref(), |line, task| {
                            line.when(!session, |line| {
                                line.child(super::task_shortcut(
                                    task.counts(),
                                    self.width < STATUS_MIN_WIDTH && task.total >= 100,
                                    show_tasks,
                                ))
                            })
                            .when(
                                session && self.shown && self.width >= METER_MIN_WIDTH,
                                |line| line.child(meter(task)),
                            )
                            .when_some(
                                task.step.clone(),
                                |line, step| {
                                    line.child(
                                        div()
                                            .id("session-header-step")
                                            .debug_selector(|| "session-header-step".into())
                                            .role(gpui::Role::Status)
                                            .aria_label(step.clone())
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .child(step),
                                    )
                                },
                            )
                        }),
                )
            })
    }

    /// The single closed-pane target also owns the count when it would
    /// otherwise be a second shortcut to the very same Session page.
    pub(crate) fn restore(
        &self,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> gpui::Stateful<Div> {
        let name = self.destination.label();
        let counts = self
            .progress
            .as_ref()
            .filter(|_| self.destination == Destination::Page(Page::Session))
            .map(TaskProgress::counts);
        let mut label = match counts {
            Some((done, total)) => format!("Show Session, {done} of {total} tasks complete"),
            None => format!("Show right pane, {name}"),
        };
        if self.unseen {
            label.push_str(", new artifacts");
        }
        super::header_button("session-panel-toggle", label.clone())
            .debug_selector(|| "session-panel-toggle".into())
            .aria_expanded(false)
            .w_auto()
            .h(rpx(ICON_BTN_W))
            .gap(rpx(SPACE_MD))
            .px(rpx(SPACE_MD))
            .text_size(rpx(TEXT_SMALL))
            .text_color(c::FG())
            .whitespace_nowrap()
            .focus_visible(|s| s.bg(c::BG_HOVER()).border_1().border_color(c::SEL_RING()))
            .tooltip(move |w, cx| components::tooltip(label.clone(), w).build(w, cx))
            .child(icon("panel-right", ICON_LG, c::FG_DIM()))
            .when(!self.compact(), |d| d.child(name))
            .when_some(counts, |d, (done, total)| {
                d.child(
                    div()
                        .debug_selector(|| "session-restore-progress".into())
                        .text_color(c::FG_DIM())
                        .child(format!("{done}/{total}")),
                )
            })
            .when(self.unseen, |d| d.child(super::new_output_dot()))
            .on_click(on_click)
    }
}

fn meter(task: &TaskProgress) -> gpui::Stateful<Div> {
    let (done, total) = task.counts();
    div()
        .id("session-header-meter")
        .debug_selector(|| "session-header-meter".into())
        .role(gpui::Role::Status)
        .aria_label(format!("{done} of {total} tasks complete"))
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(rpx(SPACE_XS))
        .when(total <= SEGMENT_LIMIT, |d| {
            d.children((0..total).map(|i| {
                let fill = if done == total {
                    c::GREEN()
                } else if i < done {
                    c::BLUE()
                } else if i == done && task.step.is_some() {
                    c::BLUE().opacity(0.45)
                } else {
                    c::BORDER()
                };
                div()
                    .w(rpx(SEGMENT_WIDTH))
                    .h(rpx(SPACE_SM))
                    .rounded(gpui::px(1.))
                    .bg(fill)
            }))
        })
        .when(total > SEGMENT_LIMIT, |d| {
            d.child(components::task_meter(done, total, super::RAIL_W))
        })
}

const PROJECT_HEIGHT: f32 = 27.;
const PROJECT_MAX_WIDTH: f32 = 152.;

#[derive(Default)]
struct ProjectMenu {
    popup: Option<gpui::Entity<gpui_component::menu::PopupMenu>>,
    bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
}

/// Keying this state by session prevents an open menu from acting on the
/// next checkout after navigation. The host supplies its own destinations.
pub(crate) fn project_menu(
    key: impl Into<gpui::ElementId>,
    project: String,
    symbol: impl IntoElement,
    compact: bool,
    items: impl Fn(&mut Window, &mut App) -> Vec<gpui_component::menu::PopupMenuItem> + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    use gpui::{Focusable, MouseButton};
    use gpui_component::menu::PopupMenu;
    let state = window.use_keyed_state(key, cx, |_, _| ProjectMenu::default());
    let bounds = state.read(cx).bounds.clone();
    let current = state.read(cx).popup.clone();
    let anchor = bounds.get().bottom_right();
    let margin = rpx(SPACE_LG).to_pixels(window.rem_size());
    let offset = rpx(SPACE_SM).to_pixels(window.rem_size());
    let focus = window
        .use_keyed_state("session-project-focus", cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let trigger = focus.clone();
    let return_focus = focus.clone();
    let open = move |window: &mut Window, cx: &mut App| {
        if state.read(cx).popup.is_some() {
            return;
        }
        let rows = items(window, cx);
        if rows.is_empty() {
            return;
        }
        let popup = PopupMenu::build(window, cx, |menu, w, _| {
            let mut menu = components::dropdown_menu(menu, w)
                .check_side(gpui_component::Side::Right)
                .scrollable(true)
                .max_h(
                    (w.viewport_size().height - margin * 2. - anchor.y - offset)
                        .max(rpx(CONTROL_H).to_pixels(w.rem_size())),
                );
            for item in rows {
                menu = menu.item(item);
            }
            menu.max_w(
                rpx(MODAL_W_SM)
                    .to_pixels(w.rem_size())
                    .min(w.viewport_size().width - margin * 2.),
            )
        });
        let weak = state.downgrade();
        let focus = return_focus.clone();
        window
            .subscribe(
                &popup,
                cx,
                move |popup, _: &gpui::DismissEvent, window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.popup = None;
                        if popup.focus_handle(cx).contains_focused(window, cx) {
                            focus.focus(window, cx);
                        }
                        cx.notify();
                    });
                },
            )
            .detach();
        popup.focus_handle(cx).focus(window, cx);
        state.update(cx, |this, cx| {
            this.popup = Some(popup);
            cx.notify();
        });
    };
    let open_key = std::rc::Rc::new(open);
    let click = open_key.clone();
    super::header_button(
        "session-project-menu",
        format!("Project and checkout, {project}"),
    )
    .debug_selector(|| "session-project-menu".into())
    .track_focus(&focus)
    .aria_expanded(current.is_some())
    .relative()
    .w_auto()
    .h(rpx(PROJECT_HEIGHT))
    .max_w(rpx(PROJECT_MAX_WIDTH))
    .px(rpx(if compact { SPACE_SM } else { SPACE_LG }))
    .gap(rpx(if compact { SPACE_XS } else { SPACE_MD }))
    .text_size(rpx(TEXT_SMALL))
    .border_1()
    .border_color(c::BORDER())
    .rounded(rpx(RADIUS_GROUP))
    .when(current.is_some(), |d| d.bg(c::BG_HOVER()))
    .focus_visible(|s| s.border_color(c::SEL_RING()))
    .tooltip(|w, cx| components::tooltip("Project and checkout details", w).build(w, cx))
    .child(
        gpui::canvas(move |rect, _, _| bounds.set(rect), |_, (), _, _| {})
            .absolute()
            .inset_0(),
    )
    .child(symbol)
    .when(!compact, |d| {
        d.child(div().min_w_0().truncate().child(project))
    })
    .child(icon("chev-down", ICON_SM, c::FG_DIM()).flex_shrink_0())
    .on_mouse_down(MouseButton::Left, move |_, w, cx| {
        trigger.focus(w, cx);
        cx.stop_propagation();
    })
    .on_click(move |_, w, cx| {
        click(w, cx);
        cx.stop_propagation();
    })
    .on_key_down(move |e, w, cx| {
        if e.keystroke.key == "down" && !e.keystroke.modifiers.modified() {
            open_key(w, cx);
            w.prevent_default();
            cx.stop_propagation();
        }
    })
    .when_some(current, |d, menu| {
        d.child(
            gpui::deferred(
                gpui::anchored()
                    .position_mode(gpui::AnchoredPositionMode::Window)
                    .anchor(gpui::Anchor::TopRight)
                    .position(gpui::point(anchor.x, anchor.y + offset))
                    .snap_to_window_with_margin(margin)
                    .child(
                        div()
                            .debug_selector(|| "session-project-destinations".into())
                            .child(menu),
                    ),
            )
            .with_priority(1),
        )
    })
    .into_any_element()
}
