use super::*;
#[test]
fn searchable_html_uses_visible_text() {
    assert_eq!(documents::readable_html("<head><title>Page</title></head><b>Cold</b> start<script>private</script><style>style</style>"),"Cold start");
}
#[test]
fn explicit_deliverable_survives_for_both_providers_and_open_rechecks_file() {
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.pdf");
        std::fs::write(&path, b"%PDF-1.7").unwrap();
        let mut saved = SavedSession::empty(
            "test".into(),
            provider,
            "Project".into(),
            dir.path().display().to_string(),
        );
        saved.items.push(serde_json::json!({"id":"one","type":"agentMessage","text":"<grove-review-summary>Finished.\nDeliverable: [Report](report.pdf)</grove-review-summary>"}));
        saved.items.push(
            serde_json::json!({"id":"two","type":"agentMessage","text":"Read [Other](report.pdf)"}),
        );
        let rows = conversation_artifacts(&saved);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, "PDF");
        assert_eq!(rows[0].title, "Report");
        assert!(matches!(
            rows[0].open_document(),
            Ok(OpenDocument::Local(_))
        ));
        std::fs::remove_file(&path).unwrap();
        assert!(rows[0].open_document().is_err());
    }
}

fn delivered(key: &str, project: &str, root: &Path, file: &str) -> SavedSession {
    std::fs::write(root.join(file), format!("{project} {file}")).unwrap();
    let mut saved = SavedSession::empty(
        key.into(),
        codex::Provider::Codex,
        project.into(),
        root.display().to_string(),
    );
    saved.items.push(serde_json::json!({"id":"reply","type":"agentMessage","text":format!("<grove-review-summary>Done\nDeliverable: [{file}]({file})</grove-review-summary>")}));
    saved
}

#[test]
fn published_file_and_delivery_link_share_a_row() {
    for (provider, tool) in [
        (codex::Provider::Codex, "render_html"),
        (codex::Provider::Claude, "mcp__grove_visuals__render_html"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let mut saved = delivered("catalog", "project", root.path(), "board.html");
        saved.provider = provider;
        saved.items.push(serde_json::json!({"id":"publish","type":"mcpToolCall","tool":tool,"arguments":{"path":root.path().join("board.html")}}));
        assert_eq!(
            conversation_artifacts(&saved)[0].file_opening(),
            Some(FileOpening::Browser)
        );
        saved.visuals.push(serde_json::from_value(serde_json::json!({"scope":"scope","visual_id":"board","revision_id":"revision","publication_id":"publication","source_digest":"digest","item_id":"publish","turn_id":"turn","title":"Published board"})).unwrap());
        let rows = conversation_artifacts(&saved);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Published board");
    }
}

#[test]
fn local_artifact_routes_use_the_delivered_format() {
    let root = tempfile::tempdir().unwrap();
    for (extensions, expected) in [
        (
            "txt md markdown csv tsv png jpg jpeg gif webp",
            FileOpening::Preview,
        ),
        ("html htm", FileOpening::Browser),
        ("pdf xlsx ods docx odt pptx odp", FileOpening::External),
    ] {
        for ext in extensions.split_whitespace() {
            let file = format!("sample.{}", ext.to_uppercase());
            let session = delivered("catalog", "project", root.path(), &file);
            let rows = conversation_artifacts(&session);
            assert_eq!(rows.len(), 1, "{file}");
            assert_eq!(rows[0].file_opening(), Some(expected), "{file}");
        }
    }
}

#[test]
fn workspace_hydrates_scoped_archives_and_prefers_live_snapshots() {
    let tmp = tempfile::tempdir().unwrap();
    let active = tmp.path().join("active");
    let archive = tmp.path().join("archive");
    std::fs::create_dir_all(&active).unwrap();
    std::fs::create_dir_all(&archive).unwrap();
    for (dir, key, project, file) in [
        (&active, "current", "App", "previous.txt"),
        (&active, "dormant", "App", "dormant.txt"),
        (&archive, "archived", "App", "archived.txt"),
        (&archive, "other", "Elsewhere", "other.txt"),
    ] {
        let saved = delivered(key, project, tmp.path(), file);
        std::fs::write(
            dir.join(format!("{key}.json")),
            serde_json::to_vec(&saved).unwrap(),
        )
        .unwrap();
    }
    let live = delivered("current", "App", tmp.path(), "current.txt");
    let rows = load_workspace_in(
        vec![live],
        |project, _| project == "App",
        &[active, archive],
    )
    .unwrap();
    let titles: std::collections::BTreeSet<_> = rows.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(
        titles,
        ["archived.txt", "current.txt", "dormant.txt"]
            .into_iter()
            .collect()
    );
    assert!(rows.iter().all(|row| row.content.contains("App")));
}

#[test]
fn latest_plan_revision_opens_saved_body_even_after_source_file_disappears() {
    let tmp = tempfile::tempdir().unwrap();
    let mut saved = SavedSession::empty(
        "owner".into(),
        codex::Provider::Claude,
        "App".into(),
        tmp.path().display().to_string(),
    );
    for (revision, body) in [("r1", "First revision"), ("r2", "Changed revision")] {
        saved.rich_plans.revisions.push(serde_json::from_value(serde_json::json!({
            "message_id":revision,"source":"missing.grove-plan.json","assets":[],
            "document":{"schema_version":1,"plan_id":"stable","revision_id":revision,"title":"Plan","markdown":body}
        })).unwrap());
    }
    let rows = conversation_artifacts(&saved);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].content.as_ref(), "Changed revision");
    let OpenDocument::Html(html) = rows[0].open_document().unwrap() else {
        panic!("expected plan HTML")
    };
    assert!(html.contains("Changed revision"));
}

#[cfg(unix)]
#[test]
fn replacing_a_delivered_file_with_a_symlink_cannot_open_an_external_target() {
    let root = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let saved = delivered("owner", "App", root.path(), "report.txt");
    let rows = conversation_artifacts(&saved);
    let target = other.path().join("outside.txt");
    std::fs::write(&target, "External").unwrap();
    let path = root.path().join("report.txt");
    std::fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert!(rows[0].open_document().is_err());
    assert!(conversation_artifacts(&saved).is_empty());
}

#[test]
fn historical_fences_are_artifacts_only_under_legacy_transcript_policy() {
    let dir = tempfile::tempdir().unwrap();
    let mut saved = SavedSession::empty(
        "old".into(),
        codex::Provider::Codex,
        String::new(),
        dir.path().display().to_string(),
    );
    saved.items.push(serde_json::json!({"id":"old","type":"agentMessage","text":"```html\n<html><head><title>Previous report</title></head><body>Some text</body></html>\n```"}));
    assert!(conversation_artifacts(&saved).is_empty());
    saved.html_policy = visuals::HtmlPolicy::Legacy;
    let rows = conversation_artifacts(&saved);
    assert_eq!(rows[0].title, "Previous report");
    assert_eq!(rows[0].content.as_ref(), "Some text");
}
