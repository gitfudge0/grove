//! Checkout-owned reviews. Every run and freshness check retains its source key.
use super::*;
use crate::views::{
    components::transcript_action,
    status::{self, StatusKind},
};
use gpui_component::Disableable;
use grove_core::{
    change_description::Scope,
    change_review::{self as domain, Review},
    commit_agent::CommitControl,
    review_skill::ScopePreference,
};
use std::sync::Arc;

#[path = "change_review_session.rs"]
mod session;

const READER_TOOLBAR_INSET: f32 = CHROME_CONTROL_H * 3. + SPACE_LG * 2. + SPACE_20 * 2.;
const REVIEW_WIDTH: f32 = 700.;
const FRESHNESS_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Key {
    owner: String,
    pub(super) path: String,
    scope: String,
}
#[derive(Default)]
pub(super) struct Reviews {
    entries: HashMap<Key, Entry>,
    pub(super) open: Option<Key>,
    scopes: HashMap<(String, String), Scope>,
    revision: u64,
    focus: Option<FocusHandle>,
    return_focus: Option<FocusHandle>,
    pub(super) focus_pending: bool,
    sessions: HashMap<SessionId, gpui::Subscription>,
    hydrated: HashSet<(SessionId, String)>,
    linked: HashMap<SessionId, Key>,
    #[cfg(test)]
    store_root: Option<std::path::PathBuf>,
}
#[derive(Default)]
struct Entry {
    scope: Option<Scope>,
    session: Option<SessionId>,
    controller: Option<Entity<crate::views::change_session::ChangeSession<Review>>>,
    saving: bool,
    result: Option<Arc<Review>>,
    run: u64,
    cancel: Option<Arc<CommitControl>>,
    resolving: bool,
    error: Option<String>,
    freshness: Option<Result<bool, String>>,
    checked_at: Option<Instant>,
    checking: bool,
    scroll: ScrollHandle,
}

fn owner(selection: &Option<Selection>) -> String {
    format!("{selection:?}")
}
fn key(selection: &Option<Selection>, path: &str, scope: &Scope) -> Key {
    Key {
        owner: owner(selection),
        path: path.into(),
        scope: match scope {
            Scope::Local => "local".into(),
            Scope::PullRequest { url } => url.clone(),
        },
    }
}
fn action(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    glyph: &str,
    window: &Window,
    cx: &App,
) -> gpui_component::button::Button {
    let id: SharedString = id.into();
    let debug_id = id.to_string();
    transcript_action(id, label, false, window, cx)
        .debug_selector(move || debug_id.clone())
        .icon(
            gpui_component::Icon::default()
                .path(SharedString::from(format!("icons/{glyph}.svg")))
                .size(rpx(ICON_SM)),
        )
}
impl Sidebar {
    pub(super) fn hide_review(&mut self) {
        self.reviews.open = None;
    }
    pub(super) fn review_is_open(&self, cx: &App) -> bool {
        let targets = self.checkout_targets(cx);
        let selected = super::checkout_panel::selected_checkout(
            &targets,
            self.checkout_panel.chosen_root.as_deref(),
        );
        self.reviews.open.as_ref().is_some_and(|key| {
            if key.owner == owner(&self.selection) && self.linked_review_key().as_ref() == Some(key)
            {
                return true;
            }
            key.owner == owner(&self.selection)
                && selected.as_ref().is_some_and(|(_, path)| path == &key.path)
        })
    }
    pub(super) fn close_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.reviews.open.clone() {
            if let Some(entry) = self.reviews.entries.get_mut(&key) {
                // A read-only PR lookup may finish, but leaving must not start a model run later.
                entry.resolving = false;
            }
        }
        self.reviews.open = None;
        if let Some(source) = self.reviews.return_focus.take() {
            source.focus(window, cx);
        } else if let Some(Selection::Session(id)) = self.selection {
            if let Some(view) = self.codex_views.get(&id) {
                view.focus_handle(cx).focus(window, cx);
            } else {
                self.focus.focus(window, cx);
                self.pending_canvas_focus = Some(id);
            }
        }
        cx.notify();
    }
    fn review_command_source(
        &self,
        preference: &ScopePreference,
        cx: &App,
    ) -> Result<(String, Option<Scope>), String> {
        let linked = self.linked_review_key();
        if *preference == ScopePreference::Current {
            if let Some(target) = &linked {
                if let Some(scope) = self
                    .reviews
                    .entries
                    .get(target)
                    .and_then(|e| e.scope.clone())
                {
                    return Ok((target.path.clone(), Some(scope)));
                }
            }
        }
        let targets = self.checkout_targets(cx);
        let path = super::checkout_panel::selected_checkout(
            &targets,
            self.checkout_panel.chosen_root.as_deref(),
        )
        .map(|(_, path)| path)
        .or_else(|| linked.map(|target| target.path))
        .ok_or("Select a checkout before reviewing changes.")?;
        let scope = match preference {
            ScopePreference::Local => Some(Scope::Local),
            ScopePreference::PullRequest => None,
            ScopePreference::PullRequestUrl(url) => Some(Scope::PullRequest { url: url.clone() }),
            ScopePreference::Current => match self
                .reviews
                .scopes
                .get(&(owner(&self.selection), path.clone()))
            {
                Some(Scope::PullRequest { .. }) => None,
                _ => Some(Scope::Local),
            },
        };
        Ok((path, scope))
    }
    pub(super) fn invoke_review_skill(
        &mut self,
        preference: ScopePreference,
        source: FocusHandle,
        cx: &mut Context<Self>,
    ) {
        let (path, scope) = match self.review_command_source(&preference, cx) {
            Ok(source) => source,
            Err(error) => {
                self.review_error(error, cx);
                return;
            }
        };
        self.files_active = false;
        self.checkout_panel.side_chat_owner = None;
        if let Some(scope) = scope {
            if matches!(scope, Scope::Local) && preference != ScopePreference::PullRequest {
                self.reviews
                    .scopes
                    .insert((owner(&self.selection), path.clone()), scope.clone());
            }
            self.start_review_conversation(path, scope, Some(source), cx);
            return;
        }
        // Resolve the attached PR independently of the visibility and cached loading state of Checkout.
        let mut resolving_key = key(&self.selection, &path, &Scope::Local);
        resolving_key.scope = "resolving".into();
        self.reviews.revision = self.reviews.revision.wrapping_add(1);
        let run = self.reviews.revision;
        let entry = self
            .reviews
            .entries
            .entry(resolving_key.clone())
            .or_default();
        entry.run = run;
        entry.resolving = true;
        entry.error = None;
        self.dismiss_description();
        self.files_active = false;
        self.reviews.open = Some(resolving_key.clone());
        self.reviews.return_focus = Some(source.clone());
        self.reviews.focus_pending = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let target = path.clone();
            let result: Result<Option<grove_core::checkout_pr::PullRequest>, String> = cx.background_spawn(async move {
                let state = grove_core::checkout_git::inspect(std::path::Path::new(&target))?;
                let pr = grove_core::checkout_pr::inspect(std::path::Path::new(&target), &state)?;
                if grove_core::checkout_git::inspect(std::path::Path::new(&target))?.target_identity() != state.target_identity() {
                    return Err("Checkout changed while resolving its pull request. Run the skill again.".into());
                }
                Ok(pr)
            }).await;
            let _ = this.update(cx, |this, cx| {
                let active = this.reviews.open.as_ref() == Some(&resolving_key) && this.reviews.entries.get(&resolving_key).is_some_and(|entry| entry.run == run && entry.resolving);
                if !active { return; }
                let targets = this.checkout_targets(cx);
                let still_selected = owner(&this.selection) == resolving_key.owner && super::checkout_panel::selected_checkout(&targets, this.checkout_panel.chosen_root.as_deref()).is_some_and(|(_, current)| current == path);
                let scope: Result<Scope, String> = match result {
                    Ok(Some(pr)) if still_selected => Ok(Scope::PullRequest { url: pr.url }),
                    Ok(None) if still_selected => Err("This checkout has no attached PR. Run /review local to review local edits.".into()),
                    Ok(_) => Err("Checkout selection changed. Run the skill again in its intended checkout.".into()),
                    Err(error) => Err(error),
                };
                if let Some(entry) = this.reviews.entries.get_mut(&resolving_key) { entry.resolving = false; if let Err(error) = &scope { entry.error = Some(error.clone()); } }
                if let Ok(scope) = scope {
                    this.reviews.scopes.insert((resolving_key.owner.clone(), path.clone()), scope.clone());
                    this.start_review_conversation(path, scope, Some(source), cx);
                }
                cx.notify();
            });
        }).detach();
    }
    fn review_error(&self, error: impl Into<String>, cx: &mut Context<Self>) {
        self.runtime
            .read(cx)
            .toast
            .clone()
            .update(cx, |toast, cx| toast.set_error(error.into(), cx));
    }
    fn begin_review(
        &mut self,
        path: String,
        scope: Scope,
        source: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) {
        if let Some(target) = self.linked_review_key() {
            if target.path == path
                && self
                    .reviews
                    .entries
                    .get(&target)
                    .and_then(|e| e.scope.as_ref())
                    == Some(&scope)
            {
                self.run_review(&target, cx);
                return;
            }
        }
        self.start_review_conversation(path, scope, source, cx);
    }
    fn cancel_review(&mut self, key: &Key, cx: &mut Context<Self>) {
        if let Some(entry) = self.reviews.entries.get(key) {
            if !entry.saving {
                if let Some(controller) = entry.controller.clone() {
                    controller.update(
                        cx,
                        crate::views::change_session::ChangeSession::<Review>::cancel,
                    );
                }
            }
        }
    }
    fn check_review(&mut self, key: &Key, cx: &mut Context<Self>) {
        let interval = if self.window_active {
            FRESHNESS_INTERVAL
        } else {
            Duration::from_mins(1)
        };
        let Some(entry) = self.reviews.entries.get_mut(key) else {
            return;
        };
        if entry.cancel.is_some()
            || entry.checking
            || entry.checked_at.is_some_and(|t| t.elapsed() < interval)
        {
            return;
        }
        let Some(review) = entry.result.clone() else {
            return;
        };
        entry.checking = true;
        let run = entry.run;
        let key = key.clone();
        cx.spawn(async move |this, cx| {
            let path = key.path.clone();
            let expected_result = review.clone();
            let result = cx
                .background_spawn(async move {
                    domain::is_current_for_poll(std::path::Path::new(&path), &review)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(entry) = this.reviews.entries.get_mut(&key).filter(|entry| {
                    entry.run == run
                        && entry
                            .result
                            .as_ref()
                            .is_some_and(|current| Arc::ptr_eq(current, &expected_result))
                }) {
                    entry.checking = false;
                    entry.checked_at = Some(Instant::now());
                    entry.freshness = Some(result);
                    cx.notify();
                }
            });
            cx.background_executor().timer(interval).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
    pub(super) fn review_document_status(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<Result<bool, String>> {
        let key = self.linked_review_key()?;
        self.check_review(&key, cx);
        self.reviews.entries.get(&key)?.freshness.clone()
    }
    pub(super) fn review_document(
        &self,
    ) -> Option<(
        SessionId,
        grove_core::change_artifacts::ResultDocument,
        bool,
    )> {
        let linked = self.linked_review_key();
        let key = self.reviews.open.as_ref().or(linked.as_ref())?;
        let entry = self.reviews.entries.get(key)?;
        let open = self.reviews.open.as_ref() == Some(key)
            && entry.cancel.is_none()
            && entry.error.is_none();
        Some((
            entry.session?,
            grove_core::change_artifacts::ResultDocument::Review(entry.result.clone()?),
            open,
        ))
    }
    pub(super) fn selected_review_artifact(&self) -> Option<usize> {
        let target = self.linked_review_key()?;
        let result = self.reviews.entries.get(&target)?.result.as_ref()?;
        Some(Arc::as_ptr(result) as usize)
    }

    fn review_target(&self, path: &str, scope: &Scope) -> Key {
        self.linked_review_key()
            .filter(|target| {
                target.path == path
                    && self
                        .reviews
                        .entries
                        .get(target)
                        .and_then(|entry| entry.scope.as_ref())
                        == Some(scope)
            })
            .unwrap_or_else(|| key(&self.selection, path, scope))
    }

    pub(super) fn review_tool_state(
        &mut self,
        path: &str,
        local: bool,
        live: Option<Scope>,
        cx: &mut Context<Self>,
    ) -> Option<super::change_tools::ChangeToolState> {
        let retained = self
            .linked_review_key()
            .filter(|target| target.path == path)
            .and_then(|target| self.reviews.entries.get(&target))
            .and_then(|entry| entry.scope.clone())
            .filter(|scope| matches!(scope, Scope::Local) == local);
        let available = live.is_some();
        let scope = live.or(retained)?;
        let target = self.review_target(path, &scope);
        self.check_review(&target, cx);
        let entry = self.reviews.entries.get(&target);
        let saved = entry.is_some_and(|entry| entry.result.is_some());
        let busy = entry.is_some_and(|entry| entry.cancel.is_some() || entry.resolving);
        if !available && !saved && !busy {
            return None;
        }
        let status = if busy {
            Some((StatusKind::Working, "Reviewing changes…"))
        } else if entry.is_some_and(|entry| entry.error.is_some()) {
            Some((StatusKind::Failed, "Review failed"))
        } else if entry.is_some_and(|entry| matches!(entry.freshness, Some(Ok(false)))) {
            Some((StatusKind::Warning, "Review out of date"))
        } else if entry.is_some_and(|entry| matches!(entry.freshness, Some(Err(_)))) {
            Some((StatusKind::Warning, "Review freshness unavailable"))
        } else {
            None
        };
        Some(super::change_tools::ChangeToolState {
            scope,
            label: if busy {
                "Open review progress"
            } else if saved {
                "Open review"
            } else {
                "Review changes"
            },
            status,
        })
    }

    pub(super) fn open_review_tool(
        &mut self,
        path: String,
        scope: Scope,
        source: FocusHandle,
        cx: &mut Context<Self>,
    ) {
        let target = self.review_target(&path, &scope);
        let existing = self.reviews.entries.get(&target).is_some_and(|entry| {
            entry.result.is_some() || entry.cancel.is_some() || entry.resolving
        });
        self.files_active = false;
        self.checkout_panel.side_chat_owner = None;
        if existing {
            self.retry_change_publication(
                self.reviews
                    .entries
                    .get(&target)
                    .and_then(|entry| entry.session),
            );
            self.reload_review_result(&target, cx);
            self.dismiss_description();
            self.reviews.return_focus = Some(source);
            self.reviews.open = Some(target);
            self.reviews.focus_pending = true;
            cx.notify();
        } else {
            self.start_review_conversation(path, scope, Some(source), cx);
        }
    }
    pub(super) fn render_review(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(key) = self.reviews.open.clone() else {
            return div().into_any_element();
        };
        super::super::mermaid::set_context(Some(cx.entity_id()), window, cx);
        self.check_review(&key, cx);
        let focus = self
            .reviews
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        if self.reviews.focus_pending {
            focus.focus(window, cx);
            self.reviews.focus_pending = false;
        }
        let Some(entry) = self.reviews.entries.get(&key) else {
            return div().into_any_element();
        };
        let busy = entry.cancel.is_some();
        let mut header = div()
            .flex()
            .items_center()
            .gap(rpx(SPACE_LG))
            .min_h(rpx(APPBAR_TOTAL_H))
            .px(rpx(SPACE_3XL))
            .when(
                self.checkout_panel.toggle_available
                    && (self.checkout_panel.hidden
                        || Self::logical_window_width(window)
                            < super::checkout_panel::CHECKOUT_SIDE_VIEWPORT),
                |header| header.pr(rpx(READER_TOOLBAR_INSET)),
            );
        header = header.child(
            action("review-back", "Conversation", "arrow-left", window, cx)
                .on_click(cx.listener(|this, _, window, cx| this.close_review(window, cx))),
        );
        let label = entry
            .result
            .as_ref()
            .map_or("Review changes".into(), |d| d.snapshot.label.clone());
        header = header.child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c::FG_DIM())
                .text_size(rpx(TEXT_SMALL))
                .child(label),
        );
        let mut body = div()
            .id("review-reader-body")
            .flex()
            .flex_col()
            .gap(rpx(SPACE_LG))
            .w_full()
            .min_w_0()
            .max_w(rpx(REVIEW_WIDTH));
        if entry.resolving {
            body = body.child(status::label(
                "review-resolving",
                StatusKind::Working,
                "Finding the attached pull request…",
                ICON_SM,
                cx,
            ));
        }
        if busy {
            body = body.child(status::label(
                "review-generating",
                StatusKind::Working,
                if entry.saving {
                    "Saving review…"
                } else {
                    "Reading the diff and reviewing changes…"
                },
                ICON_SM,
                cx,
            ));
            let target = key.clone();
            body = body.child(
                action("review-cancel", "Cancel generation", "close", window, cx)
                    .disabled(entry.saving)
                    .on_click(cx.listener(move |this, _, _, cx| this.cancel_review(&target, cx))),
            );
        }
        if let Some(error) = &entry.error {
            body = body.child(status::label(
                "review-error",
                if error.to_lowercase().contains("cancel") {
                    StatusKind::Canceled
                } else {
                    StatusKind::Failed
                },
                error.clone(),
                ICON_SM,
                cx,
            ));
            if !busy && entry.scope.is_some() {
                let path = key.path.clone();
                let scope = entry.scope.clone().unwrap_or(Scope::Local);
                body = body.child(
                    action("review-retry", "Retry", "refresh", window, cx).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.begin_review(path.clone(), scope.clone(), None, cx);
                        },
                    )),
                );
            }
        }
        if !busy
            && !entry.resolving
            && entry.result.is_none()
            && entry.error.is_none()
            && entry.controller.is_some()
        {
            let target = key.clone();
            body = body
                .child(
                    div()
                        .text_color(c::FG_DIM())
                        .child("No saved review yet. Generate it from this conversation."),
                )
                .child(
                    action(
                        "review-empty-generate",
                        "Generate review",
                        "diff",
                        window,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.run_review(&target, cx);
                    })),
                );
        }
        if entry.result.is_some() && !busy && entry.error.is_none() {
            body = body.child(status::label(
                "opening-change-artifact",
                StatusKind::Working,
                "Opening artifact…",
                ICON_SM,
                cx,
            ));
        }
        let reader = div()
            .id("review-reader")
            .debug_selector(|| "review-reader".into())
            .size_full()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .track_focus(&focus)
            .child(header)
            .child(
                div()
                    .id("review-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&entry.scroll)
                    .px(rpx(SPACE_20))
                    .py(rpx(SPACE_3XL))
                    .flex()
                    .justify_center()
                    .child(body),
            );
        // Reading/selection is immediate; content replacement uses shared restrained entrance.
        motion::fast(reader, "review-reader-enter", cx)
    }
}

#[cfg(test)]
#[path = "change_review_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "change_review_controls_tests.rs"]
mod controls_tests;
