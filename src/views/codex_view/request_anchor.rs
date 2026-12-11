//! Focus and scroll anchors for provider request cards.
use gpui::{App, FocusHandle, ScrollAnchor, ScrollHandle};

#[derive(Clone)]
pub(super) struct RequestAnchor {
    pub(super) focus: FocusHandle,
    pub(super) scroll: ScrollAnchor,
}

impl RequestAnchor {
    pub(super) fn new(scroll: &ScrollHandle, cx: &mut App) -> Self {
        Self {
            focus: cx.focus_handle(),
            scroll: ScrollAnchor::for_handle(scroll.clone()),
        }
    }
}
