//! Checkout shortcuts open the saved artifact in its owning conversation.
use super::*;
use grove_core::visuals::Reference;

impl Sidebar {
    pub(super) fn selected_plan_artifacts(&self, cx: &App) -> Vec<Reference> {
        let Some(Selection::Session(id) | Selection::Home(id)) = self.selection else {
            return Vec::new();
        };
        let Some(session) = self.runtime.read(cx).registry.read(cx).codex(id) else {
            return Vec::new();
        };
        if !self.is_zen() {
            return session
                .read(cx)
                .state
                .pending_plans()
                .filter_map(|plan| plan.publication.clone())
                .collect();
        }
        let mut seen = std::collections::HashSet::new();
        let mut plans: Vec<_> = session
            .read(cx)
            .state
            .saved
            .rich_plans
            .revisions
            .iter()
            .rev()
            .filter_map(|plan| {
                let reference = plan.publication.as_ref()?;
                seen.insert(&plan.document.plan_id)
                    .then(|| reference.clone())
            })
            .collect();
        plans.reverse();
        plans
    }

    pub(super) fn render_checkout_plan(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Some(Selection::Session(id) | Selection::Home(id)) = self.selection else {
            return None;
        };
        let plans = self.selected_plan_artifacts(cx);
        if plans.is_empty() {
            return None;
        }
        let mut section = div()
            .id("checkout-plan")
            .debug_selector(|| "checkout-plan".into())
            .flex()
            .flex_col()
            .min_w_0()
            .pb(rpx(SPACE_LG))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(rpx(CONTROL_H + SPACE_LG))
                    .px(rpx(SPACE_3XL))
                    .text_size(rpx(TEXT_SMALL))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(c::FG())
                    .child("Plan"),
            );
        for reference in plans {
            section = section.child(
                super::checkout_panel::checkout_action(
                    format!("checkout-plan-{}", reference.publication_id),
                    reference.title.clone(),
                    false,
                    window,
                    cx,
                )
                .debug_selector(|| "checkout-plan-row".into())
                .icon_only()
                .w_full()
                .min_w_0()
                .px(rpx(SPACE_3XL))
                .gap(rpx(SPACE_SM))
                .child(icon("file", ICON_MD, c::FG_DIM()).flex_shrink_0())
                .child(
                    div()
                        .id("plan-title")
                        .debug_selector(|| "checkout-plan-title".into())
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(rpx(TEXT_BODY))
                        .child(reference.title.clone()),
                )
                .child(icon("chev-right", ICON_MD, c::FG_DIM()).flex_shrink_0())
                .on_click(cx.listener(move |this, _, window, cx| {
                    if matches!(this.selection, Some(Selection::Session(active) | Selection::Home(active)) if active == id) {
                        if let Some(view) = this.codex_views.get(&id) {
                            view.read(cx)
                                .html
                                .clone()
                                .update(cx, |html, cx| html.open_published(&reference, window, cx));
                        }
                    }
                })),
            );
        }
        Some(section.into_any_element())
    }
}
