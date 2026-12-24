//! The two ends of pairing share a centered illustration, title and instructions.
use super::*;
use crate::views::components::{description_icon, question_choice};

pub(super) const MARK_SIDE: f32 = 36.;
const ART_W: f32 = 210.;
const ART_H: f32 = 92.;
const ROW_PAD: f32 = 14.;
const GUIDE_W: f32 = 330.;
const GUIDE_TITLE: f32 = 22.;
const GUIDE_LINE: f32 = 30.;

pub(super) fn stack() -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(rpx(SPACE_3XL))
        .line_height(rpx(SPACE_20))
}
pub(super) fn center() -> Div {
    row().justify_center()
}
pub(super) fn footer() -> Div {
    row()
        .mt(rpx(SPACE_LG))
        .pt(rpx(SPACE_2XL))
        .border_t_1()
        .border_color(c::BORDER())
}
pub(super) fn caption(glyph: &'static str, text: impl Into<String>) -> Div {
    div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(rpx(SPACE_SM))
        .child(icon(glyph, ICON_MD, c::FG_DIM()))
        .child(note(text).min_w_0())
}
pub(crate) fn guide(host: bool, title: impl Into<String>, detail: &str) -> Div {
    let path = if host {
        "computers/desktop.svg"
    } else {
        "computers/laptop.svg"
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .text_center()
        .gap(rpx(SPACE_SM))
        .mb(rpx(SPACE_SM))
        .child(gpui::img(path).w(rpx(ART_W)).h(rpx(ART_H)).flex_shrink_0())
        .child(
            heading(title)
                .mt(rpx(SPACE_SM))
                .text_size(rpx(GUIDE_TITLE))
                .line_height(rpx(GUIDE_LINE))
                .max_w_full(),
        )
        .child(
            note(detail)
                .min_h(rpx(SPACE_20 * 2.))
                .text_size(rpx(TEXT_TITLE))
                .max_w(rpx(GUIDE_W))
                .w_full(),
        )
}
pub(super) fn summary(
    glyph: &'static str,
    title: impl Into<String>,
    detail: impl Into<String>,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(rpx(SPACE_XL))
        .child(icon(glyph, ICON_LG, c::MAGENTA()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(heading(title).text_size(rpx(TEXT_TITLE + SPACE_XS)))
                .child(note(detail)),
        )
}
pub(super) fn group() -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(rpx(RADIUS_PREFERENCE))
        .overflow_hidden()
        .bg(c::FIELD_FILL())
}
pub(super) fn info(
    mark: impl IntoElement,
    title: impl Into<String>,
    detail: impl Into<String>,
) -> Div {
    div()
        .flex()
        .items_center()
        .px(rpx(SPACE_3XL))
        .py(rpx(ROW_PAD))
        .gap(rpx(SPACE_2XL))
        .child(mark)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(heading(title))
                .child(note(detail)),
        )
}
pub(super) fn scope_details(workspace: String, scope: &str) -> Div {
    let tile = |glyph| {
        description_icon(icon(glyph, ICON_LG, c::MAGENTA()))
            .size(rpx(MARK_SIDE))
            .bg(c::BG_HOVER())
    };
    group()
        .child(info(tile("folder"), workspace, "Shared workspace"))
        .child(
            info(tile("wifi"), scope, "Paired computers can reconnect.")
                .border_t_1()
                .border_color(c::BORDER()),
        )
}
pub(super) fn permissions(selected: Access, cx: &Context<Machines>) -> Div {
    let mut rows = group();
    let full =
        "Control agents, edit files, run commands and use Git and terminals with your permissions.";
    for (access, detail) in [
        (Access::View, "Read shared sessions without making changes."),
        (
            Access::Agents,
            "Start and control agents that can edit files and run commands.",
        ),
        (Access::Development, full),
    ] {
        let id = gpui::SharedString::from(format!("grant-{access:?}"));
        let choice = question_choice(
            id,
            access_name(access).into(),
            detail.into(),
            false,
            access == selected,
        );
        rows = rows.child(
            choice
                .items_center()
                .gap(rpx(SPACE_2XL))
                .px(rpx(SPACE_3XL))
                .py(rpx(ROW_PAD))
                .border_0()
                .rounded_none()
                .when(access == Access::View, |r| {
                    r.rounded_t(rpx(RADIUS_PREFERENCE))
                })
                .when(access == Access::Development, |r| {
                    r.rounded_b(rpx(RADIUS_PREFERENCE))
                })
                .when(access != Access::View, |r| {
                    r.border_t_1().border_color(c::BORDER())
                })
                .bg(if access == selected {
                    c::BG_HL()
                } else {
                    c::FIELD_FILL()
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.invite_access = access;
                    cx.notify();
                })),
        );
    }
    rows
}
pub(super) fn waiting(verified: bool, cx: &App) -> Div {
    let mut page = stack();
    if verified {
        let instructions = "Return to the computer that showed the code. Choose an access level and approve the request.";
        page = page
            .child(guide(false, "Waiting for approval", instructions))
            .child(
                group()
                    .child(info(
                        status::mark("code-verified", StatusKind::Success, ICON_LG, cx),
                        "Code verified",
                        "The pairing code was accepted.",
                    ))
                    .child(
                        info(
                            status::mark("approval", StatusKind::Working, ICON_LG, cx),
                            "Approval pending",
                            "Keep this window open.",
                        )
                        .border_t_1()
                        .border_color(c::BORDER()),
                    ),
            );
    } else {
        page = page
            .child(guide(
                false,
                "Finding computer…",
                "Keep Grove open on both computers.",
            ))
            .child(center().child(status::label(
                "checking-code",
                StatusKind::Working,
                "Checking pairing code",
                ICON_MD,
                cx,
            )));
    }
    page
}
