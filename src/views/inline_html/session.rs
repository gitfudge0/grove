//! Session-scoped HTML ownership, Markdown links, and automatic opening.

use super::super::file_browser::{local_target, FileTarget};
use super::{
    c, expanded, inline_card, local_html_path, markdown_ast, parse, rpx, source_view, AutoOpen,
    DocumentBlock, HashMap, HtmlArtifact, HtmlSession, HtmlUi, MarkdownExtensions, NativeDocument,
    OpenLocalFile, Path, PathBuf, Rc,
};
use crate::views::tokens::{ICON_SM, SPACE_SM, TEXT_SMALL};
use gpui::prelude::{
    FluentBuilder, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled,
};
use gpui::AppContext as _;
use gpui::{div, AnyElement, Context, ScrollHandle, SharedString, Window};
#[cfg(test)]
use gpui::{App, Entity, EntityId};
#[cfg(test)]
use std::collections::HashSet;

impl HtmlSession {
    #[cfg(test)]
    pub(in crate::views) fn artifact_count(&self) -> usize {
        self.artifacts.len()
    }
    #[cfg(test)]
    pub(in crate::views) fn opened_count(&self) -> usize {
        self.opened.values().map(Vec::len).sum()
    }
    #[cfg(test)]
    pub(in crate::views) fn artifact_ids(&self) -> HashSet<EntityId> {
        self.artifacts.values().map(Entity::entity_id).collect()
    }
    #[cfg(test)]
    pub(in crate::views) fn artifact_owners_match(&self, owner: EntityId, cx: &App) -> bool {
        self.artifacts
            .values()
            .all(|artifact| artifact.read(cx).owner == owner)
    }
    pub(in crate::views) fn new(cwd: PathBuf, scroll: ScrollHandle) -> Self {
        Self {
            transcript: None,
            export_owner: String::new(),
            legacy: true,
            historical_reports: HashMap::new(),
            report_readonly: true,
            artifacts: HashMap::new(),
            extensions: HashMap::new(),
            file_focus: HashMap::new(),
            browser_errors: HashMap::new(),
            opened: HashMap::new(),
            cwd,
            roots: Vec::new(),
            scroll,
            paused: Rc::default(),
            auto: AutoOpen::default(),
            delivery_links: std::collections::HashSet::default(),
            delivery_scan: None,
            identity: None,
        }
    }
    pub(in crate::views) fn sync(
        &mut self,
        state: &grove_core::codex::Snapshot,
        cwd: PathBuf,
        paused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if state.saved.visuals.is_empty() {
            self.delivery_scan = None;
            self.delivery_links.clear();
        } else {
            let key = grove_core::artifacts::conversation_artifact_key(&state.saved);
            if self.delivery_scan.as_ref().map(|s| s.0) != Some(key) {
                self.delivery_links.clear();
                let saved = state.saved.clone();
                self.delivery_scan = Some((
                    key,
                    cx.spawn(async move |this, cx| {
                        let links = cx
                            .background_spawn(async move {
                                grove_core::artifacts::remote_artifacts(&saved, true)
                                    .into_iter()
                                    .flat_map(|a| a.delivery_links)
                                    .collect()
                            })
                            .await;
                        let _ = this.update(cx, |session, cx| {
                            if session.delivery_scan.as_ref().map(|s| s.0) == Some(key) {
                                session.delivery_links = links;
                                cx.notify();
                            }
                        });
                    }),
                ));
            }
        }
        let identity = (state.saved.thread_id.clone(), state.cleared_conversations);
        if self
            .identity
            .as_ref()
            .is_some_and(|previous| previous != &identity)
        {
            self.artifacts.clear();
            self.extensions.clear();
            self.file_focus.clear();
            self.browser_errors.clear();
            self.opened.clear();
            self.auto = AutoOpen::default();
            if cx
                .try_global::<HtmlUi>()
                .is_some_and(|ui| ui.owner == Some(cx.entity_id()))
            {
                let ui = cx.global_mut::<HtmlUi>();
                ui.expanded = None;
                ui.owner = None;
                NativeDocument::hide_all();
                cx.refresh_windows();
            }
        }
        let legacy = state.saved.html_policy == grove_core::visuals::HtmlPolicy::Legacy;
        if self.legacy != legacy {
            self.extensions.clear();
            self.legacy = legacy;
        }
        self.historical_reports.clear();
        if legacy {
            for reference in state
                .saved
                .visuals
                .iter()
                .filter(|r| grove_core::artifacts::legacy_reports::is_report(r))
            {
                self.historical_reports
                    .entry(reference.item_id.clone())
                    .or_default()
                    .push(reference.clone());
            }
        }
        self.identity = Some(identity);
        self.export_owner.clone_from(&state.saved.key);
        self.cwd = cwd;
        self.roots = state
            .saved
            .roots
            .iter()
            .map(|root| PathBuf::from(&root.wt_path))
            .collect();
        if self.paused.replace(paused) != paused {
            for artifact in self.artifacts.values() {
                artifact.update(cx, |_, cx| cx.notify());
            }
        }
        if !self.legacy {
            return;
        }
        let final_message = state
            .saved
            .items
            .iter()
            .rev()
            .find(|item| item["type"] == "agentMessage");
        let final_text = final_message.map(|item| grove_core::codex::item_text(item));
        let final_item = final_message
            .and_then(|item| item["id"].as_str())
            .zip(final_text.as_deref());
        if let Some((id, text)) = self.auto.observe(
            state.status.busy(),
            state.status == grove_core::codex::Status::Done,
            state.turn_id.as_deref(),
            final_item,
        ) {
            if cx
                .try_global::<HtmlUi>()
                .is_none_or(|ui| ui.expanded.is_none())
            {
                if let Some(target) = output_html_link(&text, &self.cwd) {
                    self.open_link(&id, &target, window, cx);
                }
            }
        }
    }
    pub(in crate::views) fn extensions(
        &mut self,
        message: &str,
        cx: &mut Context<Self>,
    ) -> MarkdownExtensions {
        if let Some(extensions) = self.extensions.get(message) {
            return extensions.clone();
        }
        let session = cx.entity().downgrade();
        let owner = message.to_owned();
        let links = session.clone();
        let link_owner = owner.clone();
        let footer_session = session.clone();
        let footer_owner = owner.clone();
        let legacy = self.legacy;
        let extensions = super::super::mermaid::extensions()
            .block_parser(move |node, cx| if legacy { parse(node, cx) } else { None })
            .block_renderer("grove-html", move |node, window, cx| {
                let Some(block) = node.data::<DocumentBlock>() else {
                    return div().into_any_element();
                };
                session
                    .update(cx, |session, cx| {
                        if session.historical_reports.get(&owner).is_some_and(|refs| {
                            refs.iter().any(|r| {
                                r.turn_id
                                    == grove_core::artifacts::legacy_reports::fence_revision(
                                        block.offset,
                                    )
                            })
                        }) {
                            return div().into_any_element();
                        }
                        if super::integrated_report(&block.source) {
                            return source_view(&block.markdown, block.offset, window);
                        }
                        let key = format!("fence:{owner}:{}", block.offset);
                        let session_owner = cx.entity().downgrade();
                        let artifact = session
                            .artifacts
                            .entry(key)
                            .or_insert_with(|| {
                                cx.new(|cx| {
                                    HtmlArtifact::new(
                                        block.source.clone(),
                                        block.markdown.clone(),
                                        None,
                                        session_owner,
                                        session.paused.clone(),
                                        session.scroll.clone(),
                                        cx,
                                    )
                                })
                            })
                            .clone();
                        artifact.update(cx, |artifact, cx| {
                            if artifact
                                .version
                                .offer(block.source.clone(), block.markdown.clone())
                            {
                                cx.notify();
                            }
                        });
                        inline_card(artifact, window, cx)
                    })
                    .unwrap_or_else(|_| source_view(&block.markdown, block.offset, window))
            })
            .located_link_renderer(move |paragraph, occurrence, target, label, _, cx| {
                links
                    .update(cx, |session, cx| {
                        let file = local_target(target, &session.cwd)?;
                        let browser = file.is_html() && browser_link_label(label);
                        Some(session.file_link_control(
                            &format!("{paragraph}:{occurrence}:{target}"),
                            (link_owner.clone(), format!("{paragraph}:{target}")),
                            label,
                            file,
                            browser,
                            cx,
                        ))
                    })
                    .ok()
                    .flatten()
            })
            .link_footer(move |paragraph, links, _, cx| {
                footer_session
                    .update(cx, |session, cx| {
                        session.link_footer(&footer_owner, paragraph, links, cx)
                    })
                    .ok()
                    .flatten()
            })
            .link_renderer_filter(|target| {
                !(target.starts_with("http://") || target.starts_with("https://"))
            });

        self.extensions
            .insert(message.to_owned(), extensions.clone());
        extensions
    }

    /// Open an explicitly selected immutable plan asset in the existing sandbox.
    pub(in crate::views) fn open_snapshot(
        &mut self,
        key: String,
        source: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.entity().downgrade();
        let artifact = self
            .artifacts
            .entry(key)
            .or_insert_with(|| {
                cx.new(|cx| {
                    HtmlArtifact::new(
                        source,
                        String::new(),
                        None,
                        owner,
                        self.paused.clone(),
                        self.scroll.clone(),
                        cx,
                    )
                })
            })
            .clone();
        let return_focus = window.focused(cx);
        // Expansion notifies sibling artifacts through their owning session.
        // Release this session update before that callback can borrow it again.
        window.defer(cx, move |window, cx| {
            artifact.update(cx, |artifact, cx| {
                artifact.external_return_focus = return_focus;
                if !expanded(&cx.entity(), cx) {
                    artifact.toggle_expand(window, cx);
                }
            });
        });
        cx.notify();
    }

    fn link_footer(
        &mut self,
        message: &str,
        paragraph: usize,
        links: &[(&str, &str)],
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        struct BrowserTarget<'a> {
            explicit: bool,
            label: &'a str,
            file: FileTarget,
            error_key: (String, String),
            error: Option<String>,
        }

        let mut targets: Vec<BrowserTarget<'_>> = Vec::new();
        for &(target, label) in links {
            let Some(file) = local_target(target, &self.cwd) else {
                continue;
            };
            let key = (message.to_owned(), format!("{paragraph}:{target}"));
            let error = self.browser_errors.get(&key).cloned();
            if !file.is_html() {
                continue;
            }
            let explicit = browser_link_label(label);
            if (!explicit || error.is_some())
                && !targets.iter().any(|existing| {
                    existing.file.path == file.path && existing.explicit == explicit
                })
            {
                targets.push(BrowserTarget {
                    explicit,
                    label,
                    file,
                    error_key: key,
                    error,
                });
            }
        }
        if targets.is_empty() {
            return None;
        }
        let labels = targets
            .iter()
            .filter(|target| !target.explicit)
            .map(|target| target.label)
            .collect::<Vec<_>>();
        let multiple = labels.len() > 1;
        Some(
            div()
                .debug_selector(|| "transcript-link-footer".into())
                .flex()
                .flex_col()
                .min_w_0()
                .mt(rpx(SPACE_SM))
                .gap(rpx(SPACE_SM))
                .children(targets.into_iter().map(|target| {
                    let BrowserTarget {
                        explicit,
                        label,
                        file,
                        error_key,
                        error,
                    } = target;
                    let mut row = div().min_w_0().text_size(rpx(TEXT_SMALL));
                    if !explicit {
                        let label = if labels
                            .iter()
                            .filter(|candidate| **candidate == label)
                            .count()
                            > 1
                        {
                            format!(
                                "{label} ({})",
                                file.path
                                    .strip_prefix(&self.cwd)
                                    .unwrap_or(&file.path)
                                    .display()
                            )
                        } else {
                            label.to_owned()
                        };
                        let browser_label = if multiple {
                            format!("Open {label} in browser")
                        } else {
                            "Open in browser".to_owned()
                        };
                        row = row.child(self.file_link_control(
                            &error_key.1,
                            error_key.clone(),
                            &browser_label,
                            file,
                            true,
                            cx,
                        ));
                    }
                    row.when_some(error, |row, error| {
                        row.child(
                            div()
                                .debug_selector(|| "transcript-browser-error".into())
                                .when(!explicit, |message| message.pl(rpx(ICON_SM + SPACE_SM)))
                                .text_color(c::RED())
                                .child(error),
                        )
                    })
                }))
                .into_any_element(),
        )
    }

    fn file_link_control(
        &mut self,
        target: &str,
        error_key: (String, String),
        label: &str,
        file: FileTarget,
        browser: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let owner = cx.entity().downgrade();
        let keyboard = owner.clone();
        let keyboard_file = file.clone();
        let keyboard_error_key = error_key.clone();
        let action = format!("local-file-{browser}-{target}");
        let focus = self
            .file_focus
            .entry((error_key.0.clone(), action.clone()))
            .or_insert_with(|| cx.focus_handle())
            .clone();
        let mouse_focus = focus.clone();
        super::super::components::inline_disclosure(SharedString::from(action), label.to_owned())
            .debug_selector(move || {
                if browser {
                    "transcript-browser-link"
                } else {
                    "transcript-file-link"
                }
                .into()
            })
            .track_focus(&focus)
            .tab_index(0)
            .tab_stop(true)
            .role(gpui::Role::Link)
            .focus_visible(|s| s.bg(c::BG_HOVER()))
            .w_auto()
            .h_auto()
            .max_w_full()
            .min_w_0()
            .p_0()
            .text_color(c::STATUS_INFO())
            .items_center()
            .justify_start()
            .gap(rpx(SPACE_SM))
            .when(browser, |link| {
                link.child(crate::icons::icon(
                    "external-link",
                    ICON_SM,
                    c::STATUS_INFO(),
                ))
            })
            .child(div().min_w_0().whitespace_normal().child(label.to_owned()))
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                mouse_focus.focus(window, cx);
            })
            .on_click(move |_, window, cx| {
                let _ = owner.update(cx, |session, cx| {
                    session.activate_file_link(
                        file.clone(),
                        browser,
                        error_key.clone(),
                        window,
                        cx,
                    );
                });
                cx.stop_propagation();
            })
            .on_key_down(move |event: &gpui::KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") && !event.is_held {
                    let _ = keyboard.update(cx, |session, cx| {
                        session.activate_file_link(
                            keyboard_file.clone(),
                            browser,
                            keyboard_error_key.clone(),
                            window,
                            cx,
                        );
                    });
                    window.prevent_default();
                    cx.stop_propagation();
                }
            })
            .into_any_element()
    }

    fn activate_file_link(
        &mut self,
        file: FileTarget,
        browser: bool,
        error_key: (String, String),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, target)) = error_key.1.split_once(':').filter(|_| !browser) {
            let revision = grove_core::artifacts::legacy_reports::link_revision(target);
            if let Some(reference) = self
                .historical_reports
                .get(&error_key.0)
                .and_then(|refs| refs.iter().find(|r| r.turn_id == revision))
                .cloned()
            {
                self.open_published(&reference, window, cx);
                return;
            }
        }
        if browser {
            let path = file.path;
            self.browser_errors.remove(&error_key);
            let identity = self.identity.clone();
            let check_path = path.clone();
            // Missing targets must report a failure even if the OS launcher would
            // accept the URL. Disk work stays off the foreground/paint thread.
            let check = cx.background_executor().spawn(async move {
                match fs_err::metadata(&check_path) {
                    Ok(metadata) if metadata.is_file() => Ok(()),
                    Ok(_) => Err("The browser target must be a regular file".to_owned()),
                    Err(error) => Err(format!("File unavailable: {error}")),
                }
            });
            cx.spawn(async move |this, cx| {
                let result = match check.await {
                    Ok(()) => match gpui::http_client::Url::from_file_path(&path) {
                        Ok(url) => {
                            crate::platform::inline_html::open_in_browser(url.to_string()).await
                        }
                        Err(()) => Err("Invalid document path".to_owned()),
                    },
                    Err(error) => Err(error),
                };
                let _ = this.update(cx, |session, cx| {
                    if session.identity != identity {
                        return;
                    }
                    if let Err(error) = result {
                        session
                            .browser_errors
                            .insert(error_key, format!("Couldn’t open in browser: {error}"));
                    }
                    cx.notify();
                });
            })
            .detach();
            cx.notify();
        } else {
            cx.emit(OpenLocalFile(file, error_key.0));
        }
    }

    pub(super) fn open_link(
        &mut self,
        message: &str,
        target: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = local_html_path(target, &self.cwd) else {
            return;
        };
        let revision = grove_core::artifacts::legacy_reports::link_revision(target);
        if self
            .historical_reports
            .get(message)
            .is_some_and(|refs| refs.iter().any(|r| r.turn_id == revision))
        {
            return;
        }
        // A reference in a later reply owns a new source snapshot and native view.
        // Reopening this reply must never reread a successfully captured file.
        let key = format!("link:{message}:{}", path.display());
        let owner = cx.entity().downgrade();
        self.artifacts.entry(key.clone()).or_insert_with(|| {
            cx.new(|cx| {
                HtmlArtifact::new(
                    String::new(),
                    String::new(),
                    Some(path),
                    owner,
                    self.paused.clone(),
                    self.scroll.clone(),
                    cx,
                )
            })
        });
        if let Some(artifact) = self.artifacts.get(&key) {
            artifact.update(cx, |artifact, cx| {
                artifact.reveal = true;
                cx.notify();
            });
        }
        let opened = self.opened.entry(message.to_owned()).or_default();
        if !opened.contains(&key) {
            opened.push(key);
        }
        cx.notify();
    }
    pub(in crate::views) fn sync_plan_revision(
        &mut self,
        session_key: &str,
        plans: &grove_core::rich_plan::PlanStore,
        readonly: bool,
        cx: &mut Context<Self>,
    ) {
        use grove_core::rich_plan::ResponseDelivery as Delivery;
        self.report_readonly = readonly;
        let Some(active) = cx
            .try_global::<HtmlUi>()
            .filter(|ui| ui.owner == Some(cx.entity_id()))
            .and_then(|ui| ui.expanded.as_ref()?.upgrade())
        else {
            return;
        };
        let Some(reference) = active.read(cx).publication.clone() else {
            return;
        };
        let Some(plan) = plans
            .revisions
            .iter()
            .find(|r| r.publication.as_ref() == Some(&reference))
        else {
            return;
        };
        active.update(cx, |artifact, cx| {
            if artifact.plan_review.as_ref().is_some_and(|(previous, _)| previous == &plan.review) {
                return;
            }
            let mut answers = std::collections::BTreeMap::new();
            for decision in plan.document.all_decisions() {
                let key = grove_core::rich_plan::decision_key(&decision.id);
                if let Some(custom) = plan.review.own_answers.get(&decision.id) {
                    answers.insert(key, serde_json::json!({"custom": custom}));
                } else if let Some(option) = plan.review.answers.get(&decision.id) {
                    answers.insert(key, serde_json::json!({"option": option}));
                } else if let Some(draft) = plan.review.answer_drafts.get(&decision.id) {
                    answers.insert(key, serde_json::json!({"custom": draft}));
                }
            }
            // This value also appears in the document bootstrap script.
            let value = serde_json::json!({
                "answers": answers, "comments": plan.review.comments, "draft": plan.review.artifact_draft,
            }).to_string().replace('<', "\\u003c");
            if let Some(surface) = &artifact.surface {
                let script = format!("window.__grovePlanReview={value};window.dispatchEvent(new Event('grove:plan-review'));");
                surface.native.report_theme(&script, false);
            }
            artifact.plan_review = Some((plan.review.clone(), value));
            cx.notify();
        });
        let latest = plans
            .revisions
            .iter()
            .rev()
            .find(|r| r.document.plan_id == plan.document.plan_id);
        let status = if latest.is_none_or(|r| r.document.revision_id != plan.document.revision_id) {
            Some("Historical revision · Open the latest revision to respond")
        } else if !plan.actionable_in(session_key) {
            Some("Read-only plan from the source conversation")
        } else if readonly {
            Some("Read-only conversation")
        } else {
            match (&plan.review.approval, &plan.review.delivery) {
                (Delivery::Sent { .. }, _) => Some("Implementation approved"),
                (Delivery::Queued { .. }, _) => Some("Approval queued"),
                (Delivery::Uncertain { .. }, _) => Some("Approval delivery unconfirmed"),
                (_, Delivery::Uncertain { .. }) => Some("Feedback delivery unconfirmed"),
                (_, Delivery::Queued { .. }) => Some("Feedback queued"),
                (_, Delivery::Sent { .. }) if plan.needs_finalization() => {
                    Some("Waiting for the updated plan")
                }
                _ if plan.review.request_decision_revision => Some("Waiting for revised decisions"),
                _ => None,
            }
        };
        // Keep a dispatch error visible for this opening. A new delivery state
        // takes precedence, and Back clears the message for the next opening.
        if status.is_none()
            && active.read(cx).workflow_actions_enabled
            && !active.read(cx).workflow_status.is_empty()
        {
            return;
        }
        self.set_workflow_actions_enabled(&reference, status.is_none(), cx);
        let label = status.map_or_else(
            || format!("Revision {}", plan.document.revision_id),
            |message| format!("Revision {} · {message}", plan.document.revision_id),
        );
        self.set_workflow_status(&reference, label, cx);
    }

    pub(in crate::views) fn published_plan(
        &mut self,
        reference: &grove_core::visuals::Reference,
        label: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let card = self.publication(reference, cx);
        if card.read(cx).plan_label.as_ref() != Some(&label) {
            card.update(cx, |card, cx| {
                card.plan_label = Some(label);
                cx.notify();
            });
        }
        inline_card(card, window, cx)
    }

    pub(in crate::views) fn published(
        &mut self,
        reference: &grove_core::visuals::Reference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        inline_card(self.publication(reference, cx), window, cx)
    }

    pub(in crate::views) fn open_published(
        &mut self,
        reference: &grove_core::visuals::Reference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let artifact = self.publication(reference, cx);
        let return_focus = window.focused(cx);
        window.defer(cx, move |window, cx| {
            artifact.update(cx, |artifact, cx| {
                artifact.external_return_focus = return_focus;
                if !expanded(&cx.entity(), cx) {
                    artifact.toggle_expand(window, cx);
                }
            });
        });
    }

    pub(in crate::views) fn finish_report_feedback(
        &mut self,
        reference: &grove_core::visuals::Reference,
        result: Result<(), String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let delivered = result.is_ok();
        self.publication(reference, cx).update(cx, |artifact, cx| {
            if artifact.annotations.submitting {
                if delivered {
                    if let Err(e) = artifact.history.accepted() {
                        artifact.reject_comments(
                            &format!("Sent, but could not update comment history: {e}"),
                            false,
                            cx,
                        );
                        return false;
                    }
                }
                artifact.finish_comments(result, cx);
                return delivered;
            }
            artifact.report_sending = false;
            match result {
                Ok(()) => {
                    artifact.workflow_status.clear();
                }
                Err(error) => artifact.workflow_status = error,
            }
            cx.notify();
            delivered
        })
    }
    pub(in crate::views) fn set_workflow_actions_enabled(
        &mut self,
        reference: &grove_core::visuals::Reference,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        self.publication(reference, cx)
            .update(cx, |artifact, cx| artifact.set_actions_enabled(enabled, cx));
    }

    pub(in crate::views) fn set_workflow_status(
        &mut self,
        reference: &grove_core::visuals::Reference,
        status: String,
        cx: &mut Context<Self>,
    ) {
        self.publication(reference, cx).update(cx, |artifact, cx| {
            if artifact.workflow_status != status {
                artifact.workflow_status = status;
                cx.notify();
            }
        });
    }

    fn publication(
        &mut self,
        reference: &grove_core::visuals::Reference,
        cx: &mut Context<Self>,
    ) -> gpui::Entity<HtmlArtifact> {
        let key = format!("published:{}:{}", reference.scope, reference.publication_id);
        let owner = cx.entity().downgrade();
        self.artifacts
            .entry(key)
            .or_insert_with(|| {
                cx.new(|cx| {
                    let mut artifact = HtmlArtifact::new(
                        String::new(),
                        String::new(),
                        None,
                        owner,
                        self.paused.clone(),
                        self.scroll.clone(),
                        cx,
                    );
                    if grove_core::artifacts::legacy_reports::is_report(reference) {
                        artifact.workflow_status =
                            "Historical report · Original generation provenance unavailable".into();
                    }
                    artifact.publication = Some(reference.clone());
                    artifact.screenshot = self.transcript.as_ref().map(|view| {
                        crate::views::codex_view::previews::Gallery::publication(
                            view.clone(),
                            reference,
                            cx,
                        )
                    });
                    artifact.read_publication(cx);
                    artifact
                })
            })
            .clone()
    }
    pub(in crate::views) fn has_linked(&self, message: &str) -> bool {
        self.historical_reports.contains_key(message)
            || self
                .opened
                .get(message)
                .is_some_and(|cards| !cards.is_empty())
    }

    pub(in crate::views) fn linked(
        &mut self,
        message: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut rows: Vec<_> = self
            .opened
            .get(message)
            .into_iter()
            .flatten()
            .filter_map(|key| self.artifacts.get(key))
            .map(|artifact| inline_card(artifact.clone(), window, cx))
            .collect();
        for reference in self
            .historical_reports
            .get(message)
            .cloned()
            .unwrap_or_default()
        {
            rows.push(self.published(&reference, window, cx));
        }
        rows
    }
}

pub(super) fn browser_link_label(label: &str) -> bool {
    label.trim().to_ascii_lowercase().contains("in browser")
}

pub(super) fn output_html_link(text: &str, cwd: &Path) -> Option<String> {
    fn find(node: &markdown_ast::Node, cwd: &Path, links: &mut Vec<String>) {
        if let markdown_ast::Node::Link(link) = node {
            let label = link
                .children
                .iter()
                .map(markdown_ast::Node::to_string)
                .collect::<String>();
            if !browser_link_label(&label) && local_html_path(&link.url, cwd).is_some() {
                links.push(link.url.clone());
            }
        }
        if let Some(children) = node.children() {
            for child in children {
                find(child, cwd, links);
            }
        }
    }
    let root = markdown::to_mdast(text, &markdown::ParseOptions::gfm()).ok()?;
    let mut links = Vec::new();
    find(&root, cwd, &mut links);
    links.pop()
}
