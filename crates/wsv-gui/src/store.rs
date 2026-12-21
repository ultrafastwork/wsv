//! The app's state, owned by the root: service status (polled), the job
//! running (one at a time: services depend on each other), and the notices
//! the user hasn't dismissed. Views read the signals and call the methods;
//! nothing else writes them.

use crate::backend::{Action, Backend, Done, JobReporter};
use crate::model::{self, Svc};
use crate::update::{Found, Offer};
use nsh_core::prelude::*;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use wsv_core::settings::Settings;
use wsv_core::supervisor::{Info, Update};
use wsv_core::{Error, ServiceKind};

/// How often the job's progress is copied to the screen.
const PROGRESS_EVERY: Duration = Duration::from_millis(150);
/// Success notices go away by themselves after this.
const NOTICE_LIFETIME: Duration = Duration::from_secs(8);

/// Backends by key. A root's props must be plain values (components can be
/// exported to TSX), so the app gets the key of its backend, not the
/// backend: the real app registers [`crate::backend::Core`], each test its
/// own fake.
static BACKENDS: Mutex<Vec<Arc<dyn Backend>>> = Mutex::new(Vec::new());

/// Keep `backend` for a root; the key goes in [`crate::AppProps`].
pub fn register(backend: Arc<dyn Backend>) -> u32 {
    let mut all = BACKENDS.lock().unwrap_or_else(|e| e.into_inner());
    all.push(backend);
    u32::try_from(all.len() - 1).expect("fewer than 4 billion backends")
}

fn registered(key: u32) -> Arc<dyn Backend> {
    let all = BACKENDS.lock().unwrap_or_else(|e| e.into_inner());
    all.get(key as usize)
        .cloned()
        .expect("the backend was registered before the app started")
}

/// A job in progress, as the screen shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct JobView {
    pub title: String,
    pub step: String,
    pub fraction: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub id: u64,
    pub tone: Tone,
    pub message: String,
    pub notes: Vec<String>,
    /// How to fix it, for errors.
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Dashboard,
    Sites,
    /// Each service on its own: state, settings, config files, versions.
    Stack,
    Logs,
    /// wsv itself: the supervisor, the local CA, its folders.
    Settings,
}

impl Page {
    pub const ALL: [Self; 5] = [
        Self::Dashboard,
        Self::Sites,
        Self::Stack,
        Self::Logs,
        Self::Settings,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Dashboard => "Dashboard",
            Self::Sites => "Sites",
            Self::Stack => "Stack",
            Self::Logs => "Logs",
            Self::Settings => "Settings",
        }
    }
}

/// What is known about a newer wsv.
#[derive(Debug, Clone, PartialEq)]
pub enum UpdateState {
    Unknown,
    Checking,
    UpToDate,
    Available(Offer),
    Failed(String),
}

#[derive(Clone, Copy)]
pub struct Store {
    /// The root's: the store's tasks and timers run under it, so a job
    /// outlives the button that started it (a form that closes on submit,
    /// a confirmation that goes away) and ends only with the app.
    owner: Owner,
    backend: Stored<Arc<dyn Backend>>,
    pub page: Signal<Page>,
    /// The service the Stack page shows (and the Logs page opens on).
    pub focus: Signal<ServiceKind>,
    /// The last status of every service (shown or not), in
    /// [`ServiceKind::ALL`] order; empty until the first.
    pub services: Signal<Vec<Svc>>,
    /// Why the last status failed, if it did.
    pub status_error: Signal<Option<String>>,
    pub job: Signal<Option<JobView>>,
    pub notices: Signal<Vec<Notice>>,
    /// Bumped when a job ends, so screens showing what it changed reload.
    pub changes: Signal<u64>,
    /// The supervisor, as last pushed or asked; `None`: not running.
    pub supervisor: Signal<Option<Info>>,
    /// The status comes from the supervisor's push (no polling then).
    pub pushed: Signal<bool>,
    /// wsv's settings, once read.
    pub settings: Signal<Option<Settings>>,
    /// What the last check for a newer wsv found.
    pub update: Signal<UpdateState>,
    polling: Stored<bool>,
    /// A subscription is being made or read.
    feeding: Stored<bool>,
    next_notice: Stored<u64>,
}

impl Store {
    /// The store of the backend registered under `key` ([`register`]).
    /// Make it in the root, whose owner it keeps.
    pub fn new(key: u32) -> Self {
        Self {
            owner: Owner::current(),
            backend: stored(registered(key)),
            page: signal(Page::Dashboard),
            focus: signal(ServiceKind::Nginx),
            services: signal(Vec::new()),
            status_error: signal(None),
            job: signal(None),
            notices: signal(Vec::new()),
            changes: signal(0),
            supervisor: signal(None),
            pushed: signal(false),
            settings: signal(None),
            update: signal(UpdateState::Unknown),
            polling: stored(false),
            feeding: stored(false),
            next_notice: stored(0),
        }
    }

    pub fn backend(&self) -> Arc<dyn Backend> {
        self.backend.get()
    }

    /// Open `page` on `kind`'s part of it (Stack, Logs).
    pub fn show(self, page: Page, kind: ServiceKind) {
        self.focus.set(kind);
        self.page.set(page);
    }

    pub fn busy(&self) -> bool {
        self.job.with(Option::is_some)
    }

    pub fn service(&self, kind: ServiceKind) -> Option<Svc> {
        self.services
            .with(|list| list.iter().find(|s| s.kind == kind).cloned())
    }

    /// Ask for the services' status, unless a request is still out.
    pub fn refresh(self) {
        if self.polling.replace(true) {
            return;
        }
        let backend = self.backend();
        self.in_root(|| {
            spawn(async move {
                let result = blocking(move || backend.status()).await;
                self.polling.replace(false);
                match result {
                    Ok(Ok(list)) => {
                        let sup = untracked(|| self.supervisor.get());
                        self.services.set(model::services(&list, sup.as_ref()));
                        self.status_error.set(None);
                    }
                    Ok(Err(e)) => self.status_error.set(Some(e.message)),
                    Err(e) => self.status_error.set(Some(e.to_string())),
                }
            })
        });
    }

    /// Take the status from the supervisor's push while one runs (polling
    /// stops meanwhile). Does nothing while a subscription is out; when it
    /// ends (the supervisor stopped), polling takes over again.
    pub fn watch(self) {
        if self.feeding.replace(true) {
            return;
        }
        let backend = self.backend();
        self.in_root(|| {
            spawn(async move {
                let feed = blocking(move || backend.subscribe()).await.ok().flatten();
                if let Some(feed) = feed {
                    let feed = Arc::new(Mutex::new(feed));
                    loop {
                        let f = Arc::clone(&feed);
                        let next = blocking(move || {
                            f.lock().unwrap_or_else(|e| e.into_inner()).next_update()
                        })
                        .await;
                        let Ok(Some(update)) = next else { break };
                        self.apply(update);
                    }
                    self.pushed.set(false);
                    self.supervisor.set(None);
                    self.refresh();
                }
                self.feeding.replace(false);
            })
        });
    }

    fn apply(self, u: Update) {
        self.services
            .set(model::services(&u.services, Some(&u.supervisor)));
        self.status_error.set(None);
        self.supervisor.set(Some(u.supervisor));
        if !untracked(|| self.pushed.get()) {
            self.pushed.set(true);
        }
    }

    /// Ask the supervisor how it is (when its push doesn't say).
    pub fn poll_supervisor(self) {
        if untracked(|| self.pushed.get()) {
            return;
        }
        let backend = self.backend();
        self.in_root(|| {
            spawn(async move {
                if let Ok(info) = blocking(move || backend.supervisor()).await {
                    self.supervisor.set(info);
                }
            })
        });
    }

    /// At launch: start the supervisor if the settings say so, then listen.
    pub fn start_up(self) {
        let backend = self.backend();
        self.in_root(|| {
            spawn(async move {
                let started = blocking(move || backend.auto_start()).await.ok().flatten();
                if let Some(Err(e)) = started {
                    self.notify(
                        Tone::Warning,
                        format!("Could not start the supervisor (wsvd): {}", e.message),
                        Vec::new(),
                        e.hint,
                    );
                }
                self.watch();
            })
        });
    }

    /// Ask the release feed for a newer wsv (quietly: the result shows on
    /// the Settings page and at the sidebar's foot).
    pub fn check_update(self) {
        if untracked(|| self.update.get()) == UpdateState::Checking {
            return;
        }
        self.update.set(UpdateState::Checking);
        let backend = self.backend();
        self.in_root(|| {
            spawn(async move {
                let state = match blocking(move || backend.check_update()).await {
                    Ok(Ok(Found::UpToDate)) => UpdateState::UpToDate,
                    Ok(Ok(Found::Newer(offer))) => UpdateState::Available(offer),
                    Ok(Err(e)) => UpdateState::Failed(e.message),
                    Err(e) => UpdateState::Failed(e.to_string()),
                };
                self.update.set(state);
            })
        });
    }

    /// Install `offer` as a job, then restart into it.
    pub fn install_update(self, offer: Offer) {
        let title = format!("Update wsv to {}", offer.version);
        self.run_job_then(
            title,
            move |b, r| b.install_update(&offer, r),
            nsh_core::element::desktop::restart,
        );
    }

    pub fn load_settings(self) {
        let backend = self.backend();
        self.in_root(|| {
            spawn(async move {
                if let Ok(s) = blocking(move || backend.settings()).await {
                    self.settings.set(Some(s));
                }
            })
        });
    }

    /// Save changed settings (and tell the supervisor). Shown at once; a
    /// failure puts the saved ones back.
    pub fn save_settings(self, next: Settings) {
        if untracked(|| self.settings.get()) == Some(next) {
            return;
        }
        self.settings.set(Some(next));
        let backend = self.backend();
        self.in_root(|| {
            spawn(async move {
                let result = blocking(move || {
                    let r = backend.save_settings(&next);
                    (r, backend.settings())
                })
                .await;
                match result {
                    Ok((Ok(()), _)) => {}
                    Ok((Err(e), saved)) => {
                        self.settings.set(Some(saved));
                        self.notify(Tone::Error, e.message, Vec::new(), e.hint);
                    }
                    Err(e) => self.notify(Tone::Error, e.to_string(), Vec::new(), None),
                }
                self.poll_supervisor();
            })
        });
    }

    /// Start, stop or restart the supervisor, as a job.
    pub fn supervisor_job(self, action: Action) {
        let title = format!("{} wsvd", action.label());
        self.run_job(title, move |b, _| match action {
            Action::Start => b.supervisor_start(),
            Action::Stop => b.supervisor_stop(),
            Action::Restart => {
                b.supervisor_stop()?;
                b.supervisor_start()
            }
        });
    }

    /// Run `f` under the root's owner (see [`Store::owner`]).
    fn in_root<R>(self, f: impl FnOnce() -> R) -> R {
        self.owner.run(f)
    }

    /// Run `work` on a worker thread as the one job, showing its progress,
    /// then a notice with its result. Does nothing while another job runs
    /// (the buttons that start jobs are disabled then).
    pub fn run_job(
        self,
        title: impl Into<String>,
        work: impl FnOnce(&dyn Backend, &JobReporter) -> Result<Done, Error> + Send + 'static,
    ) {
        self.run_job_then(title, work, || {});
    }

    /// [`Store::run_job`], then `then` if the job succeeded.
    pub fn run_job_then(
        self,
        title: impl Into<String>,
        work: impl FnOnce(&dyn Backend, &JobReporter) -> Result<Done, Error> + Send + 'static,
        then: impl FnOnce() + 'static,
    ) {
        if self.busy() {
            return;
        }
        let title = title.into();
        self.job.set(Some(JobView {
            title,
            step: String::new(),
            fraction: None,
        }));
        let reporter = JobReporter::default();
        let shown = reporter.clone();
        let ticker = self.in_root(|| {
            set_interval(PROGRESS_EVERY, move || {
                let p = shown.snapshot();
                let fraction = p.fraction();
                self.job.update(|job| {
                    if let Some(job) = job {
                        job.step = p.step;
                        job.fraction = fraction;
                    }
                });
            })
        });
        let backend = self.backend();
        let worker_reporter = reporter.clone();
        self.in_root(|| {
            spawn(async move {
                let result = blocking(move || work(&*backend, &worker_reporter)).await;
                ticker.cancel();
                let warnings = reporter.snapshot().warnings;
                self.job.set(None);
                match result {
                    Ok(Ok(done)) => {
                        let mut notes = done.notes;
                        notes.extend(warnings);
                        let id = self.push_notice(Tone::Success, done.message, notes, None);
                        if !done.keep {
                            self.dismiss_later(id);
                        }
                        then();
                    }
                    Ok(Err(e)) => self.notify(Tone::Error, e.message, warnings, e.hint),
                    Err(e) => {
                        self.notify(Tone::Error, format!("The job failed: {e}"), warnings, None)
                    }
                }
                self.changes.update(|n| *n += 1);
                self.refresh();
                // A job may have started (or stopped) the supervisor.
                self.watch();
                self.poll_supervisor();
            })
        });
    }

    /// Start, stop or restart one service.
    pub fn act(self, kind: ServiceKind, action: Action) {
        let title = format!("{} {}", action.label(), kind.display_name());
        self.run_job(title, move |b, r| b.act(kind, action, r));
    }

    /// Start or stop every shown service ([`Svc::shown`]: the core ones and
    /// installed optional ones), in dependency order. A failure doesn't stop
    /// the rest; the notice lists each result.
    pub fn act_all(self, action: Action) {
        let order = match action {
            Action::Stop => ServiceKind::STOP_ORDER,
            _ => ServiceKind::START_ORDER,
        };
        let shown: Vec<ServiceKind> = self
            .services
            .with(|list| list.iter().filter(|s| s.shown()).map(|s| s.kind).collect());
        // Before the first status: the core services.
        let order: Vec<ServiceKind> = order
            .into_iter()
            .filter(|k| {
                if shown.is_empty() {
                    k.is_core()
                } else {
                    shown.contains(k)
                }
            })
            .collect();
        // Redis and Valkey share a port: start only one of them.
        let order = match action {
            Action::Stop => order,
            _ => wsv_core::service::startable(&order),
        };
        let title = format!("{} all services", action.label());
        self.run_job(title, move |b, r| {
            let mut lines = Vec::new();
            let mut failed = Vec::new();
            for kind in order {
                match b.act(kind, action, r) {
                    Ok(done) => lines.push(done.message),
                    Err(e) => {
                        lines.push(format!("{}: {}", kind.display_name(), e.message));
                        failed.push(kind.display_name());
                    }
                }
            }
            if failed.is_empty() {
                Ok(Done {
                    message: format!("{} all services: done.", action.label()),
                    notes: lines,
                    keep: false,
                })
            } else {
                Err(Error::new(format!(
                    "{} failed for {}.\n{}",
                    action.label(),
                    failed.join(", "),
                    lines.join("\n")
                )))
            }
        });
    }

    /// Show a notice; a success goes away by itself after a while.
    pub fn notify(self, tone: Tone, message: String, notes: Vec<String>, hint: Option<String>) {
        let id = self.push_notice(tone, message, notes, hint);
        if tone == Tone::Success {
            self.dismiss_later(id);
        }
    }

    fn dismiss_later(self, id: u64) {
        self.in_root(|| set_timeout(NOTICE_LIFETIME, move || self.dismiss(id)));
    }

    /// Add a notice that stays until dismissed; returns its id.
    fn push_notice(
        self,
        tone: Tone,
        message: String,
        notes: Vec<String>,
        hint: Option<String>,
    ) -> u64 {
        let id = self.next_notice.with(|n| {
            *n += 1;
            *n
        });
        self.notices.update(|list| {
            list.push(Notice {
                id,
                tone,
                message,
                notes,
                hint,
            });
            // The newest few; older ones scroll away with no way to read them.
            let excess = list.len().saturating_sub(4);
            list.drain(..excess);
        });
        id
    }

    /// Open a file or folder with its default app.
    pub fn open_file(self, path: PathBuf) {
        self.in_root(|| {
            spawn(async move {
                if let Err(e) = open_path(path.clone()).await {
                    let msg = format!("Could not open {}: {e}", path.display());
                    self.notify(Tone::Error, msg, Vec::new(), None);
                }
            })
        });
    }

    /// Show a file selected in File Explorer.
    pub fn show_in_folder(self, path: PathBuf) {
        self.in_root(|| {
            spawn(async move {
                if let Err(e) = reveal_path(path.clone()).await {
                    let msg = format!("Could not show {}: {e}", path.display());
                    self.notify(Tone::Error, msg, Vec::new(), None);
                }
            })
        });
    }

    /// Open a URL in the browser.
    pub fn open_link(self, url: String) {
        self.in_root(|| {
            spawn(async move {
                if !open_url(url.clone()).await {
                    self.notify(
                        Tone::Error,
                        format!("Could not open {url}"),
                        Vec::new(),
                        None,
                    );
                }
            })
        });
    }

    pub fn dismiss(self, id: u64) {
        self.notices.update(|list| list.retain(|n| n.id != id));
    }
}

/// The store the root provided; read it while building, never in a listener.
pub fn store() -> Store {
    use_context::<Store>().expect("the root provides the store")
}
