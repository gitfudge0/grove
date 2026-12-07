//! Publisher API and durable retry state for explicitly shared immutable publications.
mod auth;
use crate::{storage, visuals};
pub use auth::{Authorization, Config, Session};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, time::Duration};
use url::Url;

/// Only explicit HTML artifacts can be published. Workflow results and migrated transcript
/// documents are local even when their persisted representation is an HTML bundle.
pub fn eligible(reference: &visuals::Reference, workflow: bool) -> bool {
    !workflow && !crate::artifacts::legacy_reports::is_report(reference)
}

pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(45)))
        .max_redirects(0)
        .build()
        .into()
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Share {
    pub id: String,
    pub url: String,
    pub publication_id: String,
    pub title: String,
}

fn api_error(err: ureq::Error) -> String {
    match err {
        ureq::Error::StatusCode(401) => "Your sharing session expired. Sign in again.".into(),
        ureq::Error::StatusCode(403) => "This publisher cannot manage this link.".into(),
        ureq::Error::StatusCode(410) => {
            "This link was revoked. Create a new link to share again.".into()
        }
        ureq::Error::StatusCode(413) => {
            "The artifact exceeds the upload limit or your account’s available storage.".into()
        }
        ureq::Error::StatusCode(429) => {
            "The sharing quota or request limit was reached. Try again later.".into()
        }
        ureq::Error::StatusCode(code) => format!("The sharing service returned HTTP {code}."),
        _ => "Could not reach the sharing service. Check your connection and retry.".into(),
    }
}

impl Session {
    fn endpoint(&self) -> Url {
        self.config
            .origin
            .join("/v1/shares")
            .expect("validated origin")
    }
    fn auth(&self) -> String {
        format!("Bearer {}", self.token)
    }
    fn validate(&self, share: Share) -> Result<Share, String> {
        let url = Url::parse(&share.url).map_err(|_| "Invalid share URL.")?;
        let expected_path = format!("/s/{}", share.id);
        if url.origin() != self.config.origin.origin()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.path() != expected_path
            || share.id.len() != 48
            || !share.id.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("The sharing service returned an invalid link.".into());
        }
        Ok(share)
    }
    pub fn list(&self) -> Result<Vec<Share>, String> {
        #[derive(Deserialize)]
        struct List {
            shares: Vec<Share>,
        }
        let list: List = agent()
            .get(self.endpoint().as_str())
            .header("Authorization", self.auth())
            .call()
            .map_err(api_error)?
            .body_mut()
            .read_json()
            .map_err(|_| "Invalid link list.")?;
        list.shares.into_iter().map(|s| self.validate(s)).collect()
    }
    fn journal_path(&self, publication: &str) -> Result<PathBuf, String> {
        let name = visuals::digest(
            format!(
                "{}\n{}\n{}",
                self.config.origin, self.publisher, publication
            )
            .as_bytes(),
        );
        let dir = storage::config_dir()
            .map_err(|e| e.to_string())?
            .join("artifact-shares");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(dir.join(name))
    }
    fn lock(&self, publication: &str) -> Result<(PathBuf, fs::File), String> {
        let path = self.journal_path(publication)?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.with_extension("lock"))
            .map_err(|e| e.to_string())?;
        lock.lock().map_err(|e| e.to_string())?;
        Ok((path, lock))
    }
    pub fn publish(&self, reference: &visuals::Reference) -> Result<Share, String> {
        let (html, workflow) = visuals::read_with_provenance(reference)?;
        if !eligible(reference, workflow) {
            return Err("Only explicitly published HTML artifacts can be shared.".into());
        }
        let (path, _lock) = self.lock(&reference.publication_id)?;
        let key = request_key(&path)?;
        let response = agent().post(self.endpoint().as_str()).header("Authorization",self.auth())
            .header("Idempotency-Key",key.as_str())
            .send_json(serde_json::json!({"publication_id":reference.publication_id,"title":reference.title,"html":html}));
        if matches!(response, Err(ureq::Error::StatusCode(410))) {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
        let share: Share = response
            .map_err(api_error)?
            .body_mut()
            .read_json()
            .map_err(|_| "Invalid publication acknowledgement.")?;
        if share.publication_id != reference.publication_id {
            return Err("The service acknowledged a different revision.".into());
        }
        self.validate(share)
    }
    pub fn revoke(&self, share: &Share) -> Result<(), String> {
        let (path, _lock) = self.lock(&share.publication_id)?;
        let mut endpoint = self.endpoint();
        endpoint
            .path_segments_mut()
            .expect("validated origin")
            .push(&share.id);
        agent()
            .delete(endpoint.as_str())
            .header("Authorization", self.auth())
            .call()
            .map_err(api_error)?;
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Callers hold the publication lock until the HTTP acknowledgement is handled.
fn request_key(path: &std::path::Path) -> Result<String, String> {
    match fs::read_to_string(path) {
        Ok(key) => Ok(key),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let key = auth::random()?;
            storage::write_atomic_private(path, key.as_bytes()).map_err(|e| e.to_string())?;
            Ok(key)
        }
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn share_eligibility_excludes_grove_workflows_and_migrated_reports() {
        let mut reference:visuals::Reference=serde_json::from_value(serde_json::json!({
            "scope":"scope", "publication_id":"publication", "visual_id":"visual", "revision_id":"revision",
            "source_digest":"digest", "title":"Example", "item_id":"item", "turn_id":"turn"
        })).unwrap();
        assert!(eligible(&reference, false));
        assert!(!eligible(&reference, true));
        reference.turn_id = crate::artifacts::legacy_reports::fence_revision(0);
        assert!(!eligible(&reference, false));
        reference.turn_id = crate::artifacts::legacy_reports::link_revision("report.html");
        assert!(!eligible(&reference, false));
    }

    #[test]
    fn retry_key_survives_reopen_and_rotates_after_revocation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("publication");
        let first = request_key(&path).unwrap();
        assert_eq!(first, request_key(&path).unwrap());
        fs::remove_file(&path).unwrap();
        assert_ne!(first, request_key(&path).unwrap());
    }
}
