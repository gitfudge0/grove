//! Verify the same actor receipt and durable viewer source used by the desktop.
use grove_core::{
    change_artifacts::ResultDocument,
    codex::{self, Action, Connection},
    visuals,
};
use std::time::{Duration, Instant};

pub fn attach(connection: &Connection, reference: &visuals::Reference) -> Result<(), String> {
    connection
        .handle
        .send(Action::AttachChangeArtifact(reference.clone()))?;
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let state = connection
            .updates
            .recv_timeout(left)
            .map_err(|_| "The provider did not acknowledge the artifact receipt")?;
        if let Some(error) = state.error {
            return Err(error);
        }
        if state.saved.visuals.iter().any(|r| r == reference) {
            return Ok(());
        }
    }
}

pub fn verify_reopen(
    key: &str,
    doc: &ResultDocument,
    reference: &visuals::Reference,
) -> Result<(), String> {
    let saved = codex::load_active_session(key)?;
    let anchor = doc.anchor(&saved);
    if reference.item_id != anchor
        || !saved
            .items
            .iter()
            .any(|item| item["type"] == "agentMessage" && item["id"] == anchor)
    {
        return Err("Published artifact has no retained provider response".into());
    }
    if saved.visuals.iter().filter(|r| *r == reference).count() != 1 {
        return Err("Reopened session lost or duplicated the artifact".into());
    }
    let (source, host) = visuals::read_with_provenance(reference)?;
    if !host
        || !source.contains("Coverage and verification")
        || !source.contains(&grove_core::workflow_document::escape(
            &doc.snapshot().fingerprint,
        ))
    {
        return Err(
            "Reopened artifact lost host provenance, coverage, or snapshot identity".into(),
        );
    }
    for _ in 0..2 {
        let reopened = doc.publish(key, &anchor)?;
        if &reopened != reference || visuals::read(&reopened)? != source {
            return Err("Repeated reopening changed the saved artifact".into());
        }
    }
    let rows = grove_core::artifacts::conversation_artifacts(&saved);
    let mut captured = 0;
    for row in rows {
        if row.publication()?.as_ref() == Some(reference) {
            captured += 1;
        }
    }
    if captured != 1 {
        return Err(format!(
            "Expected one saved artifact in Checkout; got {captured}"
        ));
    }
    println!("PASS published {} and reopened exact bytes twice; retained provider response and one Checkout row; session {} publication {}",doc.title(),key,reference.publication_id);
    Ok(())
}

/// PR metadata is read from GitHub for the explicit URL captured in the snapshot.
pub fn verify_snapshot(snapshot: &grove_core::change_description::Snapshot) -> Result<(), String> {
    let path = std::path::Path::new(&snapshot.checkout);
    let remote = matches!(
        snapshot.scope,
        grove_core::change_description::Scope::PullRequest { .. }
    );
    for attempt in 0..3 {
        match grove_core::change_description::snapshot_is_current(path, snapshot) {
            Ok(true) => return Ok(()),
            Ok(false) => return Err("The captured source changed during the live smoke".into()),
            Err(_) if remote && attempt < 2 => {
                std::thread::sleep(Duration::from_secs(1 << attempt));
            }
            Err(error) => return Err(error),
        }
    }
    unreachable!()
}
