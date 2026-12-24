//! Route a remote invocation to the retained workflow for its host runtime.
//! Do not change the host window's selection or its composer.
use super::*;
use grove_core::change_description::Scope;
#[derive(Default)]
struct Owners(Vec<gpui::WeakEntity<Sidebar>>);
impl gpui::Global for Owners {}
pub(super) fn register(cx: &mut Context<Sidebar>) {
    let owner = cx.weak_entity();
    if !cx.has_global::<Owners>() {
        cx.set_global(Owners::default());
    }
    let owners = &mut cx.global_mut::<Owners>().0;
    owners.retain(|o| o.upgrade().is_some());
    owners.push(owner);
}

pub(crate) fn start(
    runtime: &Entity<Runtime>,
    source: SessionId,
    review: bool,
    scope: Scope,
    cx: &mut App,
) -> Result<SessionId, String> {
    let sidebar = cx
        .try_global::<Owners>()
        .and_then(|owners| {
            owners
                .0
                .iter()
                .filter_map(gpui::WeakEntity::upgrade)
                .find(|sidebar| sidebar.read(cx).runtime == *runtime)
        })
        .ok_or("No host workspace window available")?;
    let saved = runtime
        .read(cx)
        .registry
        .read(cx)
        .codex(source)
        .ok_or("Session unavailable")?
        .read(cx)
        .state
        .saved
        .clone();
    sidebar.update(cx, |this, cx| {
        if review {
            let previous = (this.reviews.open.clone(), this.reviews.focus_pending);
            let result =
                this.begin_retained_review(saved.cwd.clone(), scope, Some((source, saved)), cx);
            (this.reviews.open, this.reviews.focus_pending) = previous;
            result
        } else {
            let previous = (
                this.descriptions.open.clone(),
                this.descriptions.focus_pending,
            );
            let result = this.begin_retained_description(
                saved.cwd.clone(),
                scope,
                Some((source, saved)),
                cx,
            );
            (this.descriptions.open, this.descriptions.focus_pending) = previous;
            result
        }
    })
}
