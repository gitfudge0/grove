//! Controller-only composition. The host supplies an opaque stable identity,
//! never its draft. File picks are deliberately not reopened after a restart.
use super::*;
use crate::{entities::codex_session::CodexSession, views::codex_view::CodexView};
use grove_core::{
    provider::SavedComposerDraft,
    storage::{config_dir, write_atomic_private},
    visuals::digest,
};
use std::{cell::Cell, path::Path, rc::Rc};

fn identity(host: &str, owner: &str, kind: &str) -> String {
    digest(
        serde_json::json!([host, owner, kind])
            .to_string()
            .as_bytes(),
    )
}

fn save(root: &Path, draft: &SavedComposerDraft) -> Result<()> {
    let path = root.join(&draft.id);
    if draft.text.is_empty() && draft.reference.is_none() && draft.images.is_empty() {
        match fs_err::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    } else {
        fs_err::create_dir_all(root)?;
        write_atomic_private(&path, &serde_json::to_vec(draft)?)?;
    }
    Ok(())
}

fn load(root: &Path, id: &str) -> Option<SavedComposerDraft> {
    let path = root.join(id);
    if path.metadata().ok()?.len() > 32 * 1024 * 1024 {
        return None;
    }
    let draft: SavedComposerDraft = serde_json::from_slice(&fs_err::read(path).ok()?).ok()?;
    (draft.id == id).then_some(draft)
}

fn writer(cx: &mut Context<Machines>) -> channel::UnboundedSender<SavedComposerDraft> {
    let (tx, mut rx) = channel::unbounded::<SavedComposerDraft>();
    cx.background_executor()
        .spawn(async move {
            let Ok(root) = config_dir().map(|dir| dir.join("remote-drafts")) else {
                return;
            };
            while let Some(mut draft) = rx.next().await {
                while let Ok(next) = rx.try_recv() {
                    draft = next;
                }
                if let Err(e) = save(&root, &draft) {
                    eprintln!("Could not persist connected session draft: {e}");
                }
            }
        })
        .detach();
    tx
}

pub(super) fn watch(
    host: &str,
    owner: &str,
    session: &Entity<CodexSession>,
    view: &Entity<CodexView>,
    side: &Entity<InputState>,
    w: &mut Window,
    cx: &mut Context<Machines>,
) -> Vec<gpui::Subscription> {
    let main_id = identity(host, owner, "main");
    let side_id = identity(host, owner, "side");
    let load_main = main_id.clone();
    let load_side = side_id.clone();
    let read = cx.background_executor().spawn(async move {
        let root = config_dir().ok()?.join("remote-drafts");
        Some((load(&root, &load_main), load(&root, &load_side)))
    });
    let main_changed = Rc::new(Cell::new(false));
    let side_changed = Rc::new(Cell::new(false));
    let main_dirty = main_changed.clone();
    let side_dirty = side_changed.clone();
    let mut last = SavedComposerDraft {
        id: main_id,
        text: String::new(),
        images: vec![],
        reference: None,
    };
    let main_tx = writer(cx);
    let main_watch = cx.observe(session, move |_, session, cx| {
        let saved = &session.read(cx).state.saved;
        if saved.draft != last.text
            || saved.draft_images != last.images
            || saved.draft_reference != last.reference
        {
            main_dirty.set(true);
            last.text.clone_from(&saved.draft);
            last.images.clone_from(&saved.draft_images);
            last.reference.clone_from(&saved.draft_reference);
            let _ = main_tx.unbounded_send(last.clone());
        }
    });
    let side_tx = writer(cx);
    let side_watch = cx.subscribe(side, move |_, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            side_dirty.set(true);
            let _ = side_tx.unbounded_send(SavedComposerDraft {
                id: side_id.clone(),
                text: input.read(cx).value().to_string(),
                images: vec![],
                reference: None,
            });
        }
    });
    let view = view.downgrade();
    let input = side.downgrade();
    cx.spawn_in(w, async move |_, cx| {
        let Some((main, side)) = read.await else {
            return;
        };
        if let Some(draft) = main.filter(|_| !main_changed.get()) {
            let _ = view.update_in(cx, |view, w, cx| view.restore_remote_draft(draft, w, cx));
        }
        if let Some(draft) = side.filter(|_| !side_changed.get()) {
            let _ = input.update_in(cx, |input, w, cx| {
                if input.value().is_empty() {
                    input.set_value(draft.text, w, cx);
                }
            });
        }
    })
    .detach();
    vec![main_watch, side_watch]
}

#[test]
fn drafts_are_private_per_host_session_and_composer_and_clear_on_delivery() {
    let dir = tempfile::tempdir().unwrap();
    let id = identity("laptop", "owner", "main");
    let mut draft = SavedComposerDraft {
        id: id.clone(),
        text: "unsent".into(),
        images: vec![],
        reference: None,
    };
    save(dir.path(), &draft).unwrap();
    assert_eq!(load(dir.path(), &id).unwrap().text, "unsent");
    for other in [
        identity("laptop", "owner", "side"),
        identity("laptop", "other", "main"),
        identity("other", "owner", "main"),
    ] {
        assert!(load(dir.path(), &other).is_none());
    }
    draft.text.clear();
    save(dir.path(), &draft).unwrap();
    assert!(load(dir.path(), &id).is_none());
}
