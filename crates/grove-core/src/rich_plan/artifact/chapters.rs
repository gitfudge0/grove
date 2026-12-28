//! Show the behavior first. Keep technical evidence attached to each change.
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

pub(super) fn list(body: &mut String, title: &str, items: &[String], ordered: bool) {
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

fn chapter_id(id: &str) -> String {
    format!("chapter-{}", crate::visuals::digest(id.as_bytes()))
}

fn walkthrough(body: &mut String, plan: &Implementation) {
    body.push_str(r#"<div class="plan-cases"><div class="case-switch" role="group" aria-label="Choose a scenario">"#);
    for (index, case) in plan.scenarios.iter().enumerate() {
        let _ = write!(
            body,
            r#"<button type="button" aria-controls="case-{index}" aria-pressed="{}">{}</button>"#,
            index == 0,
            escape(&case.label)
        );
    }
    body.push_str("</div>");
    for (index, case) in plan.scenarios.iter().enumerate() {
        let _ = write!(
            body,
            r#"<div id="case-{index}" class="plan-case"{}><div class="case-result" role="status"><p>{}</p><strong>{}</strong></div><ol>"#,
            if index == 0 { "" } else { " hidden" },
            escape(&case.example),
            escape(&case.outcome)
        );
        for step in &case.steps {
            let _ = write!(
                body,
                r##"<li><div><a data-chapter href="#{}">{}</a>"##,
                chapter_id(&step.chapter),
                escape(&step.action)
            );
            if let Some(condition) = &step.condition {
                let _ = write!(body, "<span>{}</span>", escape(condition));
            }
            body.push_str("</div>");
            if let Some(otherwise) = &step.otherwise {
                let _ = write!(
                    body,
                    "<div><small>Otherwise</small>{}</div>",
                    escape(otherwise)
                );
            }
            body.push_str("</li>");
        }
        body.push_str("</ol></div>");
    }
    body.push_str("</div>");
}

pub(super) fn render(
    body: &mut String,
    plan: &Implementation,
    presentation: &PlanPresentation,
    introduction: &str,
    assets: &[AssetSnapshot],
    global: &[crate::rich_plan::Decision],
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
    body.push_str(r#"<section id="overview"><h2>What changes</h2>"#);
    if introduction != presentation.outcome {
        let _ = write!(body, "<p>{}</p>", escape(&presentation.outcome));
    }
    let mut promoted = false;
    if !plan.scenarios.is_empty() {
        walkthrough(body, plan);
    } else if let Some(chart) = &plan.flow {
        flow(body, chart);
    } else if let Some(first) = plan.chapters.first().and_then(|c| c.exhibits.first()) {
        exhibit(body, first, assets);
        promoted = true;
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
    body.push_str("</section>");
    if !global.is_empty() || plan.chapters.iter().any(|c| !c.decisions.is_empty()) {
        body.push_str(r#"<section id="decisions"><h2>Decisions</h2>"#);
        for d in global {
            decision(body, d);
        }
        for c in &plan.chapters {
            if !c.decisions.is_empty() {
                let _ = write!(body, "<h3>{}</h3>", escape(&c.title));
                for d in &c.decisions {
                    decision(body, d);
                }
            }
        }
        body.push_str("</section>");
    }
    body.push_str(r#"<section id="review"><h2>Scope and release checks</h2>"#);
    list(body, "Risks", &presentation.risks, false);
    list(
        body,
        "Success criteria",
        &presentation.success_criteria,
        false,
    );
    list(body, "Included", &presentation.included, false);
    list(body, "Deferred", &presentation.deferred, false);
    body.push_str(
        r#"</section><section id="implementation" data-reading="build"><h2>Implementation</h2>"#,
    );
    if !plan.scenarios.is_empty() {
        if let Some(chart) = &plan.flow {
            body.push_str("<details><summary>Full flow</summary>");
            flow(body, chart);
            body.push_str("</details>");
        }
    }
    for (index, c) in plan.chapters.iter().enumerate() {
        let _ = write!(
            body,
            r#"<details class="plan-chapter" id="{}"><summary><strong>{}</strong><span>{} · {}</span></summary><div><p>{}</p>"#,
            chapter_id(&c.id),
            escape(&c.title),
            escape(&c.pr),
            escape(&c.size),
            escape(&c.who)
        );
        if !plan.scenarios.is_empty() {
            body.push_str(r##"<a href="#overview" data-back-to-case>Back to scenario</a>"##);
        }
        list(body, "Acceptance criteria", &c.criteria, false);
        table(
            body,
            &["Situation", "Example", "Today", "Planned"],
            c.situations
                .iter()
                .map(|r| [&r.situation, &r.example, &r.today, &r.planned]),
        );
        let mut exhibits = c
            .exhibits
            .iter()
            .skip(usize::from(promoted && index == 0))
            .peekable();
        if exhibits.peek().is_some() {
            body.push_str("<h3>How it works</h3>");
        }
        for item in exhibits {
            exhibit(body, item, assets);
        }
        body.push_str("<h3>Code</h3>");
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
        body.push_str("<h3>Checks</h3>");
        table(
            body,
            &["Covers", "Test file", "What it proves"],
            c.checks.iter().map(|r| [&r.covers, &r.file, &r.proves]),
        );
        body.push_str("</div></details>");
    }
    body.push_str(r#"</section><section id="delivery" data-reading="build"><h2>Delivery</h2><details><summary>Pull requests and dependencies</summary>"#);
    table(
        body,
        &["PR", "Changes", "Depends on"],
        plan.slices.iter().map(|s| {
            [
                s.pr.clone(),
                titles(&s.chapters),
                if s.depends_on.is_empty() {
                    "Independent".into()
                } else {
                    s.depends_on.join(", ")
                },
            ]
        }),
    );
    body.push_str("</details><details><summary>Commit sequence</summary><ol>");
    for commit in &plan.delivery.commits {
        let _ = write!(
            body,
            "<li><strong>{}</strong> · {}<br>{}</li>",
            escape(&commit.title),
            escape(&titles(&commit.chapters)),
            escape(&commit.why)
        );
    }
    body.push_str("</ol></details>");
    list(body, "Release order", &plan.delivery.release, true);
    list(body, "Production steps", &plan.delivery.production, true);
    body.push_str("</section>");
    if let Some(appendix) = &plan.appendix {
        let _ = write!(
            body,
            r#"<section id="appendix"><h2>Appendix</h2><details><summary>Reference</summary><div>{}</div></details></section>"#,
            markdown_html(appendix)
        );
    }
}
