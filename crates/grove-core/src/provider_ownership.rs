//! Process-lifetime ownership of native threads across Grove configurations sharing a provider store.
//! CLI-owned threads outside Grove still rely on the native provider's refusal.
use crate::provider::{Provider, SavedSession};
use fs_err::{File, OpenOptions};
use std::fmt::Write as _;
use std::path::PathBuf;

/// A pending fork writes a new target; an established fork resumes its current ID.
pub(crate) fn native_write_target(saved: &SavedSession) -> Option<&str> {
    match saved.provider {
        Provider::Codex
            if saved
                .fork_origin
                .as_ref()
                .is_some_and(|origin| origin.source_thread.is_some()) =>
        {
            None
        }
        Provider::Codex => saved.thread_id.as_deref(),
        Provider::Claude => saved
            .pending_edit
            .as_ref()
            .and_then(|edit| edit.claude_fork_id.as_deref())
            .or_else(|| {
                saved
                    .claude_resume
                    .as_ref()
                    .map(|resume| resume.fork_id.as_str())
            })
            .or(saved.thread_id.as_deref()),
    }
}

pub(crate) struct ThreadOwnership {
    directories: Vec<PathBuf>,
    provider: Provider,
    held: Vec<(String, File)>,
}
impl ThreadOwnership {
    pub(crate) fn new(provider: Provider) -> Result<Self, String> {
        let environment = crate::env_path::session_environment()
            .map_or_else(|| std::env::vars().collect(), |env| env.to_vec());
        let store = crate::connections::credential_key(provider, &environment);
        let base = dirs::data_local_dir()
            .ok_or("Cannot locate the user data directory for conversation ownership")?;
        Ok(Self {
            directories: vec![
                base.join("grove")
                    .join("provider-ownership")
                    .join(digest_name(&store)),
                crate::storage::config_dir()
                    .map_err(|e| e.to_string())?
                    .join("provider-ownership"),
            ],
            provider,
            held: Vec::new(),
        })
    }
    pub(crate) fn claim(&mut self, id: &str) -> Result<(), String> {
        if self.held.iter().any(|(held, _)| held == id) {
            return Ok(());
        }
        // Native identifiers never become paths; namespaces keep providers independent.
        let name = digest_name(&format!("{}:{id}", self.provider.label()));
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use fs_err::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        // Keep the configuration-scoped lock for older running Grove processes.
        // Acquire as one group so failure leaves no partially claimed thread.
        let mut acquired = Vec::new();
        for directory in &self.directories {
            fs_err::create_dir_all(directory).map_err(|e| e.to_string())?;
            let file = options
                .open(directory.join(&name))
                .map_err(|e| e.to_string())?;
            file.try_lock().map_err(|error| match error {
            std::fs::TryLockError::WouldBlock => format!("{} conversation is already open in another Grove process. Close its existing session, then reconnect. The conversation identity was preserved.", self.provider.label()),
            std::fs::TryLockError::Error(error) => format!("Could not establish {} conversation ownership: {error}", self.provider.label()),
        })?;
            acquired.push((id.into(), file));
        }
        self.held.extend(acquired);
        // Keep the lock file: unlinking a locked inode would permit a second owner.
        Ok(())
    }
}
fn digest_name(value: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, value.as_bytes());
    digest
        .as_ref()
        .iter()
        .fold(String::with_capacity(64), |mut output, byte| {
            let _ = write!(output, "{byte:02x}");
            output
        })
}
impl Drop for ThreadOwnership {
    fn drop(&mut self) {
        // Release explicitly before close: another thread can fork briefly while
        // these descriptors are live, retaining the same OS lock until exec.
        for (_, file) in &self.held {
            let _ = file.unlock();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ownership_refuses_duplicate_threads_and_releases_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        for provider in [Provider::Codex, Provider::Claude] {
            let owner = || ThreadOwnership {
                directories: vec![dir.path().into()],
                provider,
                held: Vec::new(),
            };
            let mut first = owner();
            first.claim("../../native-thread").unwrap();
            first.claim("../../native-thread").unwrap();
            let mut second = owner();
            assert!(second
                .claim("../../native-thread")
                .unwrap_err()
                .contains("already open"));
            second.claim("different-thread").unwrap();
            drop(first);
            second.claim("../../native-thread").unwrap();
        }
    }
    #[test]
    fn ownership_child_process() {
        let Some(thread) = std::env::var_os("GROVE_OWNERSHIP_TEST_THREAD") else {
            return;
        };
        let provider = if std::env::var("GROVE_OWNERSHIP_TEST_PROVIDER").unwrap() == "codex" {
            Provider::Codex
        } else {
            Provider::Claude
        };
        let mut owner = ThreadOwnership::new(provider).unwrap();
        let result = owner.claim(thread.to_str().unwrap());
        if std::env::var_os("GROVE_OWNERSHIP_TEST_CONFLICT").is_some() {
            assert!(result.unwrap_err().contains("already open"));
        } else {
            result.unwrap();
            if std::env::var_os("GROVE_OWNERSHIP_TEST_HOLD").is_some() {
                use std::io::Write;
                println!("lock acquired");
                std::io::stdout().flush().unwrap();
                std::thread::park();
            }
        }
    }
    #[test]
    fn ownership_is_exclusive_across_processes() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["codex", "claude"] {
            let thread = crate::identity::random_id().unwrap();
            let command = |config: &str| {
                let mut child = std::process::Command::new(std::env::current_exe().unwrap());
                child
                    .args([
                        "--exact",
                        "provider_ownership::tests::ownership_child_process",
                        "--nocapture",
                    ])
                    .env("GROVE_CONFIG_DIR", dir.path().join(config))
                    .env("XDG_DATA_HOME", dir.path().join("data"))
                    .env("CODEX_HOME", dir.path().join("codex"))
                    .env("CLAUDE_CONFIG_DIR", dir.path().join("claude"))
                    .env("GROVE_OWNERSHIP_TEST_THREAD", &thread)
                    .env("GROVE_OWNERSHIP_TEST_PROVIDER", name)
                    .env_remove("GROVE_OWNERSHIP_TEST_CONFLICT")
                    .env_remove("GROVE_OWNERSHIP_TEST_HOLD");
                child
            };
            let mut owner = command("first")
                .env("GROVE_OWNERSHIP_TEST_HOLD", "1")
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            use std::io::BufRead;
            let ready = std::io::BufReader::new(owner.stdout.take().unwrap())
                .lines()
                .map_while(Result::ok)
                .any(|line| line.contains("lock acquired"));
            assert!(ready, "owner exited before acquiring lock");
            let run = |conflict| {
                let mut child = command("second");
                if conflict {
                    child.env("GROVE_OWNERSHIP_TEST_CONFLICT", "1");
                }
                let output = child.output().unwrap();
                assert!(
                    output.status.success(),
                    "{} {}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
            };
            run(true);
            owner.kill().unwrap();
            owner.wait().unwrap();
            run(false);
        }
    }
    #[test]
    fn providers_have_independent_native_namespaces() {
        let dir = tempfile::tempdir().unwrap();
        let mut codex = ThreadOwnership {
            directories: vec![dir.path().into()],
            provider: Provider::Codex,
            held: Vec::new(),
        };
        let mut claude = ThreadOwnership {
            directories: vec![dir.path().into()],
            provider: Provider::Claude,
            held: Vec::new(),
        };
        codex.claim("same-id").unwrap();
        claude.claim("same-id").unwrap();
        assert_eq!(fs_err::read_dir(dir.path()).unwrap().count(), 2);
    }
}
