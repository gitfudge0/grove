//! Publication images share inspection controls with reply images, but never
//! resolve a file path or inherit the checkout-file permission gate.
use super::*;
use crate::remote::artifacts::Row;
use grove_core::visuals::Reference;

pub(super) enum Screenshot {
    Local(Box<Reference>),
    Remote(String),
}

impl State {
    pub(in crate::views::codex_view) fn retain_remote(
        &mut self,
        rows: &HashMap<String, Vec<Row>>,
        cx: &App,
    ) {
        if self.screenshots.is_empty() {
            return;
        }
        let ids: std::collections::HashSet<_> = rows
            .values()
            .flatten()
            .filter(|r| r.screenshot)
            .map(|r| r.id.as_str())
            .collect();
        self.screenshots.retain(|id, _| ids.contains(id.as_str()));
        if self.viewer.as_ref().is_some_and(|viewer| {
            let gallery = &viewer.read(cx).gallery;
            matches!(gallery.read(cx).screenshot, Some(Screenshot::Remote(_)))
                && !self.screenshots.values().any(|g| g == gallery)
        }) {
            self.viewer = None;
        }
    }

    pub(in crate::views::codex_view) fn remote_screenshot(
        &mut self,
        row: &Row,
        cx: &mut Context<CodexView>,
    ) -> Entity<Gallery> {
        self.screenshots
            .entry(row.id.clone())
            .or_insert_with(|| {
                Gallery::screenshot(
                    cx.weak_entity(),
                    row.title.clone(),
                    Screenshot::Remote(row.id.clone()),
                    cx,
                )
            })
            .clone()
    }
}

impl Gallery {
    #[cfg(all(test, target_os = "linux"))]
    pub(in crate::views) fn ready(&self) -> bool {
        matches!(self.slots[0].state, Load::Ready(..))
    }

    pub(in crate::views) fn publication(
        owner: WeakEntity<CodexView>,
        reference: &Reference,
        cx: &mut App,
    ) -> Entity<Self> {
        Self::screenshot(
            owner,
            reference.title.clone(),
            Screenshot::Local(Box::new(reference.clone())),
            cx,
        )
    }

    fn screenshot(
        owner: WeakEntity<CodexView>,
        title: String,
        source: Screenshot,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| Self {
            owner,
            screenshot: Some(source),
            index: 0,
            slots: vec![Slot {
                ordinal: 0,
                spec: Preview {
                    start: 0,
                    end: 0,
                    path: String::new(),
                    source: String::new(),
                    alt: title,
                },
                focus: cx.focus_handle(),
                can_open: false,
                state: Load::Idle,
                source_error: None,
            }],
            selected: 0,
            width: 0.,
        })
    }

    pub(super) fn fetch_screenshot(
        &self,
        full: bool,
        cx: &App,
    ) -> Option<gpui::Task<Result<Vec<u8>, String>>> {
        let owner = self.owner.upgrade()?;
        let view = owner.read(cx);
        match self.screenshot.as_ref()? {
            Screenshot::Local(reference)
                if view.remote.is_none() && view.remote_target.is_none() =>
            {
                let reference = reference.clone();
                Some(
                    cx.background_executor()
                        .spawn(async move { grove_core::visuals::screenshot(&reference, full) }),
                )
            }
            Screenshot::Remote(id) => {
                let panel = view.remote.as_ref()?.upgrade()?;
                let executor = cx.background_executor();
                let request =
                    panel
                        .read(cx)
                        .publication_screenshot(owner.entity_id(), id, full, executor)?;
                Some(executor.spawn(request))
            }
            _ => None,
        }
    }

    pub(super) fn screenshot_pending(&self, cx: &Context<Self>) -> AnyElement {
        let owner = cx.weak_entity();
        let ratio = match &self.screenshot {
            Some(Screenshot::Local(reference)) => {
                let p = &reference.presentation;
                p.width.max(1) as f32 / p.height.max(1) as f32
            }
            _ => 1.5,
        };
        // Request bytes only when this placeholder reaches the scroll viewport.
        div()
            .w_full()
            .max_h(rpx(SCREENSHOT_HEIGHT))
            .aspect_ratio(ratio)
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .child(grove_core::visuals::PREPARING)
            .child(
                gpui::canvas(
                    move |bounds, w, cx| {
                        if bounds.intersects(&w.content_mask().bounds) {
                            let _ = owner.update(cx, |gallery, cx| gallery.request(0, cx));
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::codex_view::tests::fixture;

    #[gpui::test]
    fn screenshot_inspection_expires_with_its_remote_row(cx: &mut gpui::TestAppContext) {
        let (view, cx, _, _) = fixture(cx);
        let row = Row {
            id: "revision-one".into(),
            group: "proposal".into(),
            title: "Design".into(),
            kind: "Document".into(),
            anchor: Some("message".into()),
            delivery_links: vec![],
            is_plan: true,
            plan_label: Some("Revision 1".into()),
            screenshot: true,
            updated_at: 0,
            extension: None,
        };
        cx.update(|window, cx| {
            let gallery = view.update(cx, |view, cx| {
                let previews = &mut view.agent_previews;
                previews.authorization(Some(false));
                previews.remote_screenshot(&row, cx)
            });
            gallery.update(cx, |group, cx| {
                assert!(!group.slots[0].can_open);
                group.slots[0].state =
                    decoded(include_bytes!("../../../../assets/icon/32x32.png").to_vec()).unwrap();
                group.inspect(0, window, cx);
            });
            view.update(cx, |view, cx| {
                let previews = &mut view.agent_previews;
                previews.retain_remote(&HashMap::from([("message".into(), vec![row.clone()])]), cx);
                assert!(previews.viewer.is_some());
                assert_eq!(previews.remote_screenshot(&row, cx), gallery);
                let replacement = Row {
                    id: "revision-two".into(),
                    ..row
                };
                previews.retain_remote(&HashMap::from([("message".into(), vec![replacement])]), cx);
                assert!(previews.viewer.is_none());
                assert!(previews.screenshots.is_empty());
            });
        });
    }
}
