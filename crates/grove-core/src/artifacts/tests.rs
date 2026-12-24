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
        fs_err::write(&path, b"%PDF-1.7").unwrap();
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
        assert_eq!(rows[0].session_kind(), "PDF");
        assert_eq!(rows[0].title, "Report");
        assert!(matches!(
            rows[0].open_document(),
            Ok(OpenDocument::Local(_))
        ));
        fs_err::remove_file(&path).unwrap();
        assert!(rows[0].open_document().is_err());
    }
}

fn delivered(key: &str, project: &str, root: &Path, file: &str) -> SavedSession {
    fs_err::write(root.join(file), format!("{project} {file}")).unwrap();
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
    fs_err::create_dir_all(&active).unwrap();
    fs_err::create_dir_all(&archive).unwrap();
    for (dir, key, project, file) in [
        (&active, "current", "App", "previous.txt"),
        (&active, "dormant", "App", "dormant.txt"),
        (&archive, "archived", "App", "archived.txt"),
        (&archive, "other", "Elsewhere", "other.txt"),
    ] {
        let saved = delivered(key, project, tmp.path(), file);
        fs_err::write(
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
    assert_eq!(rows.len(), 2);
    let groups = artifact_groups(&rows);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].len(), 2);
    for (&index, expected) in groups[0].iter().zip(["Changed revision", "First revision"]) {
        assert_eq!(rows[index].session_kind(), "Plan");
        assert_eq!(rows[index].content.as_ref(), expected);
        let OpenDocument::Html(html) = rows[index].open_document().unwrap() else {
            panic!("expected plan HTML")
        };
        assert!(html.contains(expected));
    }
}

#[cfg(unix)]
#[test]
fn replacing_a_delivered_file_with_a_symlink_cannot_open_an_external_target() {
    let root = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let saved = delivered("owner", "App", root.path(), "report.txt");
    let rows = conversation_artifacts(&saved);
    let target = other.path().join("outside.txt");
    fs_err::write(&target, "External").unwrap();
    let path = root.path().join("report.txt");
    fs_err::remove_file(&path).unwrap();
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
    assert_eq!(rows[0].session_kind(), "Report");
    assert_eq!(rows[0].content.as_ref(), "Some text");
}

#[test]
fn session_kind_follows_retained_receipts_instead_of_titles() {
    let mut saved = SavedSession::empty(
        "owner".into(),
        codex::Provider::Claude,
        String::new(),
        String::new(),
    );
    for (turn, expected) in [
        ("grove-review-abc", "Review"),
        ("grove-description-abc", "Description"),
        ("normal", "Report"),
    ] {
        let reference: visuals::Reference = serde_json::from_value(serde_json::json!({
            "scope":"scope","visual_id":"visual","revision_id":"rev","publication_id":"pub",
            "source_digest":"digest","item_id":"item","turn_id":turn,"title":"Plan",
            "presentation":{"mode":"document","width":800,"height":480}
        }))
        .unwrap();
        saved.visuals = vec![reference];
        let rows = conversation_artifacts(&saved);
        assert_eq!(rows[0].session_kind(), expected);
        assert_eq!(rows[0].kind, "HTML");
        assert!(rows[0].file_opening().is_none());
    }
    saved.rich_plans.revisions.push(serde_json::from_value(serde_json::json!({
        "message_id":"item","source":"missing.grove-plan.json","assets":[],
        "publication":saved.visuals[0],
        "document":{"schema_version":1,"plan_id":"stable","revision_id":"r1","title":"Report","markdown":"Plan body"}
    })).unwrap());
    let rows = conversation_artifacts(&saved);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].session_kind(), "Plan");
    assert_eq!(rows[0].published_reference(), Some(&saved.visuals[0]));
}

#[test]
fn visual_history_uses_transcript_order_and_scopes_lineage_to_the_owner() {
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        let mut saved = SavedSession::empty("owner".into(), provider, "App".into(), String::new());
        for (id, time) in [("first", 42), ("other", 41), ("last", 42)] {
            saved
                .items
                .push(serde_json::json!({"id":id,"groveReceivedAt":time}));
        }
        // Recovery can append an older receipt after the newer one.
        for (id, visual, title) in [
            ("last", "board", "Renamed"),
            ("other", "unrelated", "Renamed"),
            ("first", "board", "Original"),
        ] {
            saved.visuals.push(
                serde_json::from_value(serde_json::json!({
                    "scope":"scope","visual_id":visual,"revision_id":id,"publication_id":id,
                    "source_digest":"digest","item_id":id,"turn_id":"turn","title":title
                }))
                .unwrap(),
            );
        }
        let mut rows = conversation_artifacts(&saved);
        let groups = artifact_groups(&rows);
        assert_eq!(groups.len(), 2);
        let history = &groups[0];
        assert_eq!(history.len(), 2);
        assert_eq!(rows[history[0]].title, "Renamed");
        assert_eq!(rows[history[1]].title, "Original");
        assert_ne!(rows[history[0]].id, rows[history[1]].id);
        assert_eq!(
            rows[history[1]]
                .publication()
                .unwrap()
                .unwrap()
                .publication_id,
            "first"
        );

        saved.key = "fork".into();
        rows.extend(conversation_artifacts(&saved));
        assert_eq!(artifact_groups(&rows).len(), 4);
    }
}

#[test]
fn inline_publication_matches_only_identical_deliveries() {
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        let root = tempfile::tempdir().unwrap();
        let mut saved = delivered("catalog", "project", root.path(), "board.html");
        saved.provider = provider;
        saved.visuals.push(serde_json::from_value(serde_json::json!({"scope":"scope","visual_id":"board","revision_id":"revision","publication_id":"publication","source_digest":visuals::digest(b"project board.html"),"item_id":"publish","turn_id":"turn","title":"Board"})).unwrap());
        for rows in [
            conversation_artifacts(&saved),
            remote_artifacts(&saved, true),
        ] {
            assert_eq!(rows.len(), 1);
            let text = "[Open](board.html)\n\nSee [details](board.html).\n\n[Other](other.html)";
            let filtered = DeliveryLinks::parse(text, "reply")
                .filtered(text, |k| rows[0].delivery_links.iter().any(|v| v == k));
            assert_eq!(
                filtered.as_deref(),
                Some("See [details](board.html).\n\n[Other](other.html)")
            );
        }
        assert_eq!(
            remote_artifacts(&saved, false)[0].delivery_links,
            [] as [String; 0]
        );
        fs_err::write(root.path().join("board.html"), "project board.html\n").unwrap();
        assert_eq!(remote_artifacts(&saved, true).len(), 1);
        fs_err::write(root.path().join("board.html"), "changed").unwrap();
        assert_eq!(conversation_artifacts(&saved).len(), 2);
    }
}

#[test]
fn inline_publication_normalizes_delivered_document_before_filtering_links() {
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        let root = tempfile::tempdir().unwrap();
        let mut saved = delivered("catalog", "project", root.path(), "board.html");
        saved.provider = provider;
        let html =
            "<!doctype html><html><head><title>Preview</title></head><body>Notes</body></html>";
        fs_err::write(root.path().join("board.html"), format!("{html}\n")).unwrap();
        let input: visuals::Input =
            serde_json::from_value(serde_json::json!({"title":"Board","html":html})).unwrap();
        let bundle = visuals::prepare(&input, root.path(), &[], false).unwrap();
        let reference =
            visuals::publish(root.path(), "catalog", "publish", "turn", &input, bundle).unwrap();
        saved.visuals.push(reference);
        for rows in [
            conversation_artifacts(&saved),
            remote_artifacts(&saved, true),
        ] {
            assert_eq!(rows.len(), 1);
            let text = "[Open the interactive mock](board.html)\n\n[Other](other.html)";
            assert_eq!(
                DeliveryLinks::parse(text, "reply")
                    .filtered(text, |key| rows[0].delivery_links.iter().any(|v| v == key))
                    .as_deref(),
                Some("[Other](other.html)")
            );
        }
        fs_err::write(
            root.path().join("board.html"),
            html.replace("Notes", "Updated"),
        )
        .unwrap();
        assert_eq!(remote_artifacts(&saved, true).len(), 2);
    }
}
