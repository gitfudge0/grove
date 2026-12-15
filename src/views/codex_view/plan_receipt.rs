//! Display-only receipts. Only the owning host verifies the approval journal.
use super::{action_key, c, codex, rpx, transcript_action, CodexView};
use crate::views::{
    components,
    tokens::{ICON_MD, ICON_SM, SPACE_LG, SPACE_SM, TEXT_SMALL, TEXT_TITLE},
};
use gpui::{
    div, prelude::*, Anchor, Context, Entity, Focusable, SharedString, Subscription, Window,
};
use gpui_component::{
    menu::{PopupMenu, PopupMenuItem},
    popover::Popover,
};
use serde_json::Value;

pub(super) struct ReceiptMenu {
    pub id: String,
    popup: Entity<PopupMenu>,
    _dismiss: Subscription,
}

pub(super) struct Receipt<'a> {
    title: &'a str,
    revision: &'a str,
    target: Option<Destination<'a>>,
}

enum Destination<'a> {
    Local(&'a grove_core::visuals::Reference),
    Remote(&'a str),
}

impl CodexView {
    pub(super) fn plan_receipt<'a>(
        &self,
        state: &'a codex::Snapshot,
        item: &'a Value,
        text: &str,
    ) -> Option<Receipt<'a>> {
        if item["type"] != "userMessage" {
            return None;
        }
        if self.remote_target.is_some() {
            let receipt = &item["groveApproval"];
            return Some(Receipt {
                title: receipt["title"].as_str()?,
                revision: receipt["revision"].as_str()?,
                target: receipt["artifact"].as_str().map(Destination::Remote),
            });
        }
        let plan = state.saved.rich_plans.approval_for_payload(text)?;
        Some(Receipt {
            title: &plan.document.title,
            revision: &plan.document.revision_id,
            target: plan.publication.as_ref().map(Destination::Local),
        })
    }

    pub(super) fn render_plan_receipt(
        &self,
        receipt: &Receipt<'_>,
        index: usize,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let title = || {
            div()
                .flex_1()
                .min_w_0()
                .text_color(c::FG())
                .text_size(rpx(TEXT_TITLE))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(receipt.title.to_owned())
        };
        let view = cx.entity_id();
        let open = || {
            components::focusable_inline_disclosure(
                ("approval-view-plan", index),
                format!("Open plan {}", receipt.title),
            )
            .debug_selector(move || format!("plan-approval-open-{index}"))
            .w_full()
            .h_auto()
            .gap(rpx(SPACE_LG))
            .focus_visible(|style| style.bg(c::BG_HOVER()))
            .child(title())
            .child(div().text_size(rpx(TEXT_SMALL)).child("Open plan"))
            .child(crate::icons::icon("zen", ICON_SM, c::FG_DIM()))
        };
        let line = match receipt.target {
            Some(Destination::Local(reference)) => {
                let reference = reference.clone();
                let html = self.html.clone();
                open()
                    .on_click(move |_, window, cx| {
                        html.update(cx, |html, cx| html.open_published(&reference, window, cx));
                    })
                    .into_any_element()
            }
            Some(Destination::Remote(id)) => {
                let available =
                    self.remote
                        .as_ref()
                        .and_then(|r| r.upgrade())
                        .is_some_and(|remote| {
                            let (rows, opening) = remote.read(cx).transcript_artifacts(view);
                            opening.as_deref() != Some(id)
                                && rows.values().flatten().any(|r| r.id == id)
                        });
                if available {
                    let id = id.to_owned();
                    open()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(remote) = &this.remote {
                                let _ = remote.update(cx, |panel, cx| {
                                    panel.open_transcript_artifact(view, id.clone(), cx)
                                });
                            }
                        }))
                        .into_any_element()
                } else {
                    div().flex().child(title()).into_any_element()
                }
            }
            None => div().flex().child(title()).into_any_element(),
        };
        div()
            .debug_selector(move || format!("plan-approval-receipt-{index}"))
            .flex()
            .flex_col()
            .gap(rpx(SPACE_SM))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(rpx(SPACE_LG))
                    .text_size(rpx(TEXT_SMALL))
                    .child(crate::icons::icon(
                        "status-success",
                        ICON_MD,
                        c::STATUS_SUCCESS(),
                    ))
                    .child(
                        div()
                            .text_color(c::STATUS_SUCCESS())
                            .child("You approved this plan"),
                    )
                    .child(
                        div()
                            .text_color(c::FG_DIM())
                            .child(format!("Revision {}", receipt.revision)),
                    ),
            )
            .child(line)
    }

    pub(super) fn receipt_overflow(
        &mut self,
        index: usize,
        id: &str,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let menu = self
            .receipt_menu
            .as_ref()
            .filter(|menu| menu.id == id)
            .map(|menu| menu.popup.clone());
        let owner = cx.entity().downgrade();
        let keyboard_id = id.to_owned();
        let pointer_id = id.to_owned();
        let focus = self.ensure_control_focus(&format!("{key}:more"), window, cx);
        let trigger = transcript_action(
            ("receipt-more", index),
            "More message actions",
            false,
            window,
            cx,
        )
        .icon(
            gpui_component::Icon::default()
                .path("icons/more.svg")
                .size(rpx(ICON_MD)),
        )
        .icon_only()
        .with_focus_handle(focus)
        .debug_selector(move || format!("plan-approval-more-{index}"))
        .on_key_down(
            cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                if action_key(event) {
                    this.set_receipt_menu(&keyboard_id, true, window, cx);
                    cx.stop_propagation();
                }
            }),
        );
        Popover::new(SharedString::from(format!("receipt-menu-{id}")))
            .anchor(Anchor::TopRight)
            .appearance(false)
            .overlay_closable(false)
            .open(menu.is_some())
            .on_open_change(move |open, window, cx| {
                let _ = owner.update(cx, |view, cx| {
                    view.set_receipt_menu(&pointer_id, *open, window, cx)
                });
            })
            .trigger(trigger)
            .content(move |_, _, _| {
                menu.clone()
                    .map_or_else(|| div().into_any_element(), IntoElement::into_any_element)
            })
    }

    fn set_receipt_menu(
        &mut self,
        id: &str,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.receipt_menu.as_ref().is_some_and(|menu| menu.id == id) == open {
            return;
        }
        self.receipt_menu = None;
        if open {
            let key = format!("approval-details-{id}");
            let label = if self.expanded.contains(&key) {
                "Hide sent message"
            } else {
                "View sent message"
            };
            let owner = cx.entity().downgrade();
            let popup = PopupMenu::build(window, cx, move |menu, window, _| {
                components::dropdown_menu(menu, window).item(PopupMenuItem::new(label).on_click(
                    move |_, _, cx| {
                        let _ = owner.update(cx, |view, cx| view.toggle_expansion(&key, cx));
                    },
                ))
            });
            let dismiss =
                cx.subscribe_in(&popup, window, |view, _, _: &gpui::DismissEvent, _, cx| {
                    view.receipt_menu = None;
                    cx.notify();
                });
            popup.focus_handle(cx).focus(window, cx);
            self.receipt_menu = Some(ReceiptMenu {
                id: id.to_owned(),
                popup,
                _dismiss: dismiss,
            });
        }
        cx.notify();
    }
}
