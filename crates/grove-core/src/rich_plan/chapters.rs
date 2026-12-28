//! Chapter plans share decisions, assets and publication with the other plan bodies.
use super::{exhibit_markdown, Decision, Exhibit};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fmt::Write as _};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Implementation {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenarios: Vec<Scenario>,
    pub chapters: Vec<Chapter>,
    pub slices: Vec<Slice>,
    pub flow: Option<Flow>,
    pub delivery: Delivery,
    pub appendix: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub label: String,
    pub example: String,
    pub outcome: String,
    pub steps: Vec<ScenarioStep>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenarioStep {
    pub chapter: String,
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub otherwise: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chapter {
    pub id: String,
    pub title: String,
    pub who: String,
    pub size: String,
    pub pr: String,
    pub criteria: Vec<String>,
    pub situations: Vec<Situation>,
    #[serde(default)]
    pub decisions: Vec<Decision>,
    pub exhibits: Vec<Exhibit>,
    pub files: Vec<FileChange>,
    #[serde(default)]
    pub sketches: Vec<Sketch>,
    pub checks: Vec<Check>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Situation {
    pub situation: String,
    pub example: String,
    pub today: String,
    pub planned: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileChange {
    pub path: String,
    pub note: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sketch {
    pub language: String,
    pub text: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub covers: String,
    pub file: String,
    pub proves: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slice {
    pub pr: String,
    pub chapters: Vec<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delivery {
    pub commits: Vec<Commit>,
    pub release: Vec<String>,
    pub production: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Commit {
    pub title: String,
    pub chapters: Vec<String>,
    pub why: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flow {
    pub nodes: Vec<FlowNode>,
    pub edges: Vec<FlowEdge>,
    #[serde(default)]
    pub groups: Vec<FlowGroup>,
    #[serde(default)]
    pub grid: Vec<Vec<Option<String>>>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowNode {
    pub id: String,
    pub label: String,
    pub sublabel: Option<String>,
    #[serde(default = "box_shape")]
    pub shape: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowEdge {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    #[serde(default)]
    pub dashed: bool,
    #[serde(default)]
    pub removed: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowGroup {
    pub label: String,
    pub nodes: Vec<String>,
}

fn box_shape() -> String {
    "box".into()
}

fn count(name: &str, n: usize, min: usize, max: usize) -> Result<(), String> {
    if !(min..=max).contains(&n) {
        return Err(format!("{name} requires {min} to {max} entries"));
    }
    Ok(())
}
fn text(value: &str, max: usize) -> Result<(), String> {
    if value.trim().is_empty() || value.len() > max {
        return Err(format!(
            "Expected nonblank chapter or diagram text of at most {max} bytes"
        ));
    }
    Ok(())
}
fn strings(values: &[String], max: usize) -> Result<(), String> {
    count("List", values.len(), 1, max)?;
    values.iter().try_for_each(|s| text(s, 1000))
}
pub(super) fn validate_table(columns: &[String], rows: &[Vec<String>]) -> Result<(), String> {
    strings(columns, 8)?;
    count("Table rows", rows.len(), 1, 32)?;
    for row in rows {
        count("Table cells", row.len(), columns.len(), columns.len())?;
        strings(row, 8)?;
    }
    Ok(())
}
impl Flow {
    pub(super) fn validate(&self) -> Result<(), String> {
        count("Flow nodes", self.nodes.len(), 1, 32)?;
        count("Flow edges", self.edges.len(), 0, 64)?;
        count("Flow groups", self.groups.len(), 0, 12)?;
        let mut ids = HashSet::new();
        for n in &self.nodes {
            text(&n.id, 80)?;
            text(&n.label, 160)?;
            if let Some(s) = &n.sublabel {
                text(s, 240)?;
            }
            if !ids.insert(&n.id)
                || !matches!(n.shape.as_str(), "box" | "pill" | "diamond" | "actor")
            {
                return Err("Duplicate flow node or unknown shape".into());
            }
        }
        for e in &self.edges {
            if let Some(label) = &e.label {
                text(label, 160)?;
            }
            if !ids.contains(&e.from) || !ids.contains(&e.to) {
                return Err("Unknown flow endpoint".into());
            }
        }
        for group in &self.groups {
            text(&group.label, 160)?;
            strings(&group.nodes, 32)?;
            if group.nodes.iter().any(|id| !ids.contains(id)) {
                return Err("Unknown group node".into());
            }
        }
        if let Some(first) = self.grid.first() {
            count("Grid height", self.grid.len(), 1, 12)?;
            count("Grid width", first.len(), 1, 12)?;
            for row in &self.grid {
                if row.len() != first.len() || row.iter().flatten().any(|id| !ids.remove(id)) {
                    return Err("Use a rectangular grid with each node once".into());
                }
            }
            if !ids.is_empty() {
                return Err("Missing grid node".into());
            }
        }
        Ok(())
    }

    pub(super) fn markdown(&self, out: &mut String) {
        for n in &self.nodes {
            let _ = writeln!(
                out,
                "- {} · {} {}",
                n.id,
                n.label,
                n.sublabel.as_deref().unwrap_or_default()
            );
        }
        for edge in &self.edges {
            let _ = writeln!(
                out,
                "- {} {} {} {}{}",
                edge.from,
                if edge.dashed { "⇢" } else { "→" },
                edge.to,
                edge.label.as_deref().unwrap_or_default(),
                if edge.removed { " (removed)" } else { "" }
            );
        }
        for g in &self.groups {
            let _ = writeln!(out, "- {} · {}", g.label, g.nodes.join(", "));
        }
    }
}

impl Implementation {
    pub(super) fn validate(&self) -> Result<(), String> {
        count("Chapters", self.chapters.len(), 1, 12)?;
        for c in &self.chapters {
            for field in [&c.id, &c.title, &c.size, &c.pr] {
                text(field, 160)?;
            }
            text(&c.who, 500)?;
            strings(&c.criteria, 12)?;
            count("Situations", c.situations.len(), 1, 12)?;
            for s in &c.situations {
                for field in [&s.situation, &s.example, &s.today, &s.planned] {
                    text(field, 1000)?;
                }
            }
            count("Chapter exhibits", c.exhibits.len(), 1, 8)?;
            count("Files", c.files.len(), 1, 32)?;
            for file in &c.files {
                text(&file.path, 500)?;
                text(&file.note, 1000)?;
            }
            count("Sketches", c.sketches.len(), 0, 8)?;
            for sketch in &c.sketches {
                text(&sketch.language, 40)?;
                text(&sketch.text, 16384)?;
            }
            count("Checks", c.checks.len(), 1, 24)?;
            for check in &c.checks {
                text(&check.covers, 1000)?;
                text(&check.file, 500)?;
                text(&check.proves, 1000)?;
            }
        }
        count("Scenarios", self.scenarios.len(), 0, 8)?;
        let mut labels = HashSet::new();
        for case in &self.scenarios {
            text(&case.label, 160)?;
            if !labels.insert(case.label.trim().to_lowercase()) {
                return Err("Use distinct scenario labels".into());
            }
            text(&case.example, 1000)?;
            text(&case.outcome, 1000)?;
            count("Scenario steps", case.steps.len(), 1, 12)?;
            for step in &case.steps {
                if !self.chapters.iter().any(|c| c.id == step.chapter) {
                    return Err("Unknown scenario chapter".into());
                }
                text(&step.action, 1000)?;
                if step.otherwise.is_some() && step.condition.is_none() {
                    return Err("Give a condition for the alternative scenario step".into());
                }
                for field in step.condition.iter().chain(&step.otherwise) {
                    text(field, 1000)?;
                }
            }
        }
        count("Slices", self.slices.len(), 1, 12)?;
        let mut prs = HashSet::new();
        let mut assigned = HashSet::new();
        for slice in &self.slices {
            text(&slice.pr, 160)?;
            if slice.depends_on.len() > 12
                || slice.depends_on.iter().any(|pr| !prs.contains(pr))
                || !prs.insert(&slice.pr)
            {
                return Err("Use distinct slices that depend only on earlier PRs".into());
            }
            strings(&slice.chapters, 12)?;
            for id in &slice.chapters {
                if !assigned.insert(id)
                    || !self
                        .chapters
                        .iter()
                        .any(|c| &c.id == id && c.pr == slice.pr)
                {
                    return Err("Slice must match each chapter's PR".into());
                }
            }
        }
        if assigned.len() != self.chapters.len() {
            return Err("Assign each chapter to a slice".into());
        }
        if let Some(flow) = &self.flow {
            flow.validate()?;
        }
        count("Commits", self.delivery.commits.len(), 1, 32)?;
        for commit in &self.delivery.commits {
            text(&commit.title, 160)?;
            text(&commit.why, 1000)?;
            strings(&commit.chapters, 12)?;
            for id in &commit.chapters {
                if !self.chapters.iter().any(|c| &c.id == id) {
                    return Err("Unknown commit chapter".into());
                }
                assigned.remove(id);
            }
        }
        if !assigned.is_empty() {
            return Err("Cover every chapter in the commit sequence".into());
        }
        strings(&self.delivery.release, 12)?;
        strings(&self.delivery.production, 12)?;
        if let Some(value) = &self.appendix {
            text(value, 65536)?;
        }
        Ok(())
    }
    pub(super) fn markdown(&self, out: &mut String, risks: &[String]) {
        for case in &self.scenarios {
            let _ = writeln!(
                out,
                "\n## {}\n\n{} → {}",
                case.label, case.example, case.outcome
            );
            for step in &case.steps {
                let _ = write!(out, "- **{}** ({})", step.action, step.chapter);
                if let Some(condition) = &step.condition {
                    let _ = write!(out, " · {condition}");
                }
                if let Some(otherwise) = &step.otherwise {
                    let _ = write!(out, " · Otherwise, {otherwise}");
                }
                out.push('\n');
            }
        }
        out.push_str("\n## Changes\n");
        for c in &self.chapters {
            let _ = writeln!(
                out,
                "- **{}** ({}) · {} · {} · {} · {}",
                c.title,
                c.id,
                c.who,
                c.criteria.join(", "),
                c.size,
                c.pr
            );
        }
        out.push_str("\n## Slices\n");
        for s in &self.slices {
            let _ = writeln!(
                out,
                "- {} · {} (depends on {})",
                s.pr,
                s.chapters.join(", "),
                if s.depends_on.is_empty() {
                    "nothing".into()
                } else {
                    s.depends_on.join(", ")
                }
            );
        }
        if let Some(flow) = &self.flow {
            out.push_str("\n## Flow\n");
            flow.markdown(out);
        }
        for c in &self.chapters {
            let _ = writeln!(out, "\n## {}\n\n### What changes", c.title);
            for s in &c.situations {
                let _ = writeln!(
                    out,
                    "- {} · Example: {} · Today: {} · Planned: {}",
                    s.situation, s.example, s.today, s.planned
                );
            }
            if !c.decisions.is_empty() {
                out.push_str("\n### Decision\n");
            }
            for d in &c.decisions {
                let _ = writeln!(out, "- {}", d.prompt);
                for o in &d.options {
                    let _ = writeln!(out, "  - {} · {}", o.label, o.description);
                }
            }
            out.push_str("\n### How it works\n");
            for e in &c.exhibits {
                out.push_str(&exhibit_markdown(e));
            }
            out.push_str("\n### Code\n");
            for f in &c.files {
                let _ = writeln!(out, "- {} · {}", f.path, f.note);
            }
            for s in &c.sketches {
                out.push_str("\n**Code sketch**\n");
                out.push_str(&exhibit_markdown(&Exhibit::Code {
                    language: s.language.clone(),
                    text: s.text.clone(),
                    source: None,
                }));
            }
            out.push_str("\n### Checks\n");
            for t in &c.checks {
                let _ = writeln!(out, "- {} · {} · {}", t.covers, t.file, t.proves);
            }
        }
        out.push_str("\n## Delivery\n\n### Commits\n");
        for (i, c) in self.delivery.commits.iter().enumerate() {
            let _ = writeln!(
                out,
                "{}. {} ({}) · {}",
                i + 1,
                c.title,
                c.chapters.join(", "),
                c.why
            );
        }
        for (heading, items) in [
            ("Release order", self.delivery.release.as_slice()),
            ("Production steps", &self.delivery.production),
            ("Risks", risks),
        ] {
            let _ = writeln!(out, "\n### {heading}");
            for item in items {
                let _ = writeln!(out, "- {item}");
            }
        }
        if let Some(a) = &self.appendix {
            let _ = writeln!(out, "\n## Appendix\n\n{a}");
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::rich_plan::{PlanStore, GUIDANCE};
    use serde_json::{json, Value};

    fn import(value: &Value) -> Result<(), String> {
        let root = tempfile::tempdir().unwrap();
        let name = "sample.grove-plan.json";
        fs_err::write(root.path().join(name), value.to_string()).unwrap();
        PlanStore::default().import(
            "message",
            name,
            root.path().to_str().unwrap(),
            &[root.path().into()],
        )
    }

    #[test]
    fn guidance_example_is_a_valid_implementation_plan() {
        let example = GUIDANCE
            .split_once("```grove-plan\n")
            .unwrap()
            .1
            .split_once("\n```")
            .unwrap()
            .0;
        let doc: Value = serde_json::from_str(example).unwrap();
        assert!(doc["implementation"]["chapters"].is_array());
        import(&doc).unwrap();
    }

    #[test]
    fn reject_invalid_chapters_and_flow_references() {
        let mut sample: Value = serde_json::from_str(include_str!("chapters.json")).unwrap();
        import(&sample).unwrap();
        for (path, bad) in [
            ("/chapters/0/title", json!("é".repeat(81))),
            ("/chapters/0/checks", json!([])),
            ("/chapters/0/files/0/note", json!(" ")),
            ("/chapters/0/sketches/0/text", json!("x".repeat(16385))),
            ("/chapters/0/exhibits/0/kind", json!("unknown")),
            ("/chapters/0/exhibits/0/rows/0", json!(["short"])),
            ("/slices/0/chapters", json!(["unrelated"])),
            ("/delivery/commits/0/chapters", json!(["missing"])),
            ("/flow/nodes/0/shape", json!("triangle")),
            ("/flow/edges/0/from", json!("missing")),
            ("/flow/grid", json!([["mail", "mail"]])),
            (
                "/flow/nodes",
                json!(vec![json!({"id":"n","label":"Node"}); 33]),
            ),
        ] {
            let mut doc = sample.clone();
            *doc["implementation"].pointer_mut(path).unwrap() = bad;
            assert!(import(&doc).is_err(), "accepted {path}");
        }
        let mut flow = sample["implementation"]["flow"].clone();
        flow["kind"] = json!("flow");
        sample["implementation"]["chapters"][0]["exhibits"][0] = flow;
        import(&sample).unwrap();
        sample["markdown"] = json!("Mixed");
        assert!(import(&sample).is_err());
    }
}
