use super::{modified, Inventory, Target};
use crate::change_artifacts::ResultDocument;
use crate::{change_description_store, change_result_store, change_review::Review, visuals};
use html5ever::{parse_document, tendril::TendrilSink, ParseOpts};
use markup5ever_rcdom::{NodeData, RcDom};
use std::path::Path;

pub(super) fn readable_html(html: &str) -> String {
    html_identity(html).1
}

/// Walk an inert HTML tree once. Script, CSS and data payloads never enter search excerpts.
pub(super) fn html_identity(html: &str) -> (Option<String>, String) {
    let dom = parse_document(RcDom::default(), ParseOpts::default()).one(html);
    let mut stack = vec![dom.document.clone()];
    let mut text = String::new();
    let mut title = None;
    while let Some(node) = stack.pop() {
        if let NodeData::Element { name, .. } = &node.data {
            match name.local.as_ref() {
                "script" | "style" | "template" | "noscript" => continue,
                "head" => {
                    if let Some(title_node)=node.children.borrow().iter().find(|child|matches!(&child.data,NodeData::Element{name,..} if name.local.as_ref()=="title")){
                        title=title_node.children.borrow().iter().find_map(|child|{
                            if let NodeData::Text{contents}=&child.data {
                                let value=contents.borrow().trim().to_owned();
                                return (!value.is_empty()).then_some(value);
                            }
                            None
                        });
                    }
                    continue;
                }
                _ => {}
            }
        }
        if let NodeData::Text { contents } = &node.data {
            for word in contents.borrow().split_whitespace() {
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(word);
            }
        }
        stack.extend(node.children.borrow().iter().rev().cloned());
    }
    (title, text)
}

pub(super) fn collect(out: &mut Inventory<'_>, include_retained: bool) {
    let saved = out.saved;
    let indices: std::collections::HashMap<_, _> = saved
        .items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            Some((
                item["id"].as_str()?,
                (i, item["groveReceivedAt"].as_u64().unwrap_or_default()),
            ))
        })
        .collect();
    let directory = visuals::directory().ok();
    let plan_publications: std::collections::HashSet<_> = saved
        .rich_plans
        .revisions
        .iter()
        .filter_map(|revision| revision.publication.as_ref().map(|r| &r.publication_id))
        .collect();
    let insert_visual = |out: &mut Inventory<'_>, index, reference: &visuals::Reference| {
        let (position, received) = indices
            .get(reference.item_id.as_str())
            .copied()
            .unwrap_or_default();
        let modified_time = directory
            .as_deref()
            .and_then(|dir| visuals::publication_path(dir, reference).ok())
            .map_or(0, |path| modified(&path));
        let content = if out.search_content {
            visuals::read(reference).map_or_default(|html| readable_html(&html))
        } else {
            String::new()
        };
        let row = out.insert(
            format!("visual:{}", reference.publication_id),
            reference.title.clone(),
            "HTML",
            if received != 0 {
                received
            } else {
                modified_time
            },
            content,
            Target::Visual(reference.clone()),
        );
        row.series = Some(format!("{}:visual:{}", saved.key, reference.visual_id));
        row.sequence = (position, index);
    };
    for (index, reference) in saved.visuals.iter().enumerate() {
        if plan_publications.contains(&reference.publication_id) {
            continue;
        }
        insert_visual(out, index, reference);
    }
    let roots = crate::rich_plan::plan_roots(saved);
    for (index, revision) in saved.rich_plans.revisions.iter().enumerate() {
        let plan = &revision.document;
        let text = plan.markdown_body();
        let received = indices
            .get(revision.message_id.as_str())
            .map_or(0, |entry| entry.1);
        let time = if received != 0 {
            received
        } else {
            crate::rich_plan::safe_path(Path::new(&saved.cwd), &revision.source, &roots)
                .ok()
                .map_or(0, |path| modified(&path))
        };
        let series = format!("{}:plan:{}", saved.key, plan.plan_id);
        let row = out.insert(
            format!(
                "plan:{}:{}:{}",
                plan.plan_id.len(),
                plan.plan_id,
                plan.revision_id
            ),
            plan.title.clone(),
            "HTML",
            time,
            text,
            revision.publication.clone().map_or_else(
                || Target::SavedPlan {
                    session: saved.key.clone(),
                    revision: std::sync::Arc::new(revision.clone()),
                },
                Target::Visual,
            ),
        );
        row.series = Some(series);
        row.sequence = (index, 0);
    }
    // Publication-only grants need a receipt in the session itself.
    if !include_retained {
        return;
    }
    for (id, time, document) in [description(&saved.key), review(&saved.key)]
        .into_iter()
        .flatten()
    {
        let anchor = document.anchor(saved);
        if saved.visuals.iter().any(|reference| {
            reference.item_id == anchor && reference.turn_id.starts_with(document.marker())
        }) {
            continue;
        }
        // The host commits the immutable bundle before the provider journals
        // its receipt. Use that bundle on both sides of attachment, without
        // creating a new publication while listing older, unbundled results.
        if indices.contains_key(anchor.as_str()) && document.snapshot().checkout == saved.cwd {
            if let Some(reference) = directory.as_deref().and_then(|dir| {
                let revision = document.publication_revision().ok()?;
                visuals::existing_publication(dir, &saved.key, &anchor, &revision, true)
                    .ok()
                    .flatten()
            }) {
                insert_visual(out, saved.visuals.len(), &reference);
                continue;
            }
        }
        let text = match &document {
            ResultDocument::Review(r) => r.markdown(),
            ResultDocument::Description(d) => d.markdown(),
        };
        out.insert(
            id,
            document.title(),
            "HTML",
            time,
            text,
            Target::Change {
                session: saved.key.clone(),
                anchor,
                document,
            },
        );
    }
}
pub fn current_change(
    saved: &crate::provider::SavedSession,
    reference: &visuals::Reference,
) -> Option<ResultDocument> {
    let (_, _, doc) = if reference.turn_id.starts_with("grove-review-") {
        review(&saved.key)?
    } else if reference.turn_id.starts_with("grove-description-") {
        description(&saved.key)?
    } else {
        return None;
    };
    if doc.snapshot().checkout != saved.cwd
        || doc.anchor(saved) != reference.item_id
        || doc.publication_revision().ok()? != reference.turn_id
        || reference.scope != visuals::digest(saved.key.as_bytes())
    {
        return None;
    }
    doc.verify_owner(&saved.key).ok()?;
    Some(doc)
}
fn description(key: &str) -> Option<(String, u64, ResultDocument)> {
    let store = change_description_store::Store::open().ok()?;
    let source = store.source_for_session(key).ok()??;
    let result = store.load(&source).ok()??;
    let time = modified(&store.result_path(&source).ok()?);
    Some((
        format!("description:{}", source.identity().ok()?),
        time,
        ResultDocument::Description(result.into()),
    ))
}
fn review(key: &str) -> Option<(String, u64, ResultDocument)> {
    let store = change_result_store::Store::<Review>::open().ok()?;
    let source = store.source_for_session(key).ok()??;
    let result = store.load(&source).ok()??;
    let time = modified(&store.result_path(&source).ok()?);
    Some((
        format!("review:{}", source.identity().ok()?),
        time,
        ResultDocument::Review(result.into()),
    ))
}
