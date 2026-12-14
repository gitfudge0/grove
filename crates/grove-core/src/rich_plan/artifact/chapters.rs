//! Project each change into the overview and a chapter from the same data.
use super::{decision, escape, exhibit, markdown_html, AssetSnapshot};
use crate::rich_plan::{Flow, Implementation, PlanPresentation};
use std::fmt::Write as _;

pub(super) fn flow(body: &mut String, flow: &Flow) {
    // Keep labels as data, including newlines and the shared diagram DSL's delimiters.
    let Ok(json) = serde_json::to_string(flow) else {
        let mut text = String::new();
        flow.markdown(&mut text);
        let _ = write!(body, "<pre>{}</pre>", escape(&text));
        return;
    };
    let _ = write!(
        body,
        r#"<doc-flow data-plan-flow="{}"></doc-flow>"#,
        escape(&json)
    );
}

pub(super) fn table<T: AsRef<str>, V: AsRef<str>, R: IntoIterator<Item = V>>(
    body: &mut String,
    columns: &[T],
    rows: impl IntoIterator<Item = R>,
) {
    body.push_str("<table class=\"plan-table\"><thead><tr>");
    for column in columns {
        let _ = write!(body, "<th scope=\"col\">{}</th>", escape(column.as_ref()));
    }
    body.push_str("</tr></thead><tbody>");
    for row in rows {
        body.push_str("<tr>");
        for (column, value) in columns.iter().zip(row) {
            let _ = write!(
                body,
                "<td data-column=\"{}\">{}</td>",
                escape(column.as_ref()),
                escape(value.as_ref())
            );
        }
        body.push_str("</tr>");
    }
    body.push_str("</tbody></table>");
}

fn list(body: &mut String, title: &str, items: &[String], ordered: bool) {
    if items.is_empty() {
        return;
    }
    let tag = if ordered { "ol" } else { "ul" };
    let _ = write!(body, "<h3>{title}</h3><{tag}>");
    for text in items {
        let _ = write!(body, "<li>{}</li>", escape(text));
    }
    let _ = write!(body, "</{tag}>");
}

pub(super) fn render(
    body: &mut String,
    plan: &Implementation,
    presentation: &PlanPresentation,
    introduction: &str,
    assets: &[AssetSnapshot],
) {
    let titles = |ids: &[String]| {
        ids.iter()
            .filter_map(|id| {
                plan.chapters
                    .iter()
                    .find(|c| c.id == *id)
                    .map(|c| c.title.as_str())
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    body.push_str("<section id=\"overview\"><h2>Overview</h2>");
    if introduction != presentation.outcome {
        let _ = write!(body, "<p>{}</p>", escape(&presentation.outcome));
    }
    table(
        body,
        &["Change", "Who notices", "Acceptance criteria", "Size", "PR"],
        plan.chapters.iter().map(|c| {
            [
                c.title.clone(),
                c.who.clone(),
                c.criteria.join(" · "),
                c.size.clone(),
                c.pr.clone(),
            ]
        }),
    );
    body.push_str("<h3>Slices</h3>");
    table(
        body,
        &["PR", "Changes", "Depends on"],
        plan.slices.iter().map(|s| {
            [
                s.pr.clone(),
                titles(&s.chapters),
                if s.depends_on.is_empty() {
                    "None".into()
                } else {
                    s.depends_on.join(", ")
                },
            ]
        }),
    );
    if let Some(chart) = &plan.flow {
        flow(body, chart);
    }
    if !presentation.flow.is_empty() {
        body.push_str("<ol>");
        for step in &presentation.flow {
            let _ = write!(
                body,
                "<li><strong>{}</strong> — {}</li>",
                escape(&step.title),
                escape(&step.detail)
            );
        }
        body.push_str("</ol>");
    }
    list(body, "Included", &presentation.included, false);
    list(body, "Deferred", &presentation.deferred, false);
    list(
        body,
        "Success criteria",
        &presentation.success_criteria,
        false,
    );
    list(
        body,
        "Revision changes (authored)",
        &presentation.revision_changes,
        false,
    );
    body.push_str("</section>");

    for c in &plan.chapters {
        let id = crate::visuals::digest(c.id.as_bytes());
        let _ = write!(
            body,
            "<section id=\"chapter-{id}\"><h2>{}</h2>",
            escape(&c.title)
        );
        body.push_str("<h3>a. What changes</h3>");
        table(
            body,
            &["Situation", "Example", "Today", "Planned"],
            c.situations
                .iter()
                .map(|r| [&r.situation, &r.example, &r.today, &r.planned]),
        );
        body.push_str("<h3>b. Decision</h3>");
        if c.decisions.is_empty() {
            body.push_str("<p>None</p>");
        }
        for d in &c.decisions {
            decision(body, d);
        }
        body.push_str("<h3>c. How it works</h3>");
        for item in &c.exhibits {
            exhibit(body, item, assets);
        }
        body.push_str("<h3>d. Code</h3>");
        table(
            body,
            &["File", "Change"],
            c.files.iter().map(|f| [&f.path, &f.note]),
        );
        for sketch in &c.sketches {
            let _ = write!(
                body,
                "<p><strong>Code sketch</strong> · {}</p><pre><code>{}</code></pre>",
                escape(&sketch.language),
                escape(&sketch.text)
            );
        }
        body.push_str("<h3>e. Checks</h3>");
        table(
            body,
            &["Covers", "Test file", "What it proves"],
            c.checks.iter().map(|r| [&r.covers, &r.file, &r.proves]),
        );
        body.push_str("</section>");
    }

    body.push_str("<section id=\"delivery\"><h2>Delivery</h2><h3>Commits</h3><ol>");
    for commit in &plan.delivery.commits {
        let _ = write!(
            body,
            "<li><strong>{}</strong> · {}<br>{}</li>",
            escape(&commit.title),
            escape(&titles(&commit.chapters)),
            escape(&commit.why)
        );
    }
    body.push_str("</ol>");
    list(body, "Release order", &plan.delivery.release, true);
    list(body, "Production steps", &plan.delivery.production, true);
    list(body, "Risks", &presentation.risks, false);
    body.push_str("</section>");
    if let Some(appendix) = &plan.appendix {
        let _ = write!(
            body,
            "<section id=\"appendix\"><h2>Appendix</h2>{}</section>",
            markdown_html(appendix)
        );
    }
}
