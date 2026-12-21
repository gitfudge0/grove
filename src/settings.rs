//! The settings/storage Global.
//!
//! No new storage format and no new file: `grove_core::storage::{load, save,
//! persist}` and `Store` are used exactly as the iced app uses them
//! (`src/app/mod.rs:178`). Only the debounce mechanism differs — the iced app
//! counts 4 × 60ms ticks (`ZOOM_SAVE_QUIET_TICKS`,
//! `src/gui/update/mod.rs:52-56`); spec §4 replaces that with a single 250ms
//! timer shared by every setting, not just zoom.

use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use gpui::{AppContext as _, BorrowAppContext as _, Task};
#[cfg(test)]
use grove_core::storage;
use grove_core::storage::Store;

#[cfg(test)]
fn test_config_dir() -> &'static std::path::Path {
    static DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(explicit) =
            std::env::var_os("GROVE_TEST_CONFIG_DIR").filter(|dir| !dir.is_empty())
        {
            return explicit.into();
        }
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        std::env::temp_dir().join(format!("grove-root-test-{}-{unique}", std::process::id()))
    })
}

#[cfg(test)]
fn ensure_test_config_dir() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        let dir = test_config_dir();
        fs_err::create_dir_all(dir).expect("create private test config directory");
        std::env::set_var(storage::CONFIG_DIR_ENV, dir);
    });
}

#[cfg(test)]
pub(crate) fn lock_test_config() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ensure_test_config_dir();
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Quiet period a mutation must survive before it is written to disk. Long
/// enough to outlast a wheel/keyboard burst, short enough that a crash right
/// after a deliberate change rarely loses it.
pub const PERSIST_DEBOUNCE: Duration = Duration::from_millis(250);

pub struct SettingsState {
    pub store: Store,
    written: Arc<AtomicU64>,
    write_lock: Arc<Mutex<()>>,
    /// Bumped by every `update`. A pending flush that wakes up to find a newer
    /// epoch has been superseded and does nothing, so a burst of mutations
    /// costs exactly one write.
    epoch: Arc<AtomicU64>,
    /// Dropping a `Task` cancels it, so the previous timer dies the moment
    /// this is overwritten — that is the debounce's re-arm.
    flush: RefCell<Option<Task<()>>>,
}

impl gpui::Global for SettingsState {}

impl SettingsState {
    pub fn new(mut store: Store) -> Self {
        crate::remote::local::set_base(&store);
        #[cfg(test)]
        ensure_test_config_dir();
        store.normalize_workspaces();
        Self {
            store,
            written: Arc::new(AtomicU64::new(0)),
            write_lock: Arc::new(Mutex::new(())),
            epoch: Arc::new(AtomicU64::new(0)),
            flush: RefCell::new(None),
        }
    }

    /// The only way to mutate persisted settings: applies `f`, marks dirty,
    /// and (re)arms the debounced flush.
    pub fn update(cx: &mut gpui::App, f: impl FnOnce(&mut Store)) {
        Self::update_with_error(cx, f, |_, _| {});
    }

    pub(crate) fn update_with_error(
        cx: &mut gpui::App,
        f: impl FnOnce(&mut Store),
        on_error: impl FnOnce(String, &mut gpui::App) + 'static,
    ) {
        let epoch = cx.update_global::<Self, _>(|this, _| this.mark(f));
        let task = cx.spawn(async move |cx| {
            cx.background_executor().timer(PERSIST_DEBOUNCE).await;
            let work = cx.update(|cx| {
                let this = cx.global::<Self>();
                if this.epoch.load(Ordering::Acquire) != epoch {
                    return None;
                }
                Some((
                    this.store.clone(),
                    this.epoch.clone(),
                    this.written.clone(),
                    this.write_lock.clone(),
                ))
            });
            let Some((store, current, written, lock)) = work else {
                return;
            };
            let error = cx
                .background_spawn(async move {
                    // Serialize with quit and checked writes. Superseded snapshots
                    // never overwrite a newer store, even if their worker starts late.
                    let _guard = lock
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if current.load(Ordering::Acquire) != epoch {
                        return None;
                    }
                    match crate::remote::local::save(&store) {
                        Ok(()) => {
                            written.fetch_max(epoch, Ordering::Release);
                            None
                        }
                        Err(error) => {
                            tracing::warn!(%error, "could not persist settings");
                            Some(error.to_string())
                        }
                    }
                })
                .await;
            if let Some(error) = error {
                cx.update(|cx| {
                    if cx.global::<Self>().epoch.load(Ordering::Acquire) == epoch {
                        on_error(error, cx);
                    }
                });
            }
        });
        *cx.global::<Self>().flush.borrow_mut() = Some(task);
    }

    /// Synchronous write of any pending change. Every quit path must call
    /// this before the process exits (spec §7 `flush_ui_zoom_save`) — and does,
    /// through the single `Workspace::shutdown`.
    pub fn flush_now(cx: &mut gpui::App) {
        cx.global::<Self>().persist_if_dirty();
    }

    /// Applies one deliberate action and reports its synchronous disk write.
    /// A failed write restores the in-memory store so UI and disk cannot diverge.
    pub fn update_and_flush_checked<R>(
        cx: &mut gpui::App,
        f: impl FnOnce(&mut Store) -> R,
    ) -> (R, grove_core::storage::Result<()>) {
        cx.update_global::<Self, _>(|this, _| {
            let before = this.store.clone();
            let was_dirty =
                this.written.load(Ordering::Acquire) != this.epoch.load(Ordering::Acquire);
            let result = f(&mut this.store);
            this.store.normalize_workspaces();
            let epoch = this.epoch.fetch_add(1, Ordering::AcqRel) + 1;
            let _guard = this
                .write_lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let saved = crate::remote::local::save(&this.store);
            if saved.is_ok() {
                this.written.store(epoch, Ordering::Release);
            } else {
                this.store = before;
                if !was_dirty {
                    this.written.store(epoch, Ordering::Release);
                }
                // A prior pending mutation retains its dirty state for quit.
            }
            (result, saved)
        })
    }

    /// The mutating half of [`Self::update`], factored out so the debounce's
    /// bookkeeping is testable without a gpui `App`.
    fn mark(&mut self, f: impl FnOnce(&mut Store)) -> u64 {
        f(&mut self.store);
        self.store.normalize_workspaces();
        self.epoch.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// The write itself. Returns whether anything was written, which is what
    /// makes the quit path's idempotence assertable: the second call in a row
    /// writes nothing.
    fn persist_if_dirty(&self) -> bool {
        if self.written.load(Ordering::Acquire) == self.epoch.load(Ordering::Acquire) {
            return false;
        }
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match crate::remote::local::save(&self.store) {
            Ok(()) => self
                .written
                .store(self.epoch.load(Ordering::Acquire), Ordering::Release),
            Err(error) => {
                tracing::warn!(%error, "could not persist settings");
                return false;
            }
        }
        true
    }

    /// Whether a write is pending. Exposed for persistence tests.
    #[cfg(test)]
    pub fn is_dirty(&self) -> bool {
        self.written.load(Ordering::Acquire) != self.epoch.load(Ordering::Acquire)
    }

    /// Whether the stored telemetry preference is on. **The default is `true`**
    /// (`src/app/mod.rs:331-333`); this is the single accessor so no call site
    /// can re-introduce the `unwrap_or(false)` parity bug this replaced.
    pub fn telemetry_enabled(store: &Store) -> bool {
        store.telemetry_enabled.unwrap_or(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_settings_state_uses_a_private_test_config_dir() {
        let _settings = SettingsState::new(Store::default());
        let actual = std::env::var_os(storage::CONFIG_DIR_ENV).map(std::path::PathBuf::from);
        assert_eq!(actual.as_deref(), Some(test_config_dir()));
    }

    #[test]
    fn inherited_production_config_is_never_test_storage() {
        const CHILD: &str = "GROVE_SETTINGS_ISOLATION_TEST_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let production =
                std::path::PathBuf::from(std::env::var_os(storage::CONFIG_DIR_ENV).unwrap());
            let _settings = SettingsState::new(Store::default());
            assert_ne!(test_config_dir(), production);
            storage::save(&Store::default()).unwrap();
            assert!(test_config_dir().join("projects.json").is_file());
            fs_err::remove_dir_all(test_config_dir()).unwrap();
            return;
        }
        let production = std::env::temp_dir().join(format!(
            "grove-production-config-sentinel-{}",
            grove_core::identity::random_id().unwrap()
        ));
        fs_err::create_dir(&production).unwrap();
        let path = production.join("projects.json");
        let sentinel = b"untouched production settings";
        fs_err::write(&path, sentinel).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "settings::tests::inherited_production_config_is_never_test_storage",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env(storage::CONFIG_DIR_ENV, &production)
            .env_remove("GROVE_TEST_CONFIG_DIR")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(fs_err::read(path).unwrap(), sentinel);
        fs_err::remove_dir_all(production).unwrap();
    }

    /// Points `grove_core::storage` at a private directory for this process
    /// so the tests below never touch the developer's real config.
    /// The returned guard also serializes the disk tests against each other:
    /// they share one config file, so they must not interleave.
    fn isolate_config_dir() -> std::sync::MutexGuard<'static, ()> {
        lock_test_config()
    }

    /// Task 2 Step 4: the whole point of `flush_ui_zoom_save`. A setting
    /// mutated inside the 250ms debounce window, with no timer ever allowed to
    /// fire, must still be on disk after the quit path runs.
    #[test]
    fn a_quit_inside_the_debounce_window_still_persists() {
        let _guard = isolate_config_dir();
        let mut settings = SettingsState::new(Store::default());
        settings.mark(|s| s.ui_zoom = Some(1.7));
        assert!(settings.is_dirty());
        // No `PERSIST_DEBOUNCE` wait, no timer: straight to the quit path.
        assert!(settings.persist_if_dirty());
        let reloaded = storage::load().unwrap_or_default();
        assert_eq!(reloaded.ui_zoom, Some(1.7));
    }

    /// Task 2 Step 1: `shutdown` is idempotent because its flush is — calling
    /// it twice writes once.
    #[test]
    fn flushing_twice_writes_once() {
        let _guard = isolate_config_dir();
        let mut settings = SettingsState::new(Store::default());
        settings.mark(|s| s.sidebar_width = Some(321.0));
        assert!(settings.persist_if_dirty());
        assert!(!settings.is_dirty());
        assert!(!settings.persist_if_dirty());
    }

    #[test]
    fn telemetry_defaults_to_on() {
        let mut store = Store::default();
        assert!(SettingsState::telemetry_enabled(&store));
        store.telemetry_enabled = Some(false);
        assert!(!SettingsState::telemetry_enabled(&store));
        store.telemetry_enabled = Some(true);
        assert!(SettingsState::telemetry_enabled(&store));
    }
}
