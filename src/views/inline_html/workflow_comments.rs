//! Update only the embedded Grove runtime in the viewer copy of a workflow.
//! Stored revisions and their source view retain the original signed-off bytes.

const SCRIPT: &str = include_str!("../../../vendor/workflow-document/htmlplan.js");

pub(super) fn unify(source: &mut String) {
    // Workflow documents end in one Grove script after their escaped content.
    // Don't touch scripts in exhibits, or an unfamiliar document format.
    let Some(start) = source.rfind("<script>/* htmlplan.js — runtime for coding artifacts.")
    else {
        return;
    };
    let Some(end) = source[start..].find("</script></body>") else {
        return;
    };
    let range = start + "<script>".len()..start + end;
    if &source[range.clone()] != SCRIPT {
        source.replace_range(range, SCRIPT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_only_the_runtime_of_saved_workflows() {
        let prefix = "<script>window.__groveWorkflow=true;</script><main><button data-grove-action=\"approve\">Approve</button></main><script>";
        let mut viewer = format!(
            "{prefix}/* htmlplan.js — runtime for coding artifacts. */ openComment()</script></body></html>"
        );
        unify(&mut viewer);
        assert_eq!(viewer, format!("{prefix}{SCRIPT}</script></body></html>"));
        assert!(!viewer.contains("openComment("));
        assert!(!viewer.contains("nw-cbtn"));
        assert!(viewer.contains("Review response"));
        assert!(viewer.contains("action: 'plan-draft'"));
        let mut report = format!("{prefix}/* htmlplan.js — runtime for coding artifacts. */ old()</script></body></html><script>initialView()</script>");
        unify(&mut report);
        assert_eq!(report, format!("{viewer}<script>initialView()</script>"));
    }

    #[test]
    fn leaves_other_scripts_untouched() {
        let html = "<script>example()</script></body></html>";
        let mut viewer = html.to_owned();
        unify(&mut viewer);
        assert_eq!(viewer, html);
    }
}
