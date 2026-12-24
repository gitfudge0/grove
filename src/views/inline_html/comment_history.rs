//! Private to this controller. A publication revision has one history even when
//! its viewer is recreated or the runtime gives its session a new numeric ID.
use super::*;
use grove_core::{storage::write_atomic_private, visuals::digest};
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
struct Record {
    snapshot: String,
    overall: String,
}

#[derive(Default, Clone)]
pub(super) struct History {
    path: Option<PathBuf>,
    saved: Record,
}

impl History {
    pub(super) fn open(root: Option<&Path>, token: &str) -> io::Result<Self> {
        let path = root.map(|p| p.join(digest(token.as_bytes())));
        let saved = Self::read(path.as_deref())?;
        Ok(Self { path, saved })
    }
    fn read(path: Option<&Path>) -> io::Result<Record> {
        let Some(path) = path else {
            return Ok(Record::default());
        };
        match fs_err::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Record::default()),
            Err(e) => Err(e),
        }
    }
    pub(super) fn current(&self) -> bool {
        self.path.is_none()
            || Self::read(self.path.as_deref()).is_ok_and(|record| record == self.saved)
    }
    fn save(&mut self, record: Record) -> io::Result<()> {
        if record == self.saved {
            return Ok(());
        }
        if let Some(path) = &self.path {
            // A stale window must not overwrite a newer revision of the draft.
            if Self::read(Some(path))? != self.saved {
                return Err(io::Error::other(
                    "Comments changed in another window. Reopen this artifact.",
                ));
            }
            let parent = path
                .parent()
                .ok_or_else(|| io::Error::other("Invalid comment history path"))?;
            fs_err::create_dir_all(parent)?;
            write_atomic_private(path, &serde_json::to_vec(&record)?).map_err(io::Error::other)?;
        }
        self.saved = record;
        Ok(())
    }
    pub(super) fn snapshot(&self) -> &str {
        &self.saved.snapshot
    }
    pub(super) fn overall(&self) -> &str {
        &self.saved.overall
    }
    pub(super) fn update(&mut self, snapshot: &str, overall: &str) -> io::Result<()> {
        self.save(Record {
            snapshot: snapshot.into(),
            overall: overall.into(),
        })
    }
    pub(super) fn sent_notes(&self) -> Vec<(String, String)> {
        let Ok(snapshot) = serde_json::from_str::<serde_json::Value>(self.snapshot()) else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for t in snapshot["threads"].as_array().into_iter().flatten() {
            let name = t["anchor"]["name"].as_str().unwrap_or("Comment");
            for note in t["notes"].as_array().into_iter().flatten() {
                if note["sent"] == true {
                    rows.push((
                        format!("{} · {name}", t["no"].as_u64().unwrap_or_default()),
                        note["text"].as_str().unwrap_or_default().into(),
                    ));
                }
            }
        }
        for note in snapshot["sentOverall"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|value| value.as_str())
        {
            rows.push(("Overall note".into(), note.into()));
        }
        rows
    }
    pub(super) fn accepted(&mut self) -> io::Result<()> {
        if self.saved.snapshot.is_empty() {
            return Ok(());
        }
        let mut draft: serde_json::Value = serde_json::from_str(self.snapshot())?;
        if !draft.is_object() {
            return Err(io::Error::other("Invalid comment snapshot"));
        }
        for thread in draft["threads"].as_array_mut().into_iter().flatten() {
            for note in thread["notes"].as_array_mut().into_iter().flatten() {
                if note.is_object() {
                    note["sent"] = true.into();
                }
            }
        }
        if !self.overall().trim().is_empty() {
            let note = self.overall().trim();
            if let Some(sent) = draft["sentOverall"].as_array_mut() {
                sent.push(note.into());
            } else {
                draft["sentOverall"] = serde_json::json!([note]);
            }
        }
        self.update(&draft.to_string(), "")
    }
}

impl HtmlArtifact {
    pub(super) fn persist_overall(&mut self, cx: &mut Context<Self>) {
        if !self.annotations.reviewing || self.report_sending {
            return;
        }
        let Some(input) = &self.report_input else {
            return;
        };
        let overall = input.read(cx).value().to_string();
        let snapshot = self.history.snapshot().to_owned();
        if let Err(error) = self.history.update(&snapshot, &overall) {
            self.workflow_status = error.to_string();
            cx.notify();
        }
    }
}

#[test]
fn drafts_and_sent_notes_survive_reopen_per_revision() {
    let dir = tempfile::tempdir().unwrap();
    let open = |id| History::open(Some(dir.path()), id).unwrap();
    let mut first = open("v1");
    let mut stale = open("v1");
    let snapshot = r#"{"threads":[{"notes":[{"text":"A"},{"text":"B"}]}],"incomplete":[]}"#;
    first.update(snapshot, "Overall").unwrap();
    assert!(stale.update("different", "").is_err());
    assert_eq!(open("v1").snapshot(), snapshot);
    assert_eq!(open("v1").overall(), "Overall");
    assert_eq!(open("v2").snapshot(), "");
    open("v2").update(snapshot, "Other").unwrap();
    first.accepted().unwrap();
    let sent: serde_json::Value = serde_json::from_str(open("v1").snapshot()).unwrap();
    assert_eq!(sent["threads"][0]["notes"][1]["sent"], true);
    assert_eq!(sent["sentOverall"][0], "Overall");
    assert_eq!(open("v1").sent_notes().len(), 3);
    assert_eq!(open("v2").snapshot(), snapshot);
    assert_eq!(open("v2").overall(), "Other");
}
