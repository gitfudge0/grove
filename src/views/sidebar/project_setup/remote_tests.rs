use super::*;

#[gpui::test]
fn reviewing_a_remote_preserves_source_drafts_without_creating_a_checkout(
    cx: &mut gpui::TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("chosen-checkout");
    let canonical_destination = directory
        .path()
        .canonicalize()
        .unwrap()
        .join("chosen-checkout");
    let (setup, cx) = tests::fixture(cx);
    cx.update(|window, cx| {
        setup.update(cx, |setup, cx| {
            setup.path_input.update(cx, |input, cx| {
                input.set_value("~/Projects/local-draft", window, cx);
            });
            setup.set_remote(true, window, cx);
            setup.url_input.update(cx, |input, cx| {
                input.set_value("git@example.org:team/atlas.git", window, cx);
            });
            setup.destination_input.update(cx, |input, cx| {
                input.set_value(destination.to_string_lossy().into_owned(), window, cx);
            });
            setup.choose(window, cx);
            assert_eq!(setup.state.step, AddProjectStep::Details);
            assert_eq!(setup.name_input.read(cx).value().as_ref(), "atlas");
            assert!(!destination.exists());
            setup.name_input.update(cx, |input, cx| {
                input.set_value("Atlas tools", window, cx);
            });
            setup.back(window, cx);
            setup.set_remote(false, window, cx);
            assert_eq!(
                setup.path_input.read(cx).value().as_ref(),
                "~/Projects/local-draft"
            );
            setup.set_remote(true, window, cx);
            setup.choose(window, cx);
            assert_eq!(setup.name_input.read(cx).value().as_ref(), "Atlas tools");
            assert_eq!(
                std::path::Path::new(&setup.state.path),
                canonical_destination
            );
        });
    });
    assert!(!destination.exists());
}

#[gpui::test]
fn remote_source_reports_url_and_destination_errors_on_the_affected_field(
    cx: &mut gpui::TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let (setup, cx) = tests::fixture(cx);
    cx.update(|window, cx| {
        setup.update(cx, |setup, cx| {
            setup.set_remote(true, window, cx);
            setup.url_input.update(cx, |input, cx| {
                input.set_value("not a repository URL", window, cx);
            });
            setup.choose(window, cx);
            assert_eq!(setup.state.step, AddProjectStep::PickSource);
            assert!(setup.state.note.is_some());
            assert!(!setup.destination_error);
            setup.url_input.update(cx, |input, cx| {
                input.set_value("https://example.org/atlas.git", window, cx);
            });
            setup.destination_input.update(cx, |input, cx| {
                input.set_value(directory.path().to_string_lossy().into_owned(), window, cx);
            });
            setup.choose(window, cx);
            assert_eq!(setup.state.step, AddProjectStep::PickSource);
            assert!(setup.state.note.is_some());
            assert!(setup.destination_error);
        });
    });
}
