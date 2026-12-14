//! Grove-authored documents derived exclusively from the captured change analysis.
use crate::{
    change_description::{Description, Scope, Snapshot},
    change_review::Review,
    visuals,
    workflow_document::{self, escape},
};
use std::{collections::BTreeMap, fmt::Write as _};

#[derive(Clone, Debug)]
pub enum ResultDocument {
    Description(std::sync::Arc<Description>),
    Review(std::sync::Arc<Review>),
}
impl ResultDocument {
    pub fn title(&self) -> String {
        match self {
            Self::Description(d) => d.title.clone(),
            Self::Review(r) => format!("Review · {}", r.snapshot.label),
        }
    }
    pub fn snapshot(&self) -> &Snapshot {
        match self {
            Self::Description(d) => &d.snapshot,
            Self::Review(r) => &r.snapshot,
        }
    }
    pub fn marker(&self) -> &'static str {
        match self {
            Self::Review(_) => "grove-review",
            Self::Description(_) => "grove-description",
        }
    }
    /// Require the actual captured response before attaching to a transcript message.
    pub fn matches_response(&self, text: &str) -> bool {
        match self {
            Self::Description(d) => {
                crate::change_description::from_conversation(d.snapshot.clone(), text)
                    .ok()
                    .as_ref()
                    == Some(d)
            }
            Self::Review(r) => {
                crate::change_review::from_conversation(r.snapshot.clone(), text)
                    .ok()
                    .as_ref()
                    == Some(r)
            }
        }
    }
    pub fn anchor(&self, saved: &crate::provider::SavedSession) -> String {
        // A later ordinary reply may quote the same JSON. Bind only the final
        // response of a retained captured request, never its follow-up.
        let mut candidate = None;
        let mut captured = false;
        let mut final_response = None;
        for item in &saved.items {
            match item["type"].as_str() {
                Some("userMessage") => {
                    if captured {
                        if let Some((id, text)) = final_response.take() {
                            if self.matches_response(text) {
                                candidate = Some(id);
                            }
                        }
                    }
                    final_response = None;
                    let request = crate::codex::item_text(item);
                    captured = match self {
                        Self::Review(_) => request.starts_with("Grove captured review request."),
                        Self::Description(_) => {
                            request.contains("Grove request identity:")
                                && request.contains("grove-description")
                        }
                    };
                }
                Some("agentMessage")
                    if captured && item["phase"].as_str() != Some("commentary") =>
                {
                    final_response = item["id"].as_str().zip(item["text"].as_str());
                }
                _ => {}
            }
        }
        if let Some((id, text)) = final_response {
            if self.matches_response(text) {
                candidate = Some(id);
            }
        }
        candidate.map_or_else(|| format!("{}-historical", self.marker()), str::to_owned)
    }
    pub fn html(&self) -> String {
        let mut body = String::new();
        let (kind, intro) = match self {
            Self::Description(d) => {
                body.push_str("<section id='summary'><h2>Summary</h2>");
                list(&mut body, &d.summary);
                if !d.content.is_empty() {
                    body.push_str(&markdown::to_html(&d.content));
                }
                body.push_str("</section><section id='walkthrough'><h2>File walkthrough</h2>");
                let mut groups = BTreeMap::new();
                for file in &d.files {
                    groups
                        .entry(&file.category)
                        .or_insert_with(Vec::new)
                        .push(file);
                }
                for (category, files) in groups {
                    let _ = write!(body, "<h3>{}</h3>", escape(category));
                    for file in files {
                        let _ = write!(
                            body,
                            "<article><h4>{}</h4><p><code>{}</code></p>",
                            escape(&file.title),
                            escape(&file.path)
                        );
                        list(&mut body, &file.summary);
                        body.push_str("</article>");
                    }
                }
                body.push_str("</section>");
                if let Some(flow) = &d.diagram {
                    let _ = write!(
                        body,
                        "<section id='flow'><h2>Processing flow</h2><pre id='flow-source'><code>{}</code></pre></section>",
                        escape(flow)
                    );
                    body.push_str("<script>");
                    body.push_str(include_str!("../../../vendor/pele/pele.global.js"));
                    body.push_str("</script>");
                    body.push_str(include_str!("../assets/workflow-document/change-flow.html"));
                }
                coverage(
                    &mut body,
                    &d.snapshot,
                    |path| d.files.iter().any(|f| f.path == path),
                    "Described",
                );
                ("Change description", d.types.join(" · "))
            }
            Self::Review(r) => {
                if r.findings.len() > 1 {
                    body.push_str("<section id='overview'><h2>Findings at a glance</h2><div class='table-wrap'><table><thead><tr><th>Finding</th><th>Location</th><th>Priority</th></tr></thead><tbody>");
                    for (i, f) in r.findings.iter().enumerate() {
                        let _ = write!(
                            body,
                            "<tr><td><a href='#finding-{}'>{}</a></td><td><code>{}:{}</code></td><td>{}</td></tr>",
                            i + 1,
                            escape(&f.title),
                            escape(&f.path),
                            f.line_start,
                            priority(f.priority)
                        );
                    }
                    body.push_str("</tbody></table></div></section>");
                }
                body.push_str("<section id='findings'><h2>Findings and evidence</h2>");
                if r.findings.is_empty() {
                    body.push_str("<p class='document-note'>No findings were identified in the reviewed patches.</p>");
                }
                for (i, f) in r.findings.iter().enumerate() {
                    let _ = write!(
                        body,
                        "<article id='finding-{}'><h3>{} {}</h3><p><code>{}:{}–{}</code> · {} side</p><p>{}</p><p><strong>Suggested change</strong> {}</p></article>",
                        i + 1,
                        escape(&f.title),
                        priority(f.priority),
                        escape(&f.path),
                        f.line_start,
                        f.line_end,
                        escape(&f.side),
                        escape(&f.body),
                        escape(&f.suggestion)
                    );
                }
                body.push_str("</section>");
                coverage(
                    &mut body,
                    &r.snapshot,
                    |path| r.reviewed_files.iter().any(|p| p == path),
                    "Reviewed",
                );
                let intro = if r.summary.lines().count() > 1 {
                    body.push_str("<section id='review-summary'><h2>Review summary</h2>");
                    body.push_str(&markdown::to_html(&r.summary));
                    body.push_str("</section>");
                    format!(
                        "{} findings across {} reviewed files",
                        r.findings.len(),
                        r.reviewed_files.len()
                    )
                } else {
                    r.summary.clone()
                };
                ("Code review", intro)
            }
        };
        let snapshot = self.snapshot();
        let _ = write!(
            body,
            "<section id='source'><h2>Captured source</h2><p>{}</p><p>Snapshot <code>{}</code></p>",
            escape(&snapshot.label),
            if snapshot.fingerprint.is_empty() {
                "Unknown".into()
            } else {
                escape(&snapshot.fingerprint)
            }
        );
        for f in &snapshot.files {
            if !f.patch.is_empty() {
                let _ = write!(
                    body,
                    "<h3>{}</h3><pre><code>{}</code></pre>",
                    escape(&f.path),
                    escape(&f.patch)
                );
            }
        }
        body.push_str("</section><section id='actions'><h2>Actions</h2><button type='button' data-grove-action='copy-markdown'>Copy Markdown</button><button type='button' data-grove-action='regenerate'>Regenerate</button>");
        if matches!(self, Self::Description(_))
            && matches!(snapshot.scope, Scope::PullRequest { .. })
        {
            body.push_str("<button type='button' data-grove-action='preview-pr'>Preview PR description update</button>");
        }
        body.push_str("</section>");
        let short = |value: &str| value.chars().take(12).collect::<String>();
        let mut meta = Vec::new();
        match &snapshot.scope {
            Scope::Local => meta.push(("Checkout", snapshot.checkout.clone())),
            Scope::PullRequest { url } => meta.push(("Pull request", url.clone())),
        }
        if !snapshot.base.is_empty() && !snapshot.head.is_empty() {
            meta.push((
                "Comparison",
                format!("{} → {}", short(&snapshot.base), short(&snapshot.head)),
            ));
        } else if !snapshot.head.is_empty() {
            meta.push((
                "Comparison",
                format!("{} → working tree", short(&snapshot.head)),
            ));
        }
        if !snapshot.fingerprint.is_empty() {
            meta.push(("Snapshot", short(&snapshot.fingerprint)));
        }
        let fields: Vec<_> = meta
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| (*k, v.as_str()))
            .collect();
        workflow_document::render_with_meta(kind, &self.title(), &intro, &body, &fields)
    }
    /// Re-read the binding and canonical result before routing a document response.
    pub fn verify_owner(&self, key: &str) -> Result<(), String> {
        let expected = crate::change_description_store::Source {
            checkout: self.snapshot().checkout.clone(),
            scope: self.snapshot().scope.clone(),
        }
        .normalized()?;
        let current = match self {
            Self::Description(d) => {
                let store = crate::change_description_store::Store::open()?;
                store.source_for_session(key)?.as_ref() == Some(&expected)
                    && store.load(&expected)?.as_ref() == Some(d.as_ref())
            }
            Self::Review(r) => {
                let store = crate::change_result_store::Store::<Review>::open()?;
                store.source_for_session(key)?.as_ref() == Some(&expected)
                    && store.load(&expected)?.as_ref() == Some(r.as_ref())
            }
        };
        current.then_some(()).ok_or_else(|| {
            "This result has been replaced. Reopen the current artifact from Checkout.".into()
        })
    }
    /// Reopening a completed response must preserve its originally attached bytes,
    /// including publications created by an older revision naming scheme.
    pub fn reopen(
        &self,
        saved: &crate::provider::SavedSession,
    ) -> Result<visuals::Reference, String> {
        let anchor = self.anchor(saved);
        let scope = visuals::digest(saved.key.as_bytes());
        if let Some(reference) = saved.visuals.iter().find(|r| {
            r.scope == scope && r.item_id == anchor && change_kind(r) == Some(self.marker())
        }) {
            if !visuals::read_with_provenance(reference)?.1 {
                return Err("Saved change artifact lacks host provenance".into());
            }
            return Ok(reference.clone());
        }
        self.publish(&saved.key, &anchor)
    }

    pub fn publish(&self, session: &str, anchor: &str) -> Result<visuals::Reference, String> {
        let revision = self.publication_revision()?;
        if let Some(reference) =
            visuals::existing_publication(&visuals::directory()?, session, anchor, &revision, true)?
        {
            return Ok(reference);
        }
        workflow_document::publish_in_series(
            session,
            anchor,
            &revision,
            self.marker(),
            &self.title(),
            self.html(),
        )
    }

    pub fn publication_revision(&self) -> Result<String, String> {
        // Bind to the validated source, so a runtime upgrade reopens the original bytes.
        let mut source = match self {
            Self::Description(d) => serde_json::to_value(d.as_ref()),
            Self::Review(r) => serde_json::to_value(r.as_ref()),
        }
        .map_err(|e| e.to_string())?;
        // PR publication updates the editable remote body without changing the analysis.
        source["snapshot"]["original_body"] = serde_json::Value::Null;
        let revision = format!(
            "{}-{}",
            self.marker(),
            visuals::digest(source.to_string().as_bytes())
        );
        Ok(revision)
    }
}
fn priority(value: u8) -> String {
    let color = match value {
        0 | 1 => "red",
        2 => "amber",
        _ => "info",
    };
    format!("<span class='pill {color}'>P{value}</span>")
}

fn list(body: &mut String, values: &[String]) {
    body.push_str("<ul>");
    for value in values {
        let _ = write!(body, "<li>{}</li>", escape(value));
    }
    body.push_str("</ul>");
}
fn coverage(body: &mut String, snapshot: &Snapshot, included: impl Fn(&str) -> bool, label: &str) {
    body.push_str("<section id='coverage'><h2>Coverage and verification</h2><p>Based on the captured diff. Test results were not verified.</p><div class='table-wrap'><table><thead><tr><th>File</th><th>Coverage</th></tr></thead><tbody>");
    for f in &snapshot.files {
        let status = if included(&f.path) {
            label
        } else {
            f.omitted.as_deref().unwrap_or("Omitted by the model")
        };
        let _ = write!(
            body,
            "<tr><td><code>{}</code></td><td>{}</td></tr>",
            escape(&f.path),
            escape(status)
        );
    }
    body.push_str("</tbody></table></div></section>");
}

fn change_kind(reference: &visuals::Reference) -> Option<&'static str> {
    ["grove-description", "grove-review"]
        .into_iter()
        .find(|kind| {
            reference
                .turn_id
                .strip_prefix(kind)
                .is_some_and(|s| s.starts_with('-'))
        })
}

/// Early builds could attach the same immutable response under two revision keys.
/// Keep the first intact host receipt for each response, retaining other turns.
pub fn recover(saved: &mut crate::provider::SavedSession) {
    recover_with(saved, |reference| {
        visuals::read_with_provenance(reference).is_ok_and(|(_, host)| host)
    });
}

fn recover_with(
    saved: &mut crate::provider::SavedSession,
    is_host: impl Fn(&visuals::Reference) -> bool,
) {
    let scope = visuals::digest(saved.key.as_bytes());
    let mut groups = BTreeMap::new();
    for (i, reference) in saved.visuals.iter().enumerate() {
        if reference.scope == scope {
            if let Some(kind) = change_kind(reference) {
                groups
                    .entry((&reference.item_id, kind))
                    .or_insert_with(Vec::new)
                    .push(i);
            }
        }
    }
    let mut duplicates = std::collections::HashSet::new();
    for indices in groups.into_values().filter(|v| v.len() > 1) {
        let mut verified = indices
            .iter()
            .copied()
            .filter(|&i| is_host(&saved.visuals[i]));
        if verified.next().is_some() {
            duplicates.extend(verified);
        }
    }
    if !duplicates.is_empty() {
        let mut index = 0;
        saved.visuals.retain(|_| {
            let keep = !duplicates.contains(&index);
            index += 1;
            keep
        });
    }
}

/// Retain a host-created revision only while its originating message is in this session.
pub fn attach(
    saved: &mut crate::provider::SavedSession,
    reference: visuals::Reference,
) -> Result<bool, String> {
    if reference.scope != visuals::digest(saved.key.as_bytes())
        || !saved
            .items
            .iter()
            .any(|item| item["type"] == "agentMessage" && item["id"] == reference.item_id)
    {
        return Err("Change artifact belongs to a different conversation or response".into());
    }
    if saved
        .visuals
        .iter()
        .any(|v| v.publication_id == reference.publication_id)
    {
        return Ok(false);
    }
    saved.visuals.push(reference);
    Ok(true)
}

#[cfg(test)]
mod change_artifact_recovery_tests {
    use super::*;

    #[test]
    fn older_and_newer_receipts_for_one_response_reopen_the_original_publication() {
        let mut saved = crate::provider::SavedSession::empty(
            "session".into(),
            crate::provider::Provider::Codex,
            String::new(),
            String::new(),
        );
        let scope = visuals::digest(saved.key.as_bytes());
        let receipt = |item: &str, revision: &str| visuals::Reference {
            scope: scope.clone(),
            publication_id: revision.into(),
            visual_id: revision.into(),
            revision_id: revision.into(),
            source_digest: String::new(),
            title: "Description".into(),
            item_id: item.into(),
            turn_id: format!("grove-description-{revision}"),
            presentation: crate::visuals::PresentationOptions::default(),
        };
        let first = receipt("response-1", "old");
        let next = receipt("response-2", "next");
        let ordinary = receipt("response-1", "ordinary");
        saved.visuals = vec![
            first.clone(),
            receipt("response-1", "new"),
            next.clone(),
            ordinary.clone(),
        ];
        recover_with(&mut saved, |r| r.publication_id != "ordinary");
        assert_eq!(saved.visuals, vec![first, next, ordinary]);
    }
}
