//! Provider browsing is independent of the conversation's selected provider.
use super::*;
use crate::views::shell::machines::fleet;
use crate::{settings::SettingsState, views::components::disabled_header_control};
use grove_core::composer_catalog::{self, Scope};
use serde_json::Value;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const PICKER_W: f32 = 360.0;
const RAIL_W: f32 = 44.0;
const RAIL_ACTIVE_W: f32 = 2.0;
const RAIL_TARGET_H: f32 = 32.0;
const SEARCH_H: f32 = 36.0;
const MODEL_ROW_H: f32 = 48.0;
const MODEL_NAME_LINE_H: f32 = 17.0;
const PROVIDERS: [codex::Provider; 2] = [codex::Provider::Codex, codex::Provider::Claude];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Filter {
    Favorites,
    Provider(codex::Provider),
}
#[derive(Clone)]
struct Model {
    provider: codex::Provider,
    id: String,
    name: String,
    legacy: bool,
}
#[derive(Clone)]
enum Catalog {
    Unloaded,
    Loading,
    Ready(Vec<Model>),
    Error(String),
    Missing,
}
#[derive(Clone, Debug)]
pub(super) enum PickerEvent {
    CatalogUpdated(codex::Provider, Vec<Value>, bool),
    Select(codex::Provider, String),
    Dismiss,
    RefreshRemote,
}
// These results outlive the popup and are shared by matching pickers. Provider
// rows themselves use the existing in-memory and persisted model cache.
#[derive(Default)]
struct PickerDiscovery {
    requests: VecDeque<(RequestKey, Entity<ModelRequest>)>,
    availability: Option<Entity<Availability>>,
}
impl gpui::Global for PickerDiscovery {}

#[derive(Clone, Copy, Default)]
struct RetrySchedule {
    failures: u32,
    next: Option<Instant>,
}

impl RetrySchedule {
    fn record_failure(&mut self, now: Instant) {
        let delay = Duration::from_secs((15_u64 << self.failures.min(5)).min(300));
        self.next = Some(now + delay);
        self.failures = self.failures.saturating_add(1);
    }

    fn due(self, now: Instant) -> bool {
        self.next.is_some_and(|next| next <= now)
    }
}

#[derive(Clone, Default)]
struct ModelRequest {
    pending: bool,
    retry_schedule: RetrySchedule,
    scope_changed: bool,
    remembered: Option<Vec<Value>>,
    result: Option<Result<Vec<Value>, String>>,
}

impl ModelRequest {
    fn start(
        &mut self,
        saved: codex::SavedSession,
        args: Vec<String>,
        fingerprint: String,
        retry: bool,
        cx: &mut Context<Self>,
    ) {
        let discovery = cx.background_spawn(async move {
            let result = if retry {
                composer_catalog::retry(saved.clone(), args.clone())
                    .map(|snapshot| snapshot.models.to_vec())
            } else {
                composer_catalog::discover_models(saved.clone(), args.clone())
            };
            if composer_catalog::model_fingerprint(&saved, &args).as_deref() != Some(&fingerprint) {
                return None;
            }
            Some(result)
        });
        cx.spawn(async move |this, cx| {
            let result = discovery.await;
            let _ = this.update(cx, |request, cx| {
                if let Some(result) = result {
                    request.finish(result, cx);
                } else {
                    request.remembered = None;
                    request.scope_changed = true;
                    request.finish(
                        Err("Provider settings changed. Retry to load matching models.".into()),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    fn finish(&mut self, result: Result<Vec<Value>, String>, cx: &mut Context<Self>) {
        self.pending = false;
        if result.is_ok() {
            self.remembered = None;
            self.retry_schedule = RetrySchedule::default();
        } else {
            self.retry_schedule.record_failure(Instant::now());
        }
        self.result = Some(result);
        cx.notify();
    }
}

#[derive(Default)]
struct Availability {
    available: [Option<bool>; 2],
    checked_at: Option<Instant>,
    pending: bool,
}

impl Availability {
    fn refresh(&mut self, force: bool, cx: &mut Context<Self>) {
        const FRESHNESS: Duration = Duration::from_secs(5);
        if self.pending || (!force && self.checked_at.is_some_and(|at| at.elapsed() < FRESHNESS)) {
            return;
        }
        self.pending = true;
        let task = cx.background_spawn(async {
            grove_core::env_path::wait_for_initial_environment();
            PROVIDERS.map(|provider| provider.agent().executable_available())
        });
        cx.spawn(async move |this, cx| {
            let available = task.await;
            let _ = this.update(cx, |this, cx| {
                for (known, observed) in this.available.iter_mut().zip(available) {
                    if observed.is_some() {
                        *known = observed;
                    }
                }
                this.checked_at = Some(Instant::now());
                this.pending = false;
                cx.notify();
            });
        })
        .detach();
    }
}

#[derive(PartialEq, Eq)]
struct RequestKey {
    scope: Scope,
    fingerprint: String,
}

#[cfg(test)]
impl From<Scope> for RequestKey {
    fn from(scope: Scope) -> Self {
        Self {
            scope,
            fingerprint: String::new(),
        }
    }
}

fn shared_request(key: RequestKey, cx: &mut App) -> Entity<ModelRequest> {
    const MAX_REQUESTS: usize = 32;
    let requests = &cx.global::<PickerDiscovery>().requests;
    if let Some(index) = requests.iter().position(|(existing, _)| existing == &key) {
        let request = requests[index].1.clone();
        cx.global_mut::<PickerDiscovery>()
            .requests
            .make_contiguous()[index..]
            .rotate_left(1);
        return request;
    }
    if requests.len() >= MAX_REQUESTS {
        if let Some(index) = requests
            .iter()
            .position(|(_, entry)| !entry.read(cx).pending)
        {
            cx.global_mut::<PickerDiscovery>().requests.remove(index);
        }
    }
    let request = cx.new(|_| ModelRequest::default());
    cx.global_mut::<PickerDiscovery>()
        .requests
        .push_back((key, request.clone()));
    request
}

pub(super) struct ModelPicker {
    pub(super) passive: bool,
    remote: bool,
    saved: codex::SavedSession,
    allow_switch: bool,
    selected: Option<String>,
    filter: Filter,
    initial_filter: bool,
    catalogs: [Catalog; 2],
    generations: [u64; 2],
    choice_generation: u64,
    fingerprints: [Option<String>; 2],
    refreshing: [bool; 2],
    refresh_errors: [Option<String>; 2],
    retry_schedules: [RetrySchedule; 2],
    catalog_checked_at: [Instant; 2],
    request_subscriptions: [Option<Subscription>; 2],
    availability: Option<Entity<Availability>>,
    _availability_subscription: Option<Subscription>,
    refresh_focus: FocusHandle,
    search: Entity<InputState>,
    cursor: usize,
    keyboard_cursor: bool,
    highlighted: Option<(codex::Provider, String)>,
    legacy_open: bool,
    focus: FocusHandle,
    rail_focus: [FocusHandle; 3],
    row_focus: HashMap<String, (FocusHandle, FocusHandle)>,
    retry_focus: [FocusHandle; 2],
    legacy_focus: FocusHandle,
    _search_events: Subscription,
    #[cfg(test)]
    catalog_fixture: Option<(codex::Provider, Vec<Value>, bool)>,
    #[cfg(test)]
    missing_fixture: Option<codex::Provider>,
}
impl gpui::EventEmitter<PickerEvent> for ModelPicker {}
fn index(provider: codex::Provider) -> usize {
    usize::from(provider == codex::Provider::Claude)
}
fn models(provider: codex::Provider, values: Vec<Value>) -> Vec<Model> {
    let mut seen = HashSet::new();
    values
        .into_iter()
        .filter_map(|value| {
            let id = value["model"].as_str()?.to_owned();
            if id.is_empty() || !seen.insert(id.clone()) {
                return None;
            }
            Some(Model {
                provider,
                name: value["displayName"]
                    .as_str()
                    .filter(|v| !v.is_empty())
                    .unwrap_or(&id)
                    .to_owned(),
                id,
                // Only an explicit provider catalog flag creates a legacy group.
                legacy: value["isLegacy"].as_bool() == Some(true),
            })
        })
        .collect()
}
impl ModelPicker {
    fn shared_availability(cx: &mut App) -> Entity<Availability> {
        if !cx.has_global::<PickerDiscovery>() {
            cx.set_global(PickerDiscovery::default());
        }
        if let Some(existing) = &cx.global::<PickerDiscovery>().availability {
            return existing.clone();
        }
        let availability = cx.new(|_| Availability::default());
        cx.global_mut::<PickerDiscovery>().availability = Some(availability.clone());
        availability
    }

    pub(super) fn prepare_availability(cx: &mut App) {
        Self::shared_availability(cx)
            .update(cx, |availability, cx| availability.refresh(false, cx));
    }

    pub(super) fn new(
        state: &codex::Snapshot,
        allow_switch: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search models…"));
        let events = cx.subscribe(&search, |this, _, _: &InputEvent, cx| {
            this.cursor = 0;
            this.keyboard_cursor = false;
            cx.notify();
        });
        let mut catalogs = [Catalog::Unloaded, Catalog::Unloaded];
        if !allow_switch && !state.models.is_empty() {
            catalogs[index(state.saved.provider)] =
                Catalog::Ready(models(state.saved.provider, state.models.to_vec()));
        }
        let has_scoped_favorites = cx
            .global::<SettingsState>()
            .store
            .model_favorites
            .iter()
            .any(|favorite| allow_switch || favorite.provider == state.saved.provider);
        // Running pickers also use the shared request registry.
        let shared = Self::shared_availability(cx);
        let availability = allow_switch.then_some(shared);
        let availability_subscription = availability.as_ref().map(|availability| {
            cx.observe(availability, |this, _, cx| {
                if !this.passive {
                    this.discover(cx);
                    cx.notify();
                }
            })
        });
        let mut saved = codex::SavedSession::empty(
            state.saved.key.clone(),
            state.saved.provider,
            state.saved.project.clone(),
            state.saved.cwd.clone(),
        );
        saved.roots.clone_from(&state.saved.roots);
        saved.config_args.clone_from(&state.saved.config_args);
        saved.native_config_version = state.saved.native_config_version;
        let picker = Self {
            remote: false,
            passive: false,
            saved,
            allow_switch,
            selected: state.model.clone().or_else(|| state.resolved_model.clone()),
            filter: if has_scoped_favorites {
                Filter::Favorites
            } else {
                Filter::Provider(state.saved.provider)
            },
            initial_filter: true,
            catalogs,
            generations: [0; 2],
            choice_generation: 0,
            fingerprints: [None, None],
            refreshing: [false; 2],
            refresh_errors: [None, None],
            retry_schedules: [RetrySchedule::default(); 2],
            catalog_checked_at: [Instant::now(); 2],
            request_subscriptions: [None, None],
            availability,
            _availability_subscription: availability_subscription,
            refresh_focus: cx.focus_handle(),
            search,
            cursor: 0,
            keyboard_cursor: false,
            highlighted: None,
            legacy_open: false,
            focus: cx.focus_handle(),
            rail_focus: std::array::from_fn(|_| cx.focus_handle()),
            row_focus: HashMap::new(),
            retry_focus: std::array::from_fn(|_| cx.focus_handle()),
            legacy_focus: cx.focus_handle(),
            _search_events: events,
            #[cfg(test)]
            catalog_fixture: None,
            #[cfg(test)]
            missing_fixture: None,
        };
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_secs(15))
                .await;
            if this
                .update(cx, |picker, cx| {
                    if !picker.passive {
                        picker.discover(cx);
                    }
                    picker.passive
                })
                .unwrap_or(true)
            {
                break;
            }
        })
        .detach();
        picker.search.focus_handle(cx).focus(window, cx);
        picker
    }
    pub(super) fn use_remote(&mut self, session: &Entity<CodexSession>, cx: &mut Context<Self>) {
        self.remote = true;
        self.availability = None;
        self._availability_subscription = if self.allow_switch {
            fleet::fleet(cx).map(|f| {
                cx.observe(&f, |this, _, cx| {
                    if !this.passive {
                        this.discover(cx);
                        cx.notify()
                    }
                })
            })
        } else {
            Some(cx.observe(session, |this, session, cx| {
                let state = &session.read(cx).state;
                let provider = this.saved.provider;
                if !this.passive && state.saved.provider == provider {
                    this.catalogs[index(provider)] =
                        Catalog::Ready(models(provider, state.models.to_vec()));
                    cx.notify();
                }
            }))
        };
    }
    fn remote_models(&mut self, refresh: bool, cx: &mut Context<Self>) {
        if !self.allow_switch {
            if refresh {
                cx.emit(PickerEvent::RefreshRemote)
            }
            return;
        }
        if !fleet::catalog::draft(cx)
            .is_some_and(|s| s.saved.key == self.saved.key && s.saved.cwd == self.saved.cwd)
        {
            return;
        }
        for provider in PROVIDERS {
            let row = &mut self.catalogs[index(provider)];
            if !fleet::catalog::available(provider, cx) {
                *row = Catalog::Missing
            } else if matches!(row, Catalog::Missing) {
                *row = Catalog::Unloaded
            }
        }
        self.update_provider_groups(cx);
        for provider in PROVIDERS {
            if self.needs_provider(provider, cx) {
                self.catalogs[index(provider)] =
                    match fleet::catalog::catalog_rows(provider, refresh, cx) {
                        Some(Ok(c)) => Catalog::Ready(models(provider, c.models.to_vec())),
                        Some(Err(e)) => Catalog::Error(e),
                        None => Catalog::Loading,
                    };
            }
        }
    }
    pub(super) fn use_dashboard_catalog(&mut self, fingerprint: String, values: &[Value]) {
        let provider = self.saved.provider;
        self.fingerprints[index(provider)] = Some(fingerprint);
        self.catalogs[index(provider)] = Catalog::Ready(models(provider, values.to_vec()));
    }

    #[cfg(test)]
    pub(super) fn seed_test_catalogs(&mut self, cx: &mut Context<Self>) {
        if let Some(availability) = &self.availability {
            availability.update(cx, |state, _| state.available = [Some(true); 2]);
        }
        tests::seed(self);
    }
    fn shows_provider(&self, provider: codex::Provider, cx: &App) -> bool {
        (self.allow_switch || provider == self.saved.provider)
            && self.availability.as_ref().is_none_or(|availability| {
                availability.read(cx).available[index(provider)] == Some(true)
            })
            && !matches!(self.catalogs[index(provider)], Catalog::Missing)
    }

    fn needs_provider(&self, provider: codex::Provider, cx: &App) -> bool {
        self.shows_provider(provider, cx)
            && match self.filter {
                Filter::Provider(selected) => provider == selected,
                Filter::Favorites => cx
                    .global::<SettingsState>()
                    .store
                    .model_favorites
                    .iter()
                    .any(|favorite| favorite.provider == provider),
            }
    }
    pub(super) fn discover(&mut self, cx: &mut Context<Self>) {
        if self.remote {
            self.remote_models(false, cx);
            return;
        }
        self.refresh_availability(false, cx);
        self.update_provider_groups(cx);
        for provider in PROVIDERS {
            if !self.needs_provider(provider, cx) {
                continue;
            }
            let i = index(provider);
            if self.refreshing[i] {
                continue;
            }
            let (saved, args) = self.discovery_request(provider, cx);
            // A different session can refresh the shared catalog while this
            // picker is open. Rehydrate its rows even if that cache is now fresh.
            let stale = composer_catalog::models_require_refresh(&saved, &args)
                || self.catalog_checked_at[i].elapsed() >= composer_catalog::MODEL_MAX_AGE;
            #[cfg(test)]
            let stale = self
                .catalog_fixture
                .as_ref()
                .filter(|(selected, _, _)| *selected == provider)
                .map_or(stale, |(_, _, stale)| *stale);
            let failed =
                self.refresh_errors[i].is_some() || matches!(self.catalogs[i], Catalog::Error(_));
            // A deferred session can supply rows for the first frame. Recheck its
            // catalog identity in the background before reusing that scope.
            let verify_warm_scope =
                self.allow_switch && self.generations[i] == 0 && self.fingerprints[i].is_some();
            if matches!(self.catalogs[i], Catalog::Unloaded)
                || verify_warm_scope
                || (failed && self.retry_schedules[i].due(Instant::now()))
                || (!failed && matches!(self.catalogs[i], Catalog::Ready(_)) && stale)
            {
                self.load(provider, false, cx);
            }
        }
    }

    fn discovery_request(
        &self,
        provider: codex::Provider,
        cx: &App,
    ) -> (codex::SavedSession, Vec<String>) {
        let mut saved = self.saved.clone();
        if saved.provider != provider {
            saved.provider = provider;
            saved.label = provider.label().into();
            saved.config_args.clear();
        }
        let args = crate::views::sidebar::dashboard::dashboard_launch_args(&saved, provider, cx);
        (saved, args)
    }

    fn refresh_availability(&self, force: bool, cx: &mut Context<Self>) {
        if let Some(availability) = &self.availability {
            availability.update(cx, |availability, cx| availability.refresh(force, cx));
        }
    }

    fn update_provider_groups(&mut self, cx: &mut Context<Self>) {
        if !self.allow_switch {
            return;
        }
        for provider in PROVIDERS {
            if !self.check_missing(provider, cx)
                && matches!(self.catalogs[index(provider)], Catalog::Missing)
            {
                self.catalogs[index(provider)] = Catalog::Unloaded;
                cx.notify();
            }
        }
        if self.initial_filter {
            let eligible_favorite = cx
                .global::<SettingsState>()
                .store
                .model_favorites
                .iter()
                .any(|favorite| self.shows_provider(favorite.provider, cx));
            self.filter = if eligible_favorite {
                Filter::Favorites
            } else {
                Filter::Provider(self.saved.provider)
            };
            self.initial_filter = self.availability.as_ref().is_some_and(|availability| {
                availability.read(cx).available.iter().any(Option::is_none)
            });
        }
        if matches!(self.filter, Filter::Provider(provider) if !self.shows_provider(provider, cx))
            && PROVIDERS
                .into_iter()
                .any(|provider| self.shows_provider(provider, cx))
        {
            self.filter = PROVIDERS
                .into_iter()
                .find(|provider| self.shows_provider(*provider, cx))
                .map_or(Filter::Favorites, Filter::Provider);
            self.cursor = 0;
            self.keyboard_cursor = false;
            self.legacy_open = false;
            cx.notify();
        }
    }

    fn check_missing(&mut self, provider: codex::Provider, cx: &mut Context<Self>) -> bool {
        if self.remote {
            return matches!(self.catalogs[index(provider)], Catalog::Missing);
        }
        // A running conversation can still use models supplied by its transport.
        if !self.allow_switch {
            return false;
        }
        let missing = self.availability.as_ref().is_some_and(|availability| {
            availability.read(cx).available[index(provider)] == Some(false)
        });
        #[cfg(test)]
        let missing = missing || self.missing_fixture == Some(provider);
        if missing {
            self.mark_missing(provider, cx);
        }
        missing
    }

    fn mark_missing(&mut self, provider: codex::Provider, cx: &mut Context<Self>) {
        let i = index(provider);
        if matches!(self.catalogs[i], Catalog::Missing) {
            return;
        }
        self.generations[i] = self.generations[i].wrapping_add(1);
        self.request_subscriptions[i] = None;
        self.refreshing[i] = false;
        self.refresh_errors[i] = None;
        self.catalogs[i] = Catalog::Missing;
        cx.notify();
    }

    fn load(&mut self, provider: codex::Provider, retry: bool, cx: &mut Context<Self>) {
        if self.remote {
            if !self.passive {
                self.remote_models(retry, cx);
            }
            return;
        }
        let i = index(provider);
        if self.passive || self.check_missing(provider, cx) || self.refreshing[i] {
            return;
        }
        let (saved, args) = self.discovery_request(provider, cx);
        self.generations[i] = self.generations[i].wrapping_add(1);
        let generation = self.generations[i];
        self.refresh_errors[i] = None;
        self.catalog_checked_at[i] = Instant::now();
        self.refreshing[i] = true;
        if !matches!(self.catalogs[i], Catalog::Ready(_)) {
            self.catalogs[i] = Catalog::Loading;
        }
        cx.notify();

        #[cfg(test)]
        if let Some((_, rows, stale)) = self
            .catalog_fixture
            .as_ref()
            .filter(|(selected, _, _)| *selected == provider)
        {
            self.join_request(
                saved,
                args,
                composer_catalog::MatchingModels {
                    fingerprint: String::new(),
                    rows: Some((rows.clone(), !stale)),
                },
                retry,
                generation,
                cx,
            );
            return;
        }

        // Removed checkouts need no fingerprint scan or provider startup.
        if !std::path::Path::new(&saved.cwd).is_dir() {
            self.catalogs[i] = Catalog::Loading;
            self.complete_models(
                provider,
                generation,
                Err("The selected checkout is no longer available.".into()),
                cx,
            );
            return;
        }

        let draft = self.allow_switch;
        let hydrate = cx.background_spawn({
            let saved = saved.clone();
            let args = args.clone();
            async move {
                if draft {
                    grove_core::env_path::wait_for_initial_environment();
                    saved
                        .provider
                        .agent()
                        .check_executable()
                        .map_err(|error| error.to_string())?;
                }
                composer_catalog::matching_models(&saved, &args)
                    .ok_or_else(|| "The selected checkout is no longer available.".to_owned())
            }
        });
        cx.spawn(async move |this, cx| {
            let hydrated = hydrate.await;
            let _ = this.update(cx, |this, cx| {
                if this.passive || this.generations[i] != generation {
                    return;
                }
                match hydrated {
                    Ok(matching) => this.join_request(saved, args, matching, retry, generation, cx),
                    Err(error) => {
                        if draft {
                            this.catalogs[i] = Catalog::Loading;
                        }
                        this.complete_models(provider, generation, Err(error), cx);
                    }
                }
            });
        })
        .detach();
    }

    fn join_request(
        &mut self,
        saved: codex::SavedSession,
        args: Vec<String>,
        matching: composer_catalog::MatchingModels,
        retry: bool,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        let provider = saved.provider;
        let i = index(provider);
        let fingerprint = matching.fingerprint;
        let fixture = fingerprint.is_empty();
        if self.fingerprints[i]
            .as_ref()
            .is_some_and(|old| old != &fingerprint)
        {
            self.catalogs[i] = Catalog::Loading;
        }
        self.fingerprints[i] = Some(fingerprint.clone());
        let key = RequestKey {
            scope: Scope::new(&saved, &args),
            fingerprint: fingerprint.clone(),
        };
        let request = shared_request(key, cx);
        let pending = request.read(cx).pending;
        let failed = matches!(request.read(cx).result, Some(Err(_)));
        let fresh = matching.rows.as_ref().is_some_and(|(_, fresh)| *fresh);
        let remembered = matching.rows.map(|(rows, _)| rows);
        if let Some(rows) = &remembered {
            if !retry || !fixture {
                self.catalogs[i] = Catalog::Ready(models(provider, rows.clone()));
            }
            if fresh && !retry && !pending && !failed {
                self.refreshing[i] = false;
                self.restore_cached_models(provider, rows.clone(), cx);
                return;
            }
        }
        if !retry && failed && !request.read(cx).retry_schedule.due(Instant::now()) {
            self.sync_request(provider, generation, request.read(cx).clone(), cx);
            return;
        }
        self.request_subscriptions[i] = Some(cx.observe(&request, move |this, request, cx| {
            this.sync_request(provider, generation, request.read(cx).clone(), cx);
        }));
        if pending {
            self.sync_request(provider, generation, request.read(cx).clone(), cx);
        } else {
            request.update(cx, |request, cx| {
                request.pending = true;
                request.scope_changed = false;
                request.result = None;
                request.remembered = remembered;
                if !fixture {
                    request.start(saved, args, fingerprint, retry || failed, cx);
                }
                cx.notify();
            });
        }
        cx.notify();
    }

    fn sync_request(
        &mut self,
        provider: codex::Provider,
        generation: u64,
        request: ModelRequest,
        cx: &mut Context<Self>,
    ) {
        if self.passive || self.generations[index(provider)] != generation {
            return;
        }
        if request.scope_changed {
            self.catalogs[index(provider)] = Catalog::Loading;
        }
        if let Some(rows) = request.remembered {
            self.catalogs[index(provider)] = Catalog::Ready(models(provider, rows));
            cx.notify();
        }
        if let Some(result) = request.result {
            self.complete_models(provider, generation, result, cx);
            self.retry_schedules[index(provider)] = request.retry_schedule;
        }
    }

    fn restore_cached_models(
        &mut self,
        provider: codex::Provider,
        state: Vec<serde_json::Value>,
        cx: &mut Context<Self>,
    ) {
        self.catalogs[index(provider)] = Catalog::Ready(models(provider, state.clone()));
        cx.emit(PickerEvent::CatalogUpdated(provider, state, false));
        cx.notify();
    }

    fn complete_models(
        &mut self,
        provider: codex::Provider,
        generation: u64,
        result: Result<Vec<Value>, String>,
        cx: &mut Context<Self>,
    ) {
        let i = index(provider);
        if self.generations[i] != generation {
            return;
        }
        if self.check_missing(provider, cx) {
            self.discover(cx);
            return;
        }
        self.request_subscriptions[i] = None;
        self.refreshing[i] = false;
        if result.is_err() {
            self.retry_schedules[i].record_failure(Instant::now());
        } else {
            self.retry_schedules[i] = RetrySchedule::default();
        }
        match result {
            Ok(values) => {
                self.catalogs[i] = Catalog::Ready(models(provider, values.clone()));
                self.refresh_errors[i] = None;
                cx.emit(PickerEvent::CatalogUpdated(provider, values, true));
            }
            Err(error) if matches!(self.catalogs[i], Catalog::Ready(_)) => {
                self.refresh_errors[i] = Some(error);
            }
            Err(error) => self.catalogs[i] = Catalog::Error(error),
        }
        cx.notify();
    }
    fn refresh_visible(&mut self, cx: &mut Context<Self>) {
        if self.passive {
            return;
        }
        if self.remote {
            self.remote_models(true, cx);
            return;
        }
        self.refresh_availability(true, cx);
        self.update_provider_groups(cx);
        for provider in PROVIDERS {
            if self.needs_provider(provider, cx) {
                self.load(provider, true, cx);
            }
        }
    }
    fn visible(&self, cx: &App) -> Vec<Model> {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let favorites = &cx.global::<SettingsState>().store;
        self.catalogs
            .iter()
            .filter_map(|c| {
                if let Catalog::Ready(m) = c {
                    Some(m)
                } else {
                    None
                }
            })
            .flatten()
            .filter(|m| {
                self.shows_provider(m.provider, cx)
                    && match self.filter {
                        Filter::Favorites => favorites.is_model_favorite(m.provider, &m.id),
                        Filter::Provider(p) => p == m.provider,
                    }
                    && (self.filter == Filter::Favorites
                        || self.legacy_open
                        || !query.is_empty()
                        || !m.legacy)
                    && (m.name.to_lowercase().contains(&query)
                        || m.id.to_lowercase().contains(&query))
            })
            .cloned()
            .collect()
    }
    fn change_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        if self.passive {
            return;
        }
        self.initial_filter = false;
        let changed = self.filter != filter;
        self.filter = filter;
        if changed {
            self.choice_generation = self.choice_generation.wrapping_add(1);
            if self.allow_switch {
                for provider in PROVIDERS {
                    let i = index(provider);
                    if self.needs_provider(provider, cx)
                        && !self.refreshing[i]
                        && self.fingerprints[i]
                            .as_ref()
                            .is_some_and(|key| !key.is_empty())
                    {
                        // A different tab may have been open while settings changed.
                        // Don't briefly display its previously verified rows.
                        self.catalogs[i] = Catalog::Unloaded;
                        self.refresh_errors[i] = None;
                    }
                }
            }
        }
        self.discover(cx);
        self.cursor = 0;
        self.keyboard_cursor = false;
        self.legacy_open = false;
        cx.notify();
    }
    fn choose(&mut self, model: &Model, cx: &mut Context<Self>) {
        if self.passive {
            return;
        }
        if self.check_missing(model.provider, cx) {
            self.discover(cx);
            return;
        }
        let provider = model.provider;
        let i = index(provider);
        let advertised = matches!(&self.catalogs[i], Catalog::Ready(models) if models.iter().any(|m|m.id==model.id));
        if !advertised || !self.shows_provider(provider, cx) {
            return;
        }
        let Some(expected) = self.fingerprints[i]
            .as_ref()
            .filter(|expected| self.allow_switch && !expected.is_empty())
            .cloned()
        else {
            cx.emit(PickerEvent::Select(provider, model.id.clone()));
            return;
        };
        self.choice_generation = self.choice_generation.wrapping_add(1);
        let generation = self.choice_generation;
        let request_generation = self.generations[i];
        let id = model.id.clone();
        let (saved, args) = self.discovery_request(provider, cx);
        let check =
            cx.background_spawn(async move { composer_catalog::model_fingerprint(&saved, &args) });
        cx.spawn(async move |this, cx| {
            let fingerprint = check.await;
            let _ = this.update(cx, |this, cx| {
                if this.passive
                    || this.choice_generation != generation
                    || this.generations[i] != request_generation
                    || this.check_missing(provider, cx)
                {
                    return;
                }
                if fingerprint.as_ref() != Some(&expected) {
                    this.catalogs[i] = Catalog::Unloaded;
                    this.refresh_errors[i] = None;
                    this.discover(cx);
                    return;
                }
                if matches!(&this.catalogs[i], Catalog::Ready(rows) if rows.iter().any(|row| row.id == id)) {
                    cx.emit(PickerEvent::Select(provider, id));
                }
            });
        })
        .detach();
    }
    fn key(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.passive {
            return;
        }
        let visible = self.visible(cx);
        let search_focused = self.search.focus_handle(cx).is_focused(window);
        let list_focused = self.focus.contains_focused(window, cx);
        let list_root_focused = self.focus.is_focused(window);
        if list_focused
            && !list_root_focused
            && matches!(event.keystroke.key.as_str(), "up" | "down")
        {
            if let Some(i) = visible.iter().position(|m| {
                self.row_focus
                    .get(&format!("{:?}:{}", m.provider, m.id))
                    .is_some_and(|f| f.0.is_focused(window) || f.1.is_focused(window))
            }) {
                self.cursor = i;
            }
        }
        match event.keystroke.key.as_str() {
            "escape" => {
                cx.emit(PickerEvent::Dismiss);
                cx.stop_propagation();
            }
            "down" | "up" if search_focused || list_focused => {
                if !visible.is_empty() {
                    self.cursor = if search_focused && !self.keyboard_cursor {
                        0
                    } else if event.keystroke.key == "down" {
                        (self.cursor + 1).min(visible.len() - 1)
                    } else {
                        self.cursor.saturating_sub(1)
                    };
                    self.keyboard_cursor = true;
                    let model = &visible[self.cursor];
                    self.highlighted = Some((model.provider, model.id.clone()));
                    if list_focused && !list_root_focused {
                        if let Some(model) = visible.get(self.cursor) {
                            if let Some(focus) = self
                                .row_focus
                                .get(&format!("{:?}:{}", model.provider, model.id))
                            {
                                focus.0.focus(window, cx);
                            }
                        }
                    }
                }
                cx.stop_propagation();
                cx.notify();
            }
            "enter" if search_focused || list_root_focused => {
                if let Some(model) = visible.get(self.cursor.min(visible.len().saturating_sub(1))) {
                    self.choose(model, cx);
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }
}
impl Render for ModelPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let values = self.visible(cx);
        if self.keyboard_cursor {
            if let Some((provider, id)) = &self.highlighted {
                if let Some(index) = values
                    .iter()
                    .position(|row| row.provider == *provider && row.id == *id)
                {
                    self.cursor = index;
                } else {
                    self.keyboard_cursor = false;
                    self.highlighted = None;
                }
            }
        }
        self.cursor = self.cursor.min(values.len().saturating_sub(1));
        let scale = f32::from(window.rem_size()) / crate::zoom::REM_BASE;
        let width = PICKER_W.min(f32::from(window.viewport_size().width) / scale - SPACE_3XL);
        let search_navigation = self.keyboard_cursor
            && (self.search.focus_handle(cx).is_focused(window) || self.focus.is_focused(window));
        let mut rail = div()
            .debug_selector(|| "model-provider-rail".into())
            .w(rpx(RAIL_W))
            .flex_shrink_0()
            .self_stretch()
            .border_r_1()
            .border_color(c::BORDER_SOFT())
            .py(rpx(SPACE_MD))
            .items_center()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_SM));
        for (i, filter, glyph, name) in [
            (0, Filter::Favorites, "star", "Favorite models"),
            (
                1,
                Filter::Provider(codex::Provider::Codex),
                "codex",
                "Codex models",
            ),
            (
                2,
                Filter::Provider(codex::Provider::Claude),
                "claude",
                "Claude models",
            ),
        ] {
            if let Filter::Provider(provider) = filter {
                if !self.shows_provider(provider, cx) {
                    continue;
                }
            }
            let active = self.filter == filter;
            rail = rail.child(
                header_control("model-provider", name)
                    .id(("model-provider", i))
                    .debug_selector(move || format!("model-provider-{i}"))
                    .role(gpui::Role::RadioButton)
                    .aria_selected(active)
                    .track_focus(&self.rail_focus[i])
                    .tab_index(0)
                    .tab_stop(!self.passive)
                    .w(rpx(RAIL_TARGET_H))
                    .h(rpx(RAIL_TARGET_H))
                    .relative()
                    .when(active, |r| {
                        r.bg(c::BG_HOVER()).child(
                            div()
                                .absolute()
                                .left(-rpx(SPACE_MD))
                                .top(rpx(SPACE_LG))
                                .w(rpx(RAIL_ACTIVE_W))
                                .h(rpx(SPACE_3XL))
                                .rounded(rpx(RADIUS_FULL))
                                .bg(c::FG_MUTE()),
                        )
                    })
                    .focus_visible(|r| r.bg(c::BG()))
                    .child(crate::icons::icon(glyph, ICON_LG, c::FG_DIM()))
                    .on_click(cx.listener(move |this, _, _, cx| this.change_filter(filter, cx)))
                    .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                        if action_key(event) {
                            this.change_filter(filter, cx);
                            cx.stop_propagation();
                        }
                    })),
            );
        }
        let mut rows = div()
            .id("model-picker-rows")
            .debug_selector(|| "model-picker-rows".into())
            .track_focus(&self.focus)
            .tab_index(0)
            .tab_stop(!self.passive)
            .role(gpui::Role::ListBox)
            .aria_label("Available models")
            .flex_shrink_0()
            .p(rpx(SPACE_LG))
            .flex()
            .flex_col()
            .gap(rpx(SPACE_XS));
        for (i, model) in values.iter().enumerate() {
            let selected = self.saved.provider == model.provider
                && self.selected.as_deref() == Some(model.id.as_str());
            let favorite = cx
                .global::<SettingsState>()
                .store
                .is_model_favorite(model.provider, &model.id);
            let focus = self
                .row_focus
                .entry(format!("{:?}:{}", model.provider, model.id))
                .or_insert_with(|| (cx.focus_handle(), cx.focus_handle()))
                .clone();
            let picked = model.clone();
            let keyboard = model.clone();
            let favorite_pointer = model.clone();
            let favorite_keyboard = model.clone();
            rows = rows.child(
                header_control_frame(
                    format!("model-select-{i}"),
                    format!("Select {} · {}", model.name, model.provider.label()),
                    c::BG_HOVER(),
                )
                .debug_selector(move || format!("model-picker-row-{i}"))
                .role(gpui::Role::ListBoxOption)
                .track_focus(&focus.0)
                .aria_selected(selected)
                .tab_index(0)
                .tab_stop(!self.passive)
                .w_full()
                .h_auto()
                .min_h(rpx(MODEL_ROW_H))
                .p(rpx(SPACE_LG))
                .gap(rpx(SPACE_LG))
                // Only the row owns the model highlight, including its action slots.
                // An idle search cursor must not look like a hovered model.
                .when(selected || (search_navigation && i == self.cursor), |row| {
                    row.bg(c::BG_HOVER()).text_color(c::FG())
                })
                .focus_visible(|row| row.bg(c::BG_HOVER()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(rpx(SPACE_XS))
                        .child(
                            div()
                                .id(("model-picker-name", i))
                                .text_color(
                                    if selected || (search_navigation && i == self.cursor) {
                                        c::FG()
                                    } else {
                                        c::FG_DIM()
                                    },
                                )
                                .group_hover("neutral-control", |name| name.text_color(c::FG()))
                                .text_size(rpx(TEXT_BODY))
                                .line_height(rpx(MODEL_NAME_LINE_H))
                                .truncate()
                                .child(model.name.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(rpx(SPACE_SM))
                                .text_color(c::FG_DIM())
                                .text_size(rpx(TEXT_MICRO))
                                .line_height(rpx(TEXT_BODY))
                                .child(crate::icons::icon(
                                    model.provider.agent().icon_name(),
                                    ICON_XS,
                                    c::FG_DIM(),
                                ))
                                .child(model.provider.label()),
                        ),
                )
                .child(
                    div()
                        .debug_selector(move || format!("model-check-{i}"))
                        .w(rpx(ICON_SM))
                        .flex_shrink_0()
                        .when(selected, |slot| {
                            slot.child(crate::icons::icon("check", ICON_SM, c::FG_DIM()))
                        }),
                )
                .child(
                    header_control(
                        "model-favorite",
                        if favorite {
                            "Remove favorite"
                        } else {
                            "Add favorite"
                        },
                    )
                    .id(("model-favorite", i))
                    .aria_label(format!(
                        "{} {} favorite",
                        if favorite { "Remove" } else { "Add" },
                        model.name
                    ))
                    .debug_selector(move || format!("model-favorite-{i}"))
                    .tab_index(0)
                    .tab_stop(!self.passive)
                    .role(gpui::Role::CheckBox)
                    .track_focus(&focus.1)
                    .aria_toggled(if favorite {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                    .focus_visible(|target| target.bg(c::BG_HOVER()))
                    .child(crate::icons::icon(
                        if favorite { "star-filled" } else { "star" },
                        ICON_SM,
                        c::FG_DIM(),
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.passive {
                            return;
                        }
                        SettingsState::update(cx, |store| {
                            store.toggle_model_favorite(
                                favorite_pointer.provider,
                                &favorite_pointer.id,
                            );
                        });
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(
                        move |this, event: &gpui::KeyDownEvent, _, cx| {
                            if this.passive {
                                return;
                            }
                            if action_key(event) {
                                SettingsState::update(cx, |store| {
                                    store.toggle_model_favorite(
                                        favorite_keyboard.provider,
                                        &favorite_keyboard.id,
                                    );
                                });
                                cx.stop_propagation();
                                cx.notify();
                            }
                        },
                    )),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.choose(&picked, cx)))
                .on_key_down(cx.listener(
                    move |this, event: &gpui::KeyDownEvent, _, cx| {
                        if action_key(event) {
                            this.choose(&keyboard, cx);
                            cx.stop_propagation();
                        }
                    },
                )),
            );
        }
        for provider in PROVIDERS {
            if !self.needs_provider(provider, cx) {
                continue;
            }
            if let Catalog::Error(error) = &self.catalogs[index(provider)] {
                rows = rows.child(
                    div()
                        .p(rpx(SPACE_LG))
                        .flex()
                        .flex_col()
                        .gap(rpx(SPACE_SM))
                        .child(
                            div()
                                .text_color(c::FORM_ERROR())
                                .whitespace_normal()
                                .child(format!("{}: {error}", provider.label())),
                        )
                        .child(
                            header_control_frame(
                                format!("model-retry-{}", index(provider)),
                                format!("Retry {} models", provider.label()),
                                c::BG_HOVER(),
                            )
                            .w_auto()
                            .track_focus(&self.retry_focus[index(provider)])
                            .tab_index(0)
                            .tab_stop(!self.passive)
                            .gap(rpx(SPACE_SM))
                            .child(crate::icons::icon("refresh", ICON_SM, c::FG_DIM()))
                            .child("Retry")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.load(provider, true, cx);
                            }))
                            .on_key_down(cx.listener(
                                move |this, event: &gpui::KeyDownEvent, _, cx| {
                                    if action_key(event) {
                                        this.load(provider, true, cx);
                                        cx.stop_propagation();
                                    }
                                },
                            )),
                        ),
                );
            }
        }
        let all_ready = PROVIDERS
            .into_iter()
            .filter(|provider| self.needs_provider(*provider, cx))
            .all(|provider| matches!(self.catalogs[index(provider)], Catalog::Ready(_)));
        let availability_known = self
            .availability
            .as_ref()
            .is_none_or(|availability| availability.read(cx).available.iter().all(Option::is_some));
        if values.is_empty() && all_ready && availability_known {
            rows = rows.child(
                div()
                    .p(rpx(SPACE_LG))
                    .text_color(c::FG_DIM())
                    .whitespace_normal()
                    .child(if !PROVIDERS.into_iter().any(|provider| self.shows_provider(provider, cx)) {
                        "Install Codex CLI or Claude Code to browse models."
                    } else if self.search.read(cx).value().is_empty() {
                        if self.filter == Filter::Favorites {
                            if cx.global::<SettingsState>().store.model_favorites.iter().any(|favorite| self.allow_switch || favorite.provider == self.saved.provider) {
                                "No saved favorites are currently available. Choose a provider to browse models."
                            } else {
                                "No favorite models yet. Star a model in a provider list."
                            }
                        } else {
                            "No models to show."
                        }
                    } else {
                        "No matching models. Try another name or provider."
                    }),
            );
        }
        let legacy_count = self
            .catalogs
            .iter()
            .filter_map(|c| {
                if let Catalog::Ready(m) = c {
                    Some(m)
                } else {
                    None
                }
            })
            .flatten()
            .filter(|m| {
                m.legacy
                    && self.shows_provider(m.provider, cx)
                    && match self.filter {
                        Filter::Provider(p) => m.provider == p,
                        Filter::Favorites => cx
                            .global::<SettingsState>()
                            .store
                            .is_model_favorite(m.provider, &m.id),
                    }
            })
            .count();
        if legacy_count > 0
            && self.filter != Filter::Favorites
            && self.search.read(cx).value().is_empty()
        {
            rows = rows.child(
                header_control_frame(
                    "model-picker-legacy",
                    "Show or hide legacy models",
                    c::BG_HOVER(),
                )
                .w_full()
                .h_auto()
                .min_h(rpx(MODEL_ROW_H))
                .track_focus(&self.legacy_focus)
                .tab_index(0)
                .tab_stop(!self.passive)
                .gap(rpx(SPACE_SM))
                .child(crate::icons::icon(
                    if self.legacy_open {
                        "chev-down"
                    } else {
                        "chev-right"
                    },
                    ICON_SM,
                    c::FG_DIM(),
                ))
                .child(format!("Legacy models · {legacy_count}"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.legacy_open = !this.legacy_open;
                    cx.notify();
                }))
                .on_key_down(cx.listener(
                    |this, event: &gpui::KeyDownEvent, _, cx| {
                        if action_key(event) {
                            this.legacy_open = !this.legacy_open;
                            cx.stop_propagation();
                            cx.notify();
                        }
                    },
                )),
            );
        }
        div()
            .id("provider-model-picker")
            .debug_selector(|| "provider-model-picker".into())
            .w(rpx(width))
            .h_auto()
            .min_h(rpx(RAIL_TARGET_H * 3.0 + SPACE_SM * 2.0 + SPACE_MD * 2.0))
            .rounded(rpx(RADIUS_PANEL))
            .border_1()
            .border_color(c::BORDER())
            .bg(c::BG_RAIL())
            .text_size(rpx(TEXT_SMALL))
            .flex()
            .overflow_hidden()
            .when(!self.passive, |picker| picker.occlude()
                .capture_key_down(cx.listener(Self::key))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(PickerEvent::Dismiss))))
            .child(rail)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(rpx(SEARCH_H))
                            .w_full()
                            .px(rpx(SPACE_2XL))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(rpx(SPACE_SM))
                            .border_b_1()
                            .border_color(c::BORDER_SOFT())
                            .when(self.search.focus_handle(cx).is_focused(window), |r| {
                                r.bg(c::BG_HOVER())
                            })
                            .child(crate::icons::icon("search", ICON_SM, c::FG_DIM()))
                            .child(
                                Input::new(&self.search).file_drop_overlay(crate::views::components::file_drop_overlay())
                                    .aria_label("Search models")
                                    .appearance(false)
                                    .bordered(false)
                                    .focus_bordered(false)
                                    .p_0()
                                    .flex_1()
                                    .min_w_0(),
                            )
                            .child(
                                (if self.passive {
                                    disabled_header_control("model-refresh", "Refresh models")
                                } else {
                                    header_control("model-refresh", "Refresh models")
                                })
                                    .debug_selector(|| "model-refresh".into())
                                    .track_focus(&self.refresh_focus)
                                    .tab_index(0)
                                    .tab_stop(!self.passive)
                                    .child(crate::icons::icon("refresh", ICON_SM, c::FG_DIM()))
                                    .on_click(cx.listener(|this, _, _, cx| this.refresh_visible(cx)))
                                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                                        if action_key(event) {
                                            this.refresh_visible(cx);
                                            cx.stop_propagation();
                                        }
                                    })),
                            ),
                    )
                    .child(rows),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn test_picker(
        state: &codex::Snapshot,
        allow_switch: bool,
        window: &mut Window,
        cx: &mut Context<ModelPicker>,
    ) -> ModelPicker {
        let availability = ModelPicker::shared_availability(cx);
        availability.update(cx, |state, _| {
            state.available = [Some(true); 2];
            state.checked_at = Some(Instant::now());
        });
        ModelPicker::new(state, allow_switch, window, cx)
    }

    pub(super) fn seed(picker: &mut ModelPicker) {
        picker.catalogs = [
            Catalog::Ready(models(
                codex::Provider::Codex,
                vec![
                    serde_json::json!({"model":"code-1","displayName":"Code model"}),
                    serde_json::json!({"model":"code-2","displayName":"Second code model"}),
                ],
            )),
            Catalog::Ready(models(
                codex::Provider::Claude,
                vec![
                    serde_json::json!({"model":"claude-1","displayName":"Claude model with a deliberately long advertised name"}),
                    serde_json::json!({"model":"claude-old","displayName":"Older Claude model","isLegacy":true}),
                ],
            )),
        ];
    }
    fn state() -> codex::Snapshot {
        let mut state = super::super::tests::snapshot();
        state.saved.provider = codex::Provider::Codex;
        state.model = Some("code-1".into());
        state.saved.draft = "Keep this draft".into();
        state
    }
    fn draw(cx: &mut gpui::VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            let _ = window.draw(cx);
        });
    }

    #[gpui::test]
    fn remote_picker_uses_only_session_rows_and_updates_after_host_refresh(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        });
        let mut input = state();
        input.saved.cwd = "/missing/controller/path".into();
        input.models =
            vec![serde_json::json!({"model":"remote-1","displayName":"Host advertised"})].into();
        let session =
            cx.update(|cx| cx.new(|cx| CodexSession::draft_pending(input.saved.clone(), cx)));
        let (picker, cx) = cx.add_window_view(|window, cx| {
            let mut picker = ModelPicker::new(&input, false, window, cx);
            picker.use_remote(&session, cx);
            picker.discover(cx);
            picker
        });
        draw(cx);
        cx.update(|_, cx| {
            let picker = picker.read(cx);
            assert_eq!(picker.visible(cx)[0].name, "Host advertised");
            assert!(picker.request_subscriptions.iter().all(Option::is_none));
            assert!(!picker.shows_provider(codex::Provider::Claude, cx));
            session.update(cx, |s, cx| {
                s.state.models = vec![serde_json::json!({"model":"remote-2"})].into();
                cx.notify()
            });
        });
        draw(cx);
        cx.update(|_, cx| {
            let rows = picker.read(cx).visible(cx);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, "remote-2");
        });
    }

    #[gpui::test]
    fn cold_picker_discovers_only_confirmed_providers_and_keeps_typed_query(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        });
        let (picker, cx) = cx.add_window_view(|window, cx| {
            let picker = ModelPicker::new(&state(), true, window, cx);
            picker
                .availability
                .as_ref()
                .unwrap()
                .update(cx, |availability, _| {
                    availability.pending = true;
                });
            picker
        });
        draw(cx);
        assert!(cx.debug_bounds("model-provider-1").is_none());
        assert!(cx.debug_bounds("model-provider-2").is_none());
        cx.simulate_input("claude");
        cx.update(|_, cx| {
            picker.update(cx, |picker, cx| {
                seed(picker);
                picker
                    .availability
                    .as_ref()
                    .unwrap()
                    .update(cx, |availability, _| {
                        availability.available = [Some(false), Some(true)];
                    });
                picker.update_provider_groups(cx);
                assert_eq!(picker.filter, Filter::Provider(codex::Provider::Claude));
                assert_eq!(picker.search.read(cx).value().as_ref(), "claude");
                assert!(picker
                    .visible(cx)
                    .iter()
                    .all(|model| model.provider == codex::Provider::Claude));
                cx.notify();
            });
        });
        draw(cx);
        assert!(cx.debug_bounds("model-provider-1").is_none());
        assert!(cx.debug_bounds("model-provider-2").is_some());
    }

    #[gpui::test]
    fn missing_provider_hides_its_group_and_cached_favorites(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        });
        let (picker, cx) = cx.add_window_view(|window, cx| {
            let mut picker = test_picker(&state(), true, window, cx);
            seed(&mut picker);
            picker.saved.cwd = std::env::temp_dir().to_string_lossy().into_owned();
            picker
        });
        cx.update(|_, cx| {
            for (missing, available, missing_model, available_model) in [
                (
                    codex::Provider::Codex,
                    codex::Provider::Claude,
                    "code-1",
                    "claude-1",
                ),
                (
                    codex::Provider::Claude,
                    codex::Provider::Codex,
                    "claude-1",
                    "code-1",
                ),
            ] {
                cx.global_mut::<SettingsState>()
                    .store
                    .toggle_model_favorite(missing, missing_model);
                cx.global_mut::<SettingsState>()
                    .store
                    .toggle_model_favorite(available, available_model);
                picker.update(cx, |picker, cx| {
                    seed(picker);
                    let availability = picker.availability.clone().unwrap();
                    availability.update(cx, |availability, _| {
                        availability.pending = true;
                        availability.available = [Some(true); 2];
                        availability.available[index(missing)] = Some(false);
                    });
                    let generation = picker.generations[index(missing)];
                    let rows = vec![serde_json::json!({"model": missing_model})];
                    picker.change_filter(Filter::Favorites, cx);
                    assert!(matches!(picker.catalogs[index(missing)], Catalog::Missing));
                    assert_eq!(
                        picker
                            .visible(cx)
                            .iter()
                            .map(|m| m.id.as_str())
                            .collect::<Vec<_>>(),
                        [available_model]
                    );
                    picker.complete_models(missing, generation, Ok(rows.clone()), cx);
                    assert!(matches!(picker.catalogs[index(missing)], Catalog::Missing));
                    assert!(cx
                        .global::<SettingsState>()
                        .store
                        .is_model_favorite(missing, missing_model));

                    picker.change_filter(Filter::Provider(missing), cx);
                    assert_eq!(picker.filter, Filter::Provider(available));
                    assert_eq!(picker.saved.provider, codex::Provider::Codex);

                    availability.update(cx, |availability, _| {
                        availability.available[index(missing)] = Some(true);
                    });
                    picker.catalog_fixture = Some((missing, rows.clone(), false));
                    cx.global_mut::<SettingsState>()
                        .store
                        .toggle_model_favorite(available, available_model);
                    picker.filter = Filter::Favorites;
                    picker.refresh_visible(cx);
                    assert!(picker.shows_provider(missing, cx));
                    assert!(matches!(picker.catalogs[index(missing)], Catalog::Loading));
                    let (saved, args) = picker.discovery_request(missing, cx);
                    let request = shared_request(Scope::new(&saved, &args).into(), cx);
                    request.update(cx, |request, cx| request.finish(Ok(rows), cx));
                    picker.sync_request(
                        missing,
                        picker.generations[index(missing)],
                        request.read(cx).clone(),
                        cx,
                    );
                    assert!(picker.visible(cx).iter().any(|m| m.id == missing_model));
                });
                cx.global_mut::<SettingsState>()
                    .store
                    .toggle_model_favorite(missing, missing_model);
            }
        });
    }
    #[gpui::test]
    fn discovery_only_loads_browsed_or_favorited_providers(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        });
        let (_, _) = cx.add_window_view(|window, cx| {
            let mut state = state();
            state.saved.cwd = "/missing-catalog-fixture".into();
            state.models.clear();
            let picker = cx.new(|cx| {
                let mut picker = test_picker(&state, true, window, cx);
                picker.discover(cx);
                assert!(matches!(picker.catalogs[0], Catalog::Error(_)));
                assert!(matches!(picker.catalogs[1], Catalog::Unloaded));
                picker.change_filter(Filter::Provider(codex::Provider::Claude), cx);
                assert!(matches!(picker.catalogs[1], Catalog::Error(_)));
                picker
            });
            picker.update(cx, |picker, cx| {
                picker.catalogs = [Catalog::Unloaded, Catalog::Unloaded];
                cx.global_mut::<SettingsState>()
                    .store
                    .toggle_model_favorite(codex::Provider::Claude, "claude-1");
                picker.change_filter(Filter::Favorites, cx);
                assert!(matches!(picker.catalogs[0], Catalog::Unloaded));
                assert!(matches!(picker.catalogs[1], Catalog::Error(_)));
                picker.allow_switch = false;
                picker.catalogs = [Catalog::Unloaded, Catalog::Unloaded];
                picker.discover(cx);
                assert!(
                    picker
                        .catalogs
                        .iter()
                        .all(|catalog| matches!(catalog, Catalog::Unloaded)),
                    "running Codex must not discover a Claude favorite"
                );
            });
            gpui_component::Root::new(picker, window, cx).bordered(false)
        });
    }

    #[test]
    fn automatic_retries_back_off_to_five_minutes() {
        let mut schedule = RetrySchedule::default();
        let mut now = Instant::now();
        assert!(!schedule.due(now));
        for delay in [15, 30, 60, 120, 240, 300, 300] {
            schedule.record_failure(now);
            now += Duration::from_secs(delay);
            assert!(!schedule.due(now - Duration::from_millis(1)));
            assert!(schedule.due(now));
        }
    }

    #[gpui::test]
    fn open_picker_refreshes_expired_models_without_reopening(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        });
        let cwd = tempfile::tempdir().unwrap();
        let provider = codex::Provider::Codex;
        let (picker, cx) = cx.add_window_view(|window, cx| {
            let mut state = state();
            state.saved.cwd = cwd.path().to_string_lossy().into_owned();
            let mut picker = ModelPicker::new(&state, false, window, cx);
            picker.catalogs[0] = Catalog::Unloaded;
            picker.catalog_fixture =
                Some((provider, vec![serde_json::json!({"model":"known"})], false));
            picker.discover(cx);
            picker
        });
        cx.run_until_parked();
        picker.update(cx, |picker, cx| {
            assert!(!picker.refreshing[0]);
            assert_eq!(picker.visible(cx)[0].id, "known");
            picker.catalog_fixture.as_mut().unwrap().2 = true;
        });
        cx.executor().advance_clock(Duration::from_secs(15));
        cx.run_until_parked();
        picker.update(cx, |picker, cx| {
            assert!(picker.refreshing[0]);
            assert_eq!(picker.visible(cx)[0].id, "known");
            let (saved, args) = picker.discovery_request(provider, cx);
            let request = shared_request(Scope::new(&saved, &args).into(), cx);
            request.update(cx, |request, cx| {
                request.finish(Ok(vec![serde_json::json!({"model":"new"})]), cx);
            });
        });
        cx.run_until_parked();
        picker.read_with(cx, |picker, cx| {
            assert!(!picker.refreshing[0]);
            assert_eq!(picker.visible(cx)[0].id, "new");
        });
    }

    #[gpui::test]
    fn reopening_reuses_fresh_rows_and_shared_refresh_state(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        });
        let cwd = tempfile::tempdir().unwrap();
        let (_, cx) = cx.add_window_view(|window, cx| {
            let picker = cx.new(|cx| test_picker(&state(), false, window, cx));
            gpui_component::Root::new(picker, window, cx).bordered(false)
        });
        for provider in PROVIDERS {
            let (state, request, reopened) = cx.update(|window, cx| {
                let mut state = state();
                state.saved.cwd = cwd.path().to_string_lossy().into_owned();
                state.saved.provider = provider;
                state.models.clear();
                let rows = vec![serde_json::json!({"model":"cached"})];
                let args = crate::views::sidebar::dashboard::dashboard_launch_args(
                    &state.saved,
                    provider,
                    cx,
                );
                let scope = Scope::new(&state.saved, &args);
                let make_picker = |stale, window: &mut Window, cx: &mut App| {
                    cx.new(|cx| {
                        let mut picker = test_picker(&state, false, window, cx);
                        picker.catalog_fixture = Some((provider, rows.clone(), stale));
                        picker.discover(cx);
                        picker
                    })
                };

                for _ in 0..2 {
                    let warm = make_picker(false, window, cx);
                    assert!(!warm.read(cx).refreshing[index(provider)]);
                    assert_eq!(warm.read(cx).visible(cx)[0].id, "cached");
                }
                let first = make_picker(true, window, cx);
                assert!(first.read(cx).refreshing[index(provider)]);
                drop(first);
                let request = shared_request(scope.clone().into(), cx);
                assert!(request.read(cx).pending);
                let reopened = make_picker(true, window, cx);
                assert!(reopened.read(cx).refreshing[index(provider)]);
                assert_eq!(reopened.read(cx).visible(cx)[0].id, "cached");
                assert_eq!(
                    shared_request(scope.into(), cx).entity_id(),
                    request.entity_id()
                );
                (state, request, reopened)
            });
            cx.update(|_, cx| {
                request.update(cx, |request, cx| request.finish(Err("offline".into()), cx));
            });
            cx.update(|window, cx| {
                assert_eq!(
                    reopened.read(cx).refresh_errors[index(provider)].as_deref(),
                    Some("offline")
                );
                let failed = cx.new(|cx| {
                    let mut picker = test_picker(&state, false, window, cx);
                    picker.catalog_fixture =
                        Some((provider, vec![serde_json::json!({"model":"cached"})], false));
                    picker.discover(cx);
                    picker
                });
                assert_eq!(failed.read(cx).visible(cx)[0].id, "cached");
                assert_eq!(
                    failed.read(cx).refresh_errors[index(provider)].as_deref(),
                    Some("offline")
                );
                assert!(!request.read(cx).pending);
                failed.update(cx, |picker, cx| picker.load(provider, true, cx));
                assert!(request.read(cx).pending);
                assert!(failed.read(cx).refreshing[index(provider)]);
            });
        }
    }

    #[gpui::test]
    fn refresh_retains_models_and_rejects_obsolete_results(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        });
        let dir = tempfile::tempdir().unwrap();
        let (_, _) = cx.add_window_view(|window, cx| {
            let picker = cx.new(|cx| {
                let mut picker = test_picker(&state(), true, window, cx);
                seed(&mut picker);
                picker.saved.cwd = dir.path().to_string_lossy().into_owned();
                picker.catalog_fixture = Some((
                    codex::Provider::Codex,
                    vec![serde_json::json!({"model":"cached"})],
                    true,
                ));
                picker.refreshing[1] = true;
                picker.refresh_visible(cx);
                assert!(
                    matches!(picker.catalogs[0], Catalog::Ready(_)),
                    "visible provider refresh retains its usable rows while another provider is busy"
                );
                picker.refreshing[1] = false;
                for provider in [codex::Provider::Codex, codex::Provider::Claude] {
                    let i = index(provider);
                    picker.filter = Filter::Provider(provider);
                    let before = picker
                        .visible(cx)
                        .iter()
                        .map(|m| m.id.clone())
                        .collect::<Vec<_>>();
                    picker.generations[i] = 2;
                    picker.refreshing[i] = true;
                    picker.complete_models(provider, 1, Ok(vec![]), cx);
                    assert!(picker.refreshing[i]);
                    picker.complete_models(provider, 2, Err("offline".into()), cx);
                    assert!(!picker.refreshing[i]);
                    assert_eq!(picker.refresh_errors[i].as_deref(), Some("offline"));
                    assert_eq!(
                        picker
                            .visible(cx)
                            .iter()
                            .map(|m| m.id.clone())
                            .collect::<Vec<_>>(),
                        before
                    );
                    picker.complete_models(
                        provider,
                        2,
                        Ok(vec![serde_json::json!({"model":"new"})]),
                        cx,
                    );
                    assert!(picker.refresh_errors[i].is_none());
                    assert_eq!(picker.visible(cx)[0].id, "new");
                }
                picker
            });
            gpui_component::Root::new(picker, window, cx).bordered(false)
        });
    }

    #[gpui::test]
    fn picker_shows_every_model_without_internal_scrolling(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let picker = cx.new(|cx| {
                let mut picker = test_picker(&state(), false, window, cx);
                picker.catalogs[0] = Catalog::Ready(
                    (0..8)
                        .map(|i| Model {
                            provider: codex::Provider::Codex,
                            id: format!("model-{i}"),
                            name: format!("Model {i}"),
                            legacy: false,
                        })
                        .collect(),
                );
                picker
            });
            gpui_component::Root::new(picker, window, cx).bordered(false)
        });
        cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(1200.)));
        draw(cx);
        let panel = cx.debug_bounds("provider-model-picker").unwrap();
        let last = cx.debug_bounds("model-picker-row-7").unwrap();
        assert!(
            panel.size.height > gpui::px(280.),
            "long catalog grows beyond the old cap"
        );
        assert!(
            last.top() >= panel.top() && last.bottom() <= panel.bottom(),
            "last model is visible without scrolling"
        );
        let before = last;
        cx.simulate_event(gpui::ScrollEvent {
            position: panel.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-200.))),
            modifiers: gpui::Modifiers::default(),
            touch_phase: gpui::TouchPhase::Moved,
            source: gpui::ScrollSource::Pointer,
        });
        draw(cx);
        assert_eq!(cx.debug_bounds("model-picker-row-7").unwrap(), before);
    }

    #[gpui::test]
    fn picker_defaults_to_favorites_only_with_scoped_saved_favorites(
        cx: &mut gpui::TestAppContext,
    ) {
        use grove_core::storage::ModelFavorite;
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        });
        let (_, _) = cx.add_window_view(|window, cx| {
            let mut last = None;
            for (provider, allow_switch, favorite_provider, expected) in [
                (
                    codex::Provider::Codex,
                    true,
                    None,
                    Filter::Provider(codex::Provider::Codex),
                ),
                (
                    codex::Provider::Claude,
                    false,
                    None,
                    Filter::Provider(codex::Provider::Claude),
                ),
                (
                    codex::Provider::Claude,
                    true,
                    Some(codex::Provider::Codex),
                    Filter::Favorites,
                ),
                (
                    codex::Provider::Codex,
                    false,
                    Some(codex::Provider::Claude),
                    Filter::Provider(codex::Provider::Codex),
                ),
                (
                    codex::Provider::Codex,
                    false,
                    Some(codex::Provider::Codex),
                    Filter::Favorites,
                ),
                (
                    codex::Provider::Claude,
                    false,
                    Some(codex::Provider::Claude),
                    Filter::Favorites,
                ),
            ] {
                cx.global_mut::<SettingsState>().store.model_favorites = favorite_provider
                    .into_iter()
                    .map(|provider| ModelFavorite {
                        provider,
                        model: "not-yet-advertised".into(),
                    })
                    .collect();
                let mut state = state();
                state.saved.provider = provider;
                state.models.clear();
                let picker = cx.new(|cx| test_picker(&state, allow_switch, window, cx));
                assert_eq!(
                    picker.read(cx).filter,
                    expected,
                    "saved favorites choose the initial scope before discovery finishes"
                );
                last = Some(picker);
            }
            gpui_component::Root::new(last.unwrap(), window, cx).bordered(false)
        });
    }

    #[gpui::test]
    fn picker_keyboard_browsing_favorites_and_selection_are_independent(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        });
        let mut retained = None;
        let mut subscription = None;
        let events = Rc::new(RefCell::new(Vec::new()));
        let captured = events.clone();
        let (_, cx) = cx.add_window_view(|window, cx| {
            let picker = cx.new(|cx| {
                let mut picker = test_picker(&state(), true, window, cx);
                seed(&mut picker);
                picker
            });
            retained = Some(picker.clone());
            subscription = Some(cx.subscribe(&picker, move |_, _, event: &PickerEvent, _| {
                captured.borrow_mut().push(event.clone());
            }));
            gpui_component::Root::new(picker, window, cx).bordered(false)
        });
        let picker = retained.unwrap();
        draw(cx);
        picker.read_with(cx, |p, _| assert!(!p.keyboard_cursor));
        cx.simulate_keystrokes("down");
        draw(cx);
        picker.read_with(cx, |p, _| {
            assert!(p.keyboard_cursor);
            assert_eq!(p.cursor, 0, "first Down enters the first result");
        });
        cx.simulate_keystrokes("down");
        draw(cx);
        picker.read_with(cx, |p, _| assert_eq!(p.cursor, 1));
        cx.update(|_, cx| {
            picker.update(cx, |picker, cx| {
                let Catalog::Ready(models) = &mut picker.catalogs[0] else {
                    unreachable!()
                };
                let mut new_model = models[0].clone();
                new_model.id = "newly-advertised".into();
                models.insert(0, new_model);
                cx.notify();
            });
        });
        draw(cx);
        picker.read_with(cx, |picker, cx| {
            assert_eq!(picker.cursor, 2);
            assert_eq!(picker.visible(cx)[picker.cursor].id, "code-2");
        });
        cx.update(|_, cx| {
            picker.update(cx, |picker, cx| {
                seed(picker);
                cx.notify();
            })
        });
        draw(cx);
        // Pointer favorite activation must not bubble into the enclosing model row.
        let favorite = cx.debug_bounds("model-favorite-0").unwrap();
        let row = cx.debug_bounds("model-picker-row-0").unwrap();
        let panel = cx.debug_bounds("provider-model-picker").unwrap();
        let rail = cx.debug_bounds("model-provider-rail").unwrap();
        assert_eq!(
            rail.size.height,
            panel.size.height - gpui::px(2.0),
            "provider seam spans the content-fitting panel"
        );
        let (row_height, favorite_size, expected_height) = cx.update(|window, _| {
            (
                rpx(MODEL_ROW_H).to_pixels(window.rem_size()),
                rpx(CHROME_CONTROL_H).to_pixels(window.rem_size()),
                rpx(SEARCH_H + SPACE_LG * 2.0 + MODEL_ROW_H * 2.0 + SPACE_XS)
                    .to_pixels(window.rem_size())
                    + gpui::px(2.0),
            )
        });
        assert_eq!(row.size.height, row_height);
        assert_eq!(favorite.size, gpui::size(favorite_size, favorite_size));
        assert_eq!(
            panel.size.height, expected_height,
            "short lists hug their content"
        );
        assert!(favorite.left() >= row.left() && favorite.right() <= row.right());
        cx.simulate_click(favorite.center(), gpui::Modifiers::default());
        draw(cx);
        assert!(
            events.borrow().is_empty(),
            "favorite click must not select a model"
        );
        cx.update(|_, cx| {
            assert!(cx
                .global::<SettingsState>()
                .store
                .is_model_favorite(codex::Provider::Codex, "code-1"));
        });
        cx.simulate_click(favorite.center(), gpui::Modifiers::default());
        draw(cx);
        assert!(events.borrow().is_empty());
        // Browsing changes only the filter, never launch identity or draft.
        let target = cx.debug_bounds("model-provider-2").unwrap().center();
        cx.simulate_click(target, gpui::Modifiers::default());
        draw(cx);
        picker.read_with(cx, |p, cx| {
            assert_eq!(p.saved.provider, codex::Provider::Codex);
            assert!(
                p.saved.draft.is_empty(),
                "discovery does not retain the draft"
            );
            assert_eq!(p.visible(cx).len(), 1);
        });
        assert!(events.borrow().is_empty());
        // Tab-reachable favorite activation must not be intercepted as model selection.
        cx.update(|window, cx| {
            picker.update(cx, |p, cx| {
                p.row_focus
                    .get("Claude:claude-1")
                    .unwrap()
                    .1
                    .focus(window, cx);
            });
        });
        cx.simulate_keystrokes("enter");
        draw(cx);
        assert!(
            events.borrow().is_empty(),
            "favorite Enter must not select a model"
        );
        cx.update(|_, cx| {
            assert!(cx
                .global::<SettingsState>()
                .store
                .is_model_favorite(codex::Provider::Claude, "claude-1"));
        });
        let target = cx.debug_bounds("model-provider-0").unwrap().center();
        cx.simulate_click(target, gpui::Modifiers::default());
        draw(cx);
        picker.read_with(cx, |p, cx| {
            let values = p.visible(cx);
            assert_eq!(values.len(), 1);
            assert_eq!(values[0].provider, codex::Provider::Claude);
        });
        // Search filters literal names; entering a result emits a composite identity.
        cx.update(|window, cx| {
            picker.update(cx, |p, cx| {
                p.search.update(cx, |input, cx| {
                    input.set_value("long advertised", window, cx);
                });
                p.search.focus_handle(cx).focus(window, cx);
            });
        });
        draw(cx);
        cx.simulate_keystrokes("enter");
        draw(cx);
        assert!(
            matches!(events.borrow().last(),Some(PickerEvent::Select(codex::Provider::Claude,id)) if id=="claude-1")
        );
        events.borrow_mut().clear();
        // A focused row's Enter chooses that row, not the old search cursor.
        cx.update(|window, cx| {
            picker.update(cx, |p, cx| {
                p.change_filter(Filter::Provider(codex::Provider::Codex), cx);
                p.search
                    .update(cx, |input, cx| input.set_value("", window, cx));
            });
        });
        draw(cx);
        cx.update(|window, cx| {
            picker.update(cx, |p, cx| {
                p.row_focus.get("Codex:code-2").unwrap().0.focus(window, cx);
            });
        });
        cx.simulate_keystrokes("enter");
        draw(cx);
        assert!(
            matches!(events.borrow().last(),Some(PickerEvent::Select(codex::Provider::Codex,id)) if id=="code-2")
        );
        events.borrow_mut().clear();
        cx.simulate_keystrokes("escape");
        draw(cx);
        assert!(matches!(events.borrow().last(), Some(PickerEvent::Dismiss)));
        drop(subscription);
    }

    #[gpui::test]
    fn picker_active_sessions_exclude_other_provider_and_catalogs_are_truthful(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        });
        let mut retained = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let picker = cx.new(|cx| {
                let mut p = test_picker(&state(), false, window, cx);
                seed(&mut p);
                p
            });
            retained = Some(picker.clone());
            gpui_component::Root::new(picker, window, cx).bordered(false)
        });
        let picker = retained.unwrap();
        draw(cx);
        assert!(cx.debug_bounds("model-provider-2").is_none());
        cx.update(|_, cx| {
            picker.update(cx, |p, cx| {
                p.filter = Filter::Favorites;
                SettingsState::update(cx, |s| {
                    s.toggle_model_favorite(codex::Provider::Claude, "claude-1");
                });
                assert!(p.visible(cx).is_empty());
            });
        });
        // Malformed and duplicate catalog entries are not selectable rows.
        assert_eq!(
            models(
                codex::Provider::Codex,
                vec![
                    serde_json::json!({"displayName":"missing"}),
                    serde_json::json!({"model":""}),
                    serde_json::json!({"model":"a"}),
                    serde_json::json!({"model":"a"})
                ]
            )
            .len(),
            1
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "opens isolated native model picker QA"]
    fn provider_catalog_native_capture() {
        assert!(std::env::var_os("GROVE_CONFIG_DIR").is_some());
        let output = std::path::PathBuf::from(std::env::var("GROVE_CATALOG_CAPTURE_DIR").unwrap());
        assert!(output.is_absolute());
        fs_err::create_dir_all(&output).unwrap();
        let narrow = std::env::var_os("GROVE_CATALOG_NARROW").is_some();
        gpui_platform::application()
            .with_assets(crate::assets::Assets)
            .run(move |cx| {
                gpui_component::init(cx);
                crate::fonts::register(cx).unwrap();
                cx.set_reduce_motion(true);
                cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
                c::sync_component_theme(cx);
                let mut retained = None;
                let window = cx
                    .open_window(
                        gpui::WindowOptions {
                            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                                gpui::point(gpui::px(30.), gpui::px(30.)),
                                gpui::size(
                                    gpui::px(if narrow { 360. } else { 600. }),
                                    gpui::px(540.),
                                ),
                            ))),
                            ..Default::default()
                        },
                        |window, cx| {
                            window.set_window_title("Grove model catalog QA");
                            let picker = cx.new(|cx| {
                                let mut picker = test_picker(&state(), true, window, cx);
                                picker.saved.cwd = "/missing-catalog-fixture".into();
                                seed(&mut picker);
                                picker
                            });
                            retained = Some(picker.clone());
                            cx.new(|cx| {
                                gpui_component::Root::new(picker, window, cx)
                                    .bordered(false)
                                    .bg(c::BG())
                            })
                        },
                    )
                    .unwrap();
                let picker = retained.unwrap();
                cx.activate(true);
                cx.spawn(async move |cx| {
                    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
                        for mode in ["cold", "arrival", "ready", "refreshing", "missing", "failure"] {
                            cx.update_window(window.into(), |_, window, cx| {
                                picker.update(cx, |picker, cx| {
                                    seed(picker);
                                    picker.filter = Filter::Provider(provider);
                                    picker.refreshing = [false; 2];
                                    picker.refresh_errors = [None, None];
                                    if mode == "cold" {
                                        picker.catalogs[index(provider)] = Catalog::Loading;
                                        picker.search.focus_handle(cx).focus(window, cx);
                                    } else if mode == "arrival" {
                                        let generation = picker.generations[index(provider)];
                                        picker.complete_models(provider, generation, Ok(vec![
                                            serde_json::json!({"model":"new","displayName":"New model"})
                                        ]), cx);
                                        assert_eq!(picker.search.read(cx).value().as_str(), "new");
                                        assert_eq!(picker.visible(cx)[0].id, "new");
                                        assert!(picker.search.focus_handle(cx).is_focused(window));
                                    } else {
                                        picker.search.update(cx, |input, cx| input.set_value("", window, cx));
                                    }
                                    if mode == "refreshing" {
                                        picker.refreshing[index(provider)] = true;
                                    }
                                    if mode == "failure" {
                                        picker.catalogs[index(provider)] = Catalog::Error("Model discovery failed.".into());
                                    }
                                    if mode == "missing" {
                                        picker.missing_fixture = Some(provider);
                                        picker.discover(cx);
                                        picker.missing_fixture = None;
                                        let Filter::Provider(available) = picker.filter else {
                                            panic!("available provider should be selected");
                                        };
                                        assert_ne!(available, provider);
                                        assert!(!picker.shows_provider(provider, cx));
                                        picker.rail_focus[index(available) + 1].focus(window, cx);
                                    } else if mode != "cold" && mode != "arrival" {
                                        picker.refresh_focus.focus(window, cx);
                                    }
                                    cx.notify();
                                });
                                window.refresh();
                            })
                            .unwrap();
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(250))
                                .await;
                            if mode == "cold" {
                                cx.update_window(window.into(), |_, window, cx| {
                                    for key in ["n", "e", "w"] {
                                        window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
                                    }
                                    picker.read_with(cx, |picker, cx| {
                                        assert_eq!(picker.search.read(cx).value().as_str(), "new");
                                    });
                                    window.refresh();
                                }).unwrap();
                                cx.background_executor().timer(Duration::from_millis(100)).await;
                            }
                            let file = output.join(format!("{provider:?}-{mode}.png"));
                            assert!(
                                std::process::Command::new("import")
                                    .args(["-window", "Grove model catalog QA"])
                                    .arg(file)
                                    .status()
                                    .unwrap()
                                    .success()
                            );
                        }
                    }
                    cx.update_window(window.into(), |_, window, cx| {
                        picker.update(cx, |picker, cx| {
                            picker.refresh_errors = [None, None];
                            picker.refresh_focus.focus(window, cx);
                        });
                        window.dispatch_keystroke(gpui::Keystroke::parse("space").unwrap(), cx);
                        picker.read_with(cx, |picker, _| {
                            assert!(
                                matches!(picker.catalogs[1], Catalog::Error(_)),
                                "Space activates refresh on the focused native control"
                            );
                            assert!(
                                matches!(picker.catalogs[0], Catalog::Ready(_)),
                                "refresh preserves the other provider"
                            );
                        });
                        window.blur(cx);
                        window.refresh();
                    })
                    .unwrap();
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(100))
                        .await;
                    cx.update_window(window.into(), |_, window, _| window.remove_window())
                        .unwrap();
                    drop(picker);
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(100))
                        .await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
    }

    #[test]
    #[ignore = "requires macOS Metal renderer; writes native picker PNGs to /tmp"]
    #[cfg(target_os = "macos")]
    fn provider_picker_native_snapshots() {
        let mut cx = gpui::HeadlessAppContext::with_platform(
            crate::platform::test_text_system(),
            Arc::new(crate::assets::Assets),
            gpui_platform::current_headless_renderer,
        );
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::fonts::register(cx).unwrap();
            cx.set_reduce_motion(true);
            let mut store = grove_core::storage::Store::default();
            store.toggle_model_favorite(codex::Provider::Codex, "code-1");
            store.toggle_model_favorite(codex::Provider::Claude, "claude-1");
            cx.set_global(SettingsState::new(store));
        });
        let previous = grove_core::theme::current().name.clone();
        for appearance in ["dark", "light"] {
            cx.update(|cx| {
                assert!(grove_core::theme::set_by_name(&format!(
                    "grove-{appearance}"
                )));
                c::sync_component_theme(cx);
            });
            for (width, rem) in [(420., 16.), (336., 16.), (420., 24.)] {
                cx.update(|cx| gpui_component::Theme::global_mut(cx).font_size = gpui::px(rem));
                let mut modes = vec!["claude", "favorites", "empty", "codex"];
                if appearance == "dark" && rem == 16.0 {
                    modes.extend(["hover", "keyboard", "favorite-focus"]);
                    if width == 420.0 {
                        modes.push("overflow");
                    }
                }
                for mode in modes {
                    let mut retained = None;
                    let window = cx
                        .open_window(gpui::size(gpui::px(width), gpui::px(480.)), |window, cx| {
                            window.set_rem_size(gpui::px(rem));
                            let picker = cx.new(|cx| {
                                let mut p = test_picker(&state(), true, window, cx);
                                seed(&mut p);
                                if ["codex", "hover", "keyboard", "favorite-focus", "overflow"].contains(&mode) {
                                    p.filter = Filter::Provider(codex::Provider::Codex);
                                    p.catalogs[0] = Catalog::Ready(models(codex::Provider::Codex, vec![
                                        serde_json::json!({"model":"code-1","displayName":"GPT-6.1-Sol"}),
                                        serde_json::json!({"model":"code-2","displayName":"GPT-6.1 Terra"}),
                                        serde_json::json!({"model":"code-3","displayName":"GPT-6-Luna"}),
                                    ]));
                                    p.selected = Some("code-2".into());
                                    if mode == "overflow" {
                                        if let Catalog::Ready(models) = &mut p.catalogs[0] {
                                            for index in 4..=12 {
                                                models.push(Model {
                                                    provider: codex::Provider::Codex,
                                                    id: format!("code-{index}"),
                                                    name: format!("Additional advertised model {index}"),
                                                    legacy: false,
                                                });
                                            }
                                        }
                                    }
                                } else if mode != "favorites" {
                                    p.filter = Filter::Provider(codex::Provider::Claude);
                                }
                                if mode == "empty" {
                                    p.search.update(cx, |input, cx| {
                                        input.set_value("no-matching-model", window, cx);
                                    });
                                }
                                p
                            });
                            retained = Some(picker.clone());
                            cx.new(|cx| {
                                gpui_component::Root::new(picker, window, cx)
                                    .bordered(false)
                                    .bg(c::BG())
                            })
                        })
                        .unwrap();
                    for _ in 0..4 {
                        cx.advance_clock(std::time::Duration::from_millis(16));
                        cx.run_until_parked();
                        cx.update_window(window.into(), |_, window, cx| {
                            window.simulate_next_frame(cx);
                            let _ = window.draw(cx);
                        })
                        .unwrap();
                    }
                    if ["hover", "keyboard", "favorite-focus"].contains(&mode) {
                        cx.update_window(window.into(), |_, window, cx| {
                            if mode == "hover" {
                                // Route a real GPUI pointer event into the first model row.
                                window.simulate_mouse_move(
                                    gpui::point(
                                        rpx(RAIL_W + SPACE_LG * 3.0).to_pixels(window.rem_size()),
                                        rpx(SEARCH_H + SPACE_LG + MODEL_ROW_H / 2.0)
                                            .to_pixels(window.rem_size()),
                                    ),
                                    cx,
                                );
                            } else if mode == "keyboard" {
                                window.dispatch_keystroke(
                                    gpui::Keystroke::parse("down").unwrap(),
                                    cx,
                                );
                            } else {
                                retained.as_ref().unwrap().update(cx, |p, cx| {
                                    p.row_focus.get("Codex:code-2").unwrap().1.focus(window, cx);
                                    cx.notify();
                                });
                                // Explicit target focus plus a routed keyboard event enables
                                // focus_visible without claiming this fixture tested Tab routing.
                                window.dispatch_keystroke(
                                    gpui::Keystroke::parse("right").unwrap(),
                                    cx,
                                );
                            }
                            window.simulate_next_frame(cx);
                            let _ = window.draw(cx);
                        })
                        .unwrap();
                        cx.run_until_parked();
                    }
                    let path = format!(
                        "/tmp/grove-provider-picker-{appearance}-{width:.0}-{rem:.0}-{mode}.png"
                    );
                    let screenshot = cx.capture_screenshot(window.into()).unwrap();
                    screenshot.save(&path).unwrap();
                    eprintln!("Native provider picker: {path}");
                    cx.update_window(window.into(), |_, window, cx| {
                        let p = retained.as_ref().unwrap().read(cx);
                        assert_eq!(p.saved.provider, codex::Provider::Codex);
                        assert_eq!(window.rem_size(), gpui::px(rem));
                        window.remove_window();
                    })
                    .unwrap();
                }
            }
        }
        cx.update(|cx| {
            assert!(grove_core::theme::set_by_name(&previous));
            c::sync_component_theme(cx);
        });
    }
}
