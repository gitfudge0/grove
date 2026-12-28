//! The publication can propose drafts, never a submission. Render the list in
//! a second offline WebView containing only bundled code. Its private response
//! queue is read separately, even when the two documents have identical URLs.
use super::*;

// Both WebViews keep the same viewport so the picker and sidebar share their
// responsive breakpoints. Clip them to disjoint input and paint regions.
pub(super) fn split(bounds: Bounds<Pixels>) -> (Bounds<Pixels>, Bounds<Pixels>) {
    use gpui::px;
    let mut page = bounds;
    let mut side = bounds;
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    if w.round() > 635. {
        side.size.width = px((w * 0.31).clamp(284., 330.).round());
        page.size.width -= side.size.width;
        side.origin.x += page.size.width;
    } else {
        side.size.height = px(if h.round() <= 520. {
            h * 0.62
        } else {
            (h * 0.49).min(440.)
        }
        .round());
        page.size.height -= side.size.height;
        side.origin.y += page.size.height;
    }
    (page, side)
}

fn sidebar_source(overall: &str, reduced: bool) -> String {
    let mut source = format!(
        r#"<!doctype html><meta http-equiv="Content-Security-Policy" content="{CSP}"><style>{}</style><body><script>{};window.__groveOverall={};</script><script>{}</script>"#,
        document_font_css(),
        preference_script(reduced),
        serde_json::Value::from(overall)
            .to_string()
            .replace('<', "\\u003c"),
        include_str!("comment_sidebar.js")
    );
    attach_annotations(&mut source);
    source
}

impl HtmlArtifact {
    pub(super) fn prepare_sidebar(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.annotations.sidebar.is_none() {
            let Some(native) =
                NativeDocument::new(&sidebar_source(self.history.overall(), cx.reduce_motion()))
            else {
                self.workflow_status = "Could not open comments.".into();
                return;
            };
            self.annotations.sidebar = Some(Rc::new(Surface {
                native,
                generation: Cell::new(0),
                initialized: Cell::new(false),
            }));
        }
        if let Some(side) = &self.annotations.sidebar {
            if let Err(error) = side.native.prepare(window) {
                self.workflow_status = error;
            }
        }
    }

    fn sidebar_script(&self, script: &str) {
        if let Some(side) = &self.annotations.sidebar {
            side.native.report_theme(script, false);
        }
    }
    pub(super) fn poll_sidebar(&mut self, visible: bool, cx: &mut Context<Self>) {
        let Some(side) = self.annotations.sidebar.as_ref() else {
            return;
        };
        match side.native.status() {
            LoadStatus::Ready => {}
            LoadStatus::Failed => {
                if self.workflow_status.is_empty() {
                    self.workflow_status = "Could not load comments.".into();
                    cx.notify();
                }
                return;
            }
            _ => return,
        }
        if let Some(script) = self.annotations.pending_list.take() {
            side.native.report_theme(&script, false);
            cx.notify();
        }
        if let Some(packet) = side
            .native
            .take_workflow_response()
            .and_then(|s| serde_json::from_str::<DocumentResponse>(&s).ok())
        {
            self.sidebar_action(packet, visible, cx);
        }
    }

    // Called only for the trusted sibling, never for a document response.
    pub(super) fn sidebar_action(
        &mut self,
        p: DocumentResponse,
        visible: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.accepts_feedback(cx) || self.report_sending {
            return;
        }
        if p.action == "draft" {
            let snapshot = self.history.snapshot().to_owned();
            if let Err(e) = self.history.update(&snapshot, &p.response) {
                self.workflow_status = e.to_string();
                cx.notify();
            }
            return;
        }
        let current = p.answers.get("version").and_then(|s| s.parse::<u64>().ok())
            == Some(self.annotations.version);
        if !visible
            || !self.annotations.list
            || !current
            || self.report_input.is_some()
            || self.report_response.is_some()
        {
            if matches!(p.action.as_str(), "send" | "addOverall") {
                self.reject_comments("Comments changed. Check the list and try again.", true, cx);
            }
            return;
        }
        if p.action == "send" {
            if self.annotations.save_failed
                || !self.history.current()
                || !self.history.overall().trim().is_empty()
            {
                self.reject_comments("Check your unsaved comments before sending.", true, cx);
                return;
            }
            let Some(groups) = annotation_review::decode(&p.response) else {
                self.reject_comments("Could not read comments. Check your targets.", true, cx);
                return;
            };
            if let Some(revision) = self
                .remote_plan
                .as_ref()
                .map(|(p, _)| p.metadata.revision.as_str())
                .or_else(|| self.publication.as_ref().map(|r| r.revision_id.as_str()))
            {
                annotation_review::remember_layouts(revision, &groups, cx);
            }
            self.annotations.send_error.clear();
            self.annotations.submitting = true;
            self.annotation_script("window.__groveAnnotations?.lock(true)");
            self.dispatch_feedback(annotation_review::message(&groups), cx);
            return;
        }
        // When editing replaces the list the clipped sidebar loses native
        // focus. Move it to the document before focusing its textarea.
        if matches!(
            p.action.split('-').next(),
            Some("whole" | "edit" | "resume" | "add")
        ) {
            if let Some(surface) = &self.surface {
                surface.native.focus();
            }
        }
        if p.action == "addOverall" {
            self.annotations.adding = true;
        }
        self.annotation_script(&format!(
            "window.__groveAnnotations?.command({},{})",
            serde_json::Value::from(p.action),
            serde_json::Value::from(p.response)
        ));
    }

    pub(super) fn reject_comments(&mut self, message: &str, retry: bool, cx: &mut Context<Self>) {
        self.annotations.send_error = message.to_owned();
        self.report_sending = !retry;
        self.annotations.submitting = !retry;
        if retry {
            self.annotation_script("window.__groveAnnotations?.lock(false)");
        }
        let state = if retry { "failed" } else { "blocked" };
        self.sidebar_script(&format!(
            "window.__groveResult('{state}',{})",
            serde_json::Value::from(message)
        ));
        cx.notify();
    }
    pub(super) fn finish_comments(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        if let Err(message) = result {
            self.reject_comments(&message, true, cx);
            return;
        }
        self.annotations.submitting = false;
        self.report_sending = false;
        self.annotations.version = self.annotations.version.wrapping_add(1);
        self.annotations.count = 0;
        self.workflow_status.clear();
        self.sidebar_script("window.__groveResult('sent','')");
        self.annotation_script("window.__groveAnnotations?.accepted()");
        cx.notify();
    }

    pub(super) fn stage_feedback(&mut self, mut payload: DocumentResponse, cx: &mut Context<Self>) {
        if self.report_sending {
            return;
        }
        let flag = |key: &str| payload.answers.get(key).is_some_and(|v| v == "1");
        match payload.action.as_str() {
            "annotation-part" => {
                if flag("first") {
                    self.annotations.parts = Some(String::new());
                }
                if let Some(parts) = &mut self.annotations.parts {
                    if parts.len() + payload.response.len() <= 2 * 1024 * 1024 {
                        parts.push_str(&payload.response);
                    } else {
                        self.annotations.parts = None;
                    }
                }
            }
            "annotation-count" => {
                let Ok(count) = payload.response.parse::<u32>() else {
                    return;
                };
                let was_list = self.annotations.list;
                let old_count = self.annotations.count;
                let old_active = self.annotations.active;
                self.annotations.count = count;
                self.annotations.active = flag("active");
                self.annotations.list = self.annotations.active && flag("list");
                let added = self.annotations.adding && flag("added");
                let parts = self.annotations.parts.take();
                let snapshot = if flag("segmented") {
                    parts
                } else {
                    payload.answers.remove("draft")
                };
                self.annotations.version = self.annotations.version.wrapping_add(1);
                if (was_list, old_count, old_active)
                    != (self.annotations.list, count, self.annotations.active)
                {
                    cx.notify();
                }
                let Some(snapshot) = snapshot else {
                    cx.notify();
                    self.annotations.save_failed = true;
                    self.workflow_status =
                        "Comment history could not be saved. Reduce the draft size.".into();
                    return;
                };
                if snapshot != self.history.snapshot() {
                    self.annotations.send_error.clear();
                }
                let overall = if added {
                    String::new()
                } else {
                    self.history.overall().to_owned()
                };
                match self.history.update(&snapshot, &overall) {
                    Err(e) => {
                        cx.notify();
                        self.annotations.save_failed = true;
                        self.workflow_status = e.to_string();
                    }
                    Ok(()) => {
                        if self.annotations.save_failed {
                            cx.notify();
                            self.workflow_status.clear();
                        }
                        self.annotations.save_failed = false;
                    }
                }
                if self.annotations.list {
                    if added {
                        self.annotations.adding = false;
                    }
                    // Never evaluate artifact-supplied code or interpolate markup.
                    let meta = serde_json::json!({
                        "version":self.annotations.version.to_string(),
                        "added":if added{"1"}else{"0"},
                        "selected":payload.answers.get("selected"),
                        "deleted":payload.answers.get("deleted"),
                        "dark":payload.answers.get("dark"),
                        "status":payload.answers.get("status"),
                        "error":self.annotations.send_error,
                    });
                    self.annotations.pending_list = Some(format!(
                        "window.__groveList({},{meta})",
                        serde_json::Value::from(snapshot)
                    ));
                }
            }
            "feedback"
                if !flag("annotations")
                    && self.report_input.is_none()
                    && self.report_response.is_none()
                    && !payload.response.trim().is_empty() =>
            {
                self.report_response = Some(payload.response);
                cx.notify();
            }
            _ => {}
        }
    }
}
