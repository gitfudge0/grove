//! Conversation chrome shared by local sessions and connected mirrors.
use super::{components, icon, rpx, Destination, Page, TaskProgress};
use crate::{theme as c, views::tokens::*};
use gpui::{div, prelude::*, AnyElement, App, ClickEvent, Div, Window};

pub(crate) mod count_label;
mod location;
pub(crate) use location::Location;
const _: &str = count_label::LAYOUT_HASH;

pub(crate) const LOCAL_COMPUTER: &str = if cfg!(target_os = "macos") {
    "This Mac"
} else {
    "This computer"
};

pub(crate) const COMPACT_WIDTH: f32 = 446.;
pub(crate) const METER_MIN_WIDTH: f32 = 531.;
pub(crate) const STATUS_MIN_WIDTH: f32 = 331.;
const METADATA_WEIGHT: gpui::FontWeight = gpui::FontWeight::MEDIUM;
const TITLE_HEIGHT: f32 = 22.;
const TASK_LINE_HEIGHT: f32 = 18.;
const LINE_GAP: f32 = 1.;
pub(crate) const INLINE_MIN: f32 = 555.;

pub(crate) fn height(width: f32, has_location: bool) -> f32 {
    if has_location && width < INLINE_MIN {
        super::HEADER_H + LINE_GAP + TASK_LINE_HEIGHT
    } else {
        super::HEADER_H
    }
}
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
        provider: grove_core::agent::Agent,
        mut location: Option<gpui::Stateful<Div>>,
        title: AnyElement,
        status: Option<AnyElement>,
        show_tasks: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Div {
        let session = self.destination == Destination::Page(Page::Session);
        let stacked = location.is_some() && self.width < INLINE_MIN;
        let inline = if stacked { None } else { location.take() };
        let lines = div()
            .debug_selector(|| "session-header-lines".into())
            .flex()
            .flex_col()
            .justify_center()
            .flex_1()
            .min_w_0()
            .gap(rpx(LINE_GAP))
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .w_full()
                    .when(status.is_some(), |d| d.h(rpx(TITLE_HEIGHT)))
                    .text_size(rpx(TEXT_TITLE))
                    .text_color(c::FG())
                    .child(title),
            )
            .children(location)
            .when_some(status, |column, status| {
                column.child(
                    div()
                        .debug_selector(|| "session-header-activity".into())
                        .flex()
                        .items_center()
                        .w_full()
                        .min_w_0()
                        .h(rpx(TASK_LINE_HEIGHT))
                        .gap(rpx(SPACE_LG))
                        .text_size(rpx(TEXT_SMALL))
                        .font_weight(METADATA_WEIGHT)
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
                                            .when(inline.is_none(), gpui::Styled::flex_1)
                                            .min_w_0()
                                            .truncate()
                                            .child(step),
                                    )
                                },
                            )
                        })
                        .children(inline),
                )
            });
        div()
            .flex()
            .items_center()
            .flex_1()
            .min_w_0()
            .gap(rpx(SPACE_2XL))
            .child(
                icon(provider.icon_name(), ICON_20, c::FG())
                    .debug_selector(|| "session-header-provider-mark".into())
                    .flex_shrink_0()
                    .when(stacked, |mark| {
                        mark.self_start().mt(rpx((TITLE_HEIGHT - ICON_20) / 2.))
                    }),
            )
            .child(lines)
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
        super::toggle_button(false, label)
            .w_auto()
            .gap(rpx(SPACE_MD))
            .px(rpx(SPACE_MD))
            .text_size(rpx(TEXT_SMALL))
            .text_color(c::FG())
            .whitespace_nowrap()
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
