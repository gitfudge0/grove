//! A plan's HTML is an immutable projection of its validated document and saved assets.
use super::{AssetSnapshot, Claim, Decision, Exhibit, PlanRevision};
use crate::workflow_document::{escape, publish, render};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::fmt::Write as _;

mod chapters;

pub fn decision_key(id: &str) -> String {
    format!("decision-{}", crate::visuals::digest(id.as_bytes()))
}

fn decision(body: &mut String, item: &Decision) {
    let key = decision_key(&item.id);
    let _ = write!(
        body,
        "<doc-ask id=\"{key}\"><p>{}</p>",
        escape(&item.prompt)
    );
    for option in &item.options {
        let _ = write!(
            body,
            "<label><input type=\"radio\" name=\"{key}\" value=\"{}\"> {} <small>{}</small></label>",
            escape(&option.id),
            escape(&option.label),
            escape(&option.description)
        );
    }
    if item.options.is_empty() {
        let _ = write!(
            body,
            "<label>Your answer<textarea name=\"{key}\" data-own-answer></textarea></label>"
        );
    }
    body.push_str("</doc-ask>");
}

fn asset_button(body: &mut String, path: &str, label: &str) {
    let key = crate::visuals::digest(path.as_bytes());
    let _ = write!(
        body,
        "<button type=\"button\" data-grove-action=\"plan-asset-{key}\">{}</button>",
        escape(label)
    );
}

fn markdown_html(source: &str) -> String {
    markdown::to_html_with_options(source, &markdown::Options::gfm())
        .unwrap_or_else(|_| escape(source))
}

fn exhibit(body: &mut String, value: &Exhibit, assets: &[AssetSnapshot]) {
    match value {
        Exhibit::Flow(flow) => chapters::flow(body, flow),
        Exhibit::Table { columns, rows } => chapters::table(body, columns, rows),
        Exhibit::HtmlLink { path, label } => asset_button(body, path, label),
        Exhibit::Image { path, alt } => {
            if let Some(asset) = assets.iter().find(|a| {
                &a.path == path
                    && matches!(a.mime.as_str(), "image/jpeg" | "image/png" | "image/webp")
            }) {
                let _ = write!(
                    body,
                    "<img src=\"data:{};base64,{}\" alt=\"{}\">",
                    asset.mime,
                    STANDARD.encode(asset.bytes.as_slice()),
                    escape(alt)
                );
            } else {
                let _ = write!(body, "<p>{} · Saved image unavailable</p>", escape(alt));
            }
        }
        Exhibit::StateMachine {
            states,
            initial,
            transitions,
        } => {
            for state in states {
                let initial_label = if state.id == *initial {
                    " · Initial state"
                } else {
                    ""
                };
                let _ = write!(
                    body,
                    "<p><strong>{}</strong>{initial_label}</p>",
                    escape(&state.label)
                );
                if let Some(screen) = &state.screen {
                    exhibit(body, screen, assets);
                }
            }
            if !transitions.is_empty() {
                body.push_str(
                    "<table><thead><tr><th>From</th><th>Action</th><th>To</th></tr></thead><tbody>",
                );
                let label = |id: &str| {
                    escape(
                        states
                            .iter()
                            .find(|s| s.id == id)
                            .map_or(id, |s| s.label.as_str()),
                    )
                };
                for t in transitions {
                    let _ = write!(
                        body,
                        "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                        label(&t.from),
                        escape(&t.label),
                        label(&t.to)
                    );
                }
                body.push_str("</tbody></table>");
            }
        }
        Exhibit::Code {
            language,
            text,
            source,
        } => {
            if let Some(source) = source {
                let _ = write!(body, "<p>{}</p>", escape(source));
            }
            let _ = write!(
                body,
                "<pre><code class=\"language-{}\">{}</code></pre>",
                escape(language),
                escape(text)
            );
        }
        Exhibit::Schema { text } => {
            let _ = write!(body, "<pre><code>{}</code></pre>", escape(text));
        }
        Exhibit::Calls { entries } => {
            body.push_str("<ol>");
            for entry in entries {
                let _ = write!(
                    body,
                    "<li><strong>{}</strong> {}</li>",
                    escape(&entry.title),
                    escape(&entry.detail)
                );
                if let Some(source) = &entry.source {
                    let _ = write!(body, "<li>{}</li>", escape(source));
                }
            }
            body.push_str("</ol>");
        }
        Exhibit::Layout { .. } => body.push_str(&markdown_html(&super::exhibit_markdown(value))),
    }
}

fn claim(body: &mut String, item: &Claim, assets: &[AssetSnapshot], depth: usize) {
    let id = crate::visuals::digest(item.id.as_bytes());
    let heading = (depth + 2).min(6);
    let _ = write!(
        body,
        "<section id=\"claim-{id}\"><h{heading}>{}</h{heading}>",
        escape(&item.text)
    );
    if let Some(text) = &item.detail {
        body.push_str(&markdown_html(text));
    }
    if let Some(value) = &item.exhibit {
        exhibit(body, value, assets);
    }
    for link in &item.html_links {
        asset_button(body, &link.path, &link.label);
    }
    for d in &item.decisions {
        decision(body, d);
    }
    for child in &item.children {
        claim(body, child, assets, depth + 1);
    }
    body.push_str("</section>");
}

impl PlanRevision {
    pub fn actionable_in(&self, session: &str) -> bool {
        !self.inherited
            && self
                .publication
                .as_ref()
                .is_none_or(|r| r.scope == crate::visuals::digest(session.as_bytes()))
    }

    pub fn publish_artifact(&self, owner: &str) -> Result<crate::visuals::Reference, String> {
        let item = format!(
            "plan-{}",
            crate::visuals::digest(self.document.plan_id.as_bytes())
        );
        let asset_digests: Vec<_> = self
            .assets
            .iter()
            .map(|a| (&a.path, &a.mime, crate::visuals::digest(a.bytes.as_slice())))
            .collect();
        let mut input = serde_json::json!([self.document, asset_digests]);
        if !self.settled.is_empty() {
            input = serde_json::json!([input, self.settled]);
        }
        input.sort_all_objects();
        let revision =
            crate::visuals::digest(&serde_json::to_vec(&input).map_err(|e| e.to_string())?);
        publish(
            owner,
            &item,
            &revision,
            &self.document.title,
            self.artifact_html(),
        )
    }
    pub fn artifact_html(&self) -> String {
        let doc = &self.document;
        let mut body = String::new();
        let introduction = doc
            .summary
            .as_deref()
            .filter(|text| !text.trim().is_empty())
            .or_else(|| doc.presentation.as_ref().map(|p| p.outcome.as_str()))
            .unwrap_or("");
        if let Some(p) = &doc.presentation {
            if !p.revision_changes.is_empty() {
                body.push_str(
                    r#"<section id="revision-changes"><h2>Changes in this revision</h2><ul>"#,
                );
                for change in &p.revision_changes {
                    let _ = write!(body, "<li>{}</li>", escape(change));
                }
                body.push_str("</ul></section>");
            }
        }
        if !self.settled.is_empty() {
            body.push_str(r#"<section id="resolved-decisions"><h2>Settled decisions</h2>"#);
            chapters::table(
                &mut body,
                &["Question", "Your answer"],
                self.settled.iter().map(|d| [&d.prompt, &d.answer]),
            );
            body.push_str("</section>");
        } else if let Some(finalized) = &doc.finalized_from {
            // Historical imports may lack the preceding question definitions.
            let mut answers: Vec<_> = finalized.answers.iter().collect();
            answers.sort_by_key(|(id, _)| *id);
            body.push_str(r#"<section id="resolved-decisions"><h2>Settled decisions</h2>"#);
            chapters::table(
                &mut body,
                &["Decision", "Your answer"],
                answers.into_iter().map(|(k, v)| [k, v]),
            );
            body.push_str("</section>");
        }
        if let (Some(plan), Some(presentation)) = (&doc.implementation, &doc.presentation) {
            chapters::render(
                &mut body,
                plan,
                presentation,
                introduction,
                &self.assets,
                &doc.decisions,
            );
        } else if let Some(presentation) = &doc.presentation {
            body.push_str("<section id=\"overview\"><h2>Overview</h2>");
            let mut current = presentation.clone();
            current.revision_changes.clear();
            let overview = current.markdown();
            let text = if introduction == presentation.outcome {
                overview.strip_prefix(introduction).unwrap_or(&overview)
            } else {
                &overview
            };
            body.push_str(&markdown_html(text));
            body.push_str("</section>");
        }
        if let Some(text) = &doc.markdown {
            body.push_str("<section id=\"implementation\"><h2>Implementation</h2>");
            body.push_str(&markdown_html(text));
            body.push_str("</section>");
        }
        for c in &doc.claims {
            claim(&mut body, c, &self.assets, 0);
        }
        if !doc.scope.is_empty() {
            body.push_str("<section id=\"scope\"><h2>Scope</h2><ul>");
            for text in &doc.scope {
                let _ = write!(body, "<li>{}</li>", escape(text));
            }
            body.push_str("</ul></section>");
        }
        if !doc.sources.is_empty() {
            body.push_str("<section id=\"sources\"><h2>Sources</h2>");
            for quote in &doc.sources {
                let _ = write!(
                    body,
                    "<blockquote>{}<footer>{}</footer></blockquote>",
                    escape(&quote.text),
                    escape(&quote.attribution)
                );
            }
            body.push_str("</section>");
        }
        if doc.changes.files > 0
            || doc.changes.changed > 0
            || doc.changes.new > 0
            || doc.changes.deleted > 0
        {
            let _ = write!(
                body,
                "<section id=\"files\"><h2>Files</h2><p>{} files · {} new · {} changed · {} deleted</p></section>",
                doc.changes.files, doc.changes.new, doc.changes.changed, doc.changes.deleted
            );
        }
        if doc.implementation.is_none() && !doc.decisions.is_empty() {
            body.push_str("<section id=\"decisions\"><h2>Decisions</h2>");
            for d in &doc.decisions {
                decision(&mut body, d);
            }
            body.push_str("</section>");
        }
        if doc.finalized_from.is_some() {
            body.push_str("<button type=\"button\" data-grove-action=\"change-decisions\">Change decisions</button>");
        }
        if doc.all_decisions().is_empty() {
            body.push_str("<button type=\"button\" data-grove-action=\"approve\">Approve &amp; implement</button>");
        }
        render("Implementation plan", &doc.title, introduction, &body)
    }
}

/// Reopening an old session imports only its saved snapshots, independent of the checkout.
pub fn publish_missing(saved: &mut crate::provider::SavedSession) {
    for plan in &mut saved.rich_plans.revisions {
        if plan.publication.is_some() {
            continue;
        }
        plan.inherited |= saved.fork_origin.is_some();
        match plan.publish_artifact(&saved.key) {
            Ok(reference) => {
                plan.publication = Some(reference);
                plan.publication_error = None;
            }
            Err(error) => {
                plan.publication_error = Some(error);
            }
        }
    }
}

impl super::PlanStore {
    pub fn request_artifact_decision_revision(
        &mut self,
        reference: &crate::visuals::Reference,
    ) -> Result<(String, String), String> {
        let revision = self
            .revisions
            .iter()
            .find(|r| r.publication.as_ref() == Some(reference))
            .ok_or("Unknown plan artifact")?;
        let plan = revision.document.plan_id.clone();
        let id = revision.document.revision_id.clone();
        if revision.document.finalized_from.is_none() || self.approval_error(&plan, &id).is_some() {
            return Err("Open the current finalized plan to change its decisions".into());
        }
        let mut review = revision.review.clone();
        review.request_decision_revision = true;
        self.update_review(&plan, &id, review)?;
        if !self
            .revision(&plan, &id)
            .is_some_and(|r| r.review.request_decision_revision)
        {
            return Err("This revision cannot receive a decision change".into());
        }
        Ok((plan, id))
    }

    /// The viewer's owner supplies the reference. Only the current revision can receive feedback.
    pub fn save_artifact_draft(
        &mut self,
        reference: &crate::visuals::Reference,
        answers: std::collections::BTreeMap<String, String>,
        comments: &str,
    ) -> Result<(), String> {
        let index = self
            .revisions
            .iter()
            .position(|r| r.publication.as_ref() == Some(reference))
            .ok_or("Unknown plan artifact")?;
        let plan = &self.revisions[index];
        if self.revisions[index + 1..]
            .iter()
            .any(|r| r.document.plan_id == plan.document.plan_id)
            || !matches!(
                plan.review.delivery,
                super::ResponseDelivery::Draft | super::ResponseDelivery::Failed { .. }
            )
            || !matches!(
                plan.review.approval,
                super::ResponseDelivery::Draft | super::ResponseDelivery::Failed { .. }
            )
        {
            return Err("This revision no longer accepts drafts".into());
        }
        if comments.len()
            + answers
                .iter()
                .map(|(k, v)| k.len() + v.len())
                .sum::<usize>()
            > 65536
        {
            return Err("Plan feedback draft is too large".into());
        }
        for (key, value) in &answers {
            let decision = plan
                .document
                .all_decisions()
                .into_iter()
                .find(|d| decision_key(&d.id) == *key)
                .ok_or("Unknown plan decision")?;
            if !value.starts_with("custom:")
                && !value
                    .strip_prefix("option:")
                    .is_some_and(|id| decision.options.iter().any(|o| o.id == id))
            {
                return Err("Invalid plan draft answer".into());
            }
        }
        let comments = serde_json::from_str(comments).map_err(|_| "Invalid plan draft comments")?;
        self.revisions[index].review.artifact_draft =
            Some(super::ArtifactDraft { answers, comments });
        Ok(())
    }

    pub fn record_artifact_feedback(
        &mut self,
        reference: &crate::visuals::Reference,
        answers: &std::collections::BTreeMap<String, String>,
        response: &str,
    ) -> Result<(String, String, bool), String> {
        let revision = self
            .revisions
            .iter()
            .find(|r| r.publication.as_ref() == Some(reference))
            .ok_or("This artifact does not belong to this conversation")?;
        let doc = &revision.document;
        let plan_id = doc.plan_id.clone();
        let revision_id = doc.revision_id.clone();
        if self
            .revisions
            .iter()
            .rev()
            .find(|r| r.document.plan_id == plan_id)
            .is_none_or(|r| r.document.revision_id != revision_id)
        {
            return Err("Open the latest plan revision to submit feedback".into());
        }
        if !matches!(
            revision.review.delivery,
            super::ResponseDelivery::Draft | super::ResponseDelivery::Failed { .. }
        ) || !matches!(
            revision.review.approval,
            super::ResponseDelivery::Draft | super::ResponseDelivery::Failed { .. }
        ) {
            return Err("This plan revision was already submitted".into());
        }
        let mut review = revision.review.clone();
        review.answers.clear();
        review.own_answers.clear();
        for d in doc.all_decisions() {
            let key = decision_key(&d.id);
            if let Some(answer) = answers.get(&key).filter(|v| !v.trim().is_empty()) {
                if let Some(option) = answer.strip_prefix("option:") {
                    if !d.options.iter().any(|o| o.id == option) {
                        return Err("Unknown plan decision option".into());
                    }
                    review.own_answers.remove(&d.id);
                    review.answers.insert(d.id.clone(), option.to_owned());
                } else if let Some(custom) = answer
                    .strip_prefix("custom:")
                    .filter(|v| !v.trim().is_empty())
                {
                    review.answers.remove(&d.id);
                    review.own_answers.insert(d.id.clone(), custom.to_owned());
                } else {
                    return Err("Invalid plan decision response".into());
                }
            }
        }
        if !response.trim().is_empty() {
            review
                .comments
                .insert("Document".into(), response.to_owned());
        }
        self.update_review(&plan_id, &revision_id, review)?;
        let complete = self
            .revision(&plan_id, &revision_id)
            .is_some_and(|r| r.unanswered_decisions().is_empty());
        Ok((plan_id, revision_id, complete))
    }
}
