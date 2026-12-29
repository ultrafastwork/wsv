//! The app's state, owned by the root: what is selected, service status
//! (polled or pushed), the sites, the job running (one at a time: services
//! depend on each other), the toasts the user hasn't dismissed and the
//! recent activity. Views read the signals and call the methods; nothing
//! else writes them.

use crate::backend::{Action, Backend, Done, JobReporter, NewLogin};
use crate::model::{self, Site, Svc};
use nsh_core::prelude::*;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use wsv_core::settings::Settings;
use wsv_core::site::PhpChoice;
use wsv_core::supervisor::{Info, Update};
use wsv_core::update::{Found, Offer};
use wsv_core::{Error, ServiceKind};

/// How often the job's progress is copied to the screen.
const PROGRESS_EVERY: Duration = Duration::from_millis(150);
/// Success toasts go away by themselves after this.
pub const TOAST_LIFETIME: Duration = Duration::from_secs(4);
/// Toasts shown at once; older ones go (their results stay in Activity).
const TOASTS_SHOWN: usize = 3;
/// Activity entries kept.
const ACTIVITY_KEPT: usize = 30;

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

/// What a job acts on: its row or button shows it busy.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Subject {
    #[default]
    None,
    /// Every service (Start all, Stop all, Install the stack).
    All,
    Service(ServiceKind),
    Site(String),
    /// wsv itself: its update.
    Wsv,
}

/// A job in progress, as the screen shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct JobView {
    pub title: String,
    pub step: String,
    pub fraction: Option<f32>,
    pub subject: Subject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Success,
    Warning,
    Error,
}

/// What a toast offers to do about its error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remedy {
    /// Run the action again.
    Retry(ServiceKind, Action),
    /// Open the service's logs.
    Logs(ServiceKind),
}

impl Remedy {
    pub fn label(self) -> String {
        match self {
            Self::Retry(_, a) => format!("{} again", a.label()),
            Self::Logs(k) => format!("{} logs", k.stack_name()),
        }
    }

    pub fn id(self) -> String {
        match self {
            Self::Retry(k, _) => format!("retry-{}", k.id()),
            Self::Logs(k) => format!("logs-{}", k.id()),
        }
    }
}

/// A result shown as a toast (the bottom right of the window).
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub id: u64,
    pub tone: Tone,
    pub message: String,
    pub notes: Vec<String>,
    /// How to fix it, for errors.
    pub hint: Option<String>,
    /// Up to two things to do about it.
    pub remedies: Vec<Remedy>,
}

/// One line of the Overview's Activity: a job's result.
#[derive(Debug, Clone, PartialEq)]
pub struct Activity {
    pub at: SystemTime,
    pub tone: Tone,
    pub message: String,
}

/// What the content area shows: the Overview, an object (a service, a
/// site), the new-site form, or the logs and settings.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Overview,
    /// One service: its state, settings, config files and versions.
    Service(ServiceKind),
    /// One site: its details, PHP, HTTPS and what serves it.
    Site(String),
    /// The form that creates a site.
    NewSite,
    Logs,
    /// wsv itself: updates, the supervisor, the local CA, its folders.
    Settings,
}

/// The sites, as last read (the sidebar and the Overview share them).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sites {
    /// Read at least once.
    pub loaded: bool,
    /// The document root.
    pub root: String,
    pub list: Vec<Site>,
    /// A MySQL root password is configured (stored or in the environment).
    pub has_password: bool,
    /// The installed PHP versions a site can be pinned to, newest first.
    pub php: Vec<PhpChoice>,
    pub error: Option<String>,
}

impl Sites {
    pub fn get(&self, name: &str) -> Option<&Site> {
        self.list.iter().find(|s| s.name == name)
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
    /// The service the Logs page opens on (the one last opened).
    pub focus: Signal<ServiceKind>,
    /// The last status of every service (shown or not), in
    /// [`ServiceKind::ALL`] order; empty until the first.
    pub services: Signal<Vec<Svc>>,
    /// Why the last status failed, if it did.
    pub status_error: Signal<Option<String>>,
    pub sites: Signal<Sites>,
    /// The MySQL root password given for this session (none configured).
    pub root_password: Signal<Option<String>>,
    /// Store the given password in the Credential Manager.
    pub remember_password: Signal<bool>,
    pub job: Signal<Option<JobView>>,
    /// The toasts.
    pub notices: Signal<Vec<Notice>>,
    /// New sites' generated logins the user hasn't confirmed saving, by site
    /// name. In memory only.
    pub logins: Signal<Vec<(String, NewLogin)>>,
    /// The results of jobs, newest last.
    pub activity: Signal<Vec<Activity>>,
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
    /// The newer version that is downloaded, waiting for the user's click.
    pub downloaded: Signal<Option<String>>,
    /// A request to the feed is out.
    update_asking: Stored<bool>,
    /// A download in the background: runs, and whether to look again after.
    preparing: Stored<bool>,
    prepare_again: Stored<bool>,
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
            page: signal(Page::Overview),
            focus: signal(ServiceKind::Nginx),
            services: signal(Vec::new()),
            status_error: signal(None),
            sites: signal(Sites {
                has_password: true,
                ..Sites::default()
            }),
            root_password: signal(None),
            remember_password: signal(true),
            job: signal(None),
            notices: signal(Vec::new()),
            logins: signal(Vec::new()),
            activity: signal(Vec::new()),
            changes: signal(0),
            supervisor: signal(None),
            pushed: signal(false),
            settings: signal(None),
            update: signal(UpdateState::Unknown),
            downloaded: signal(None),
            update_asking: stored(false),
            preparing: stored(false),
            prepare_again: stored(false),
            polling: stored(false),
            feeding: stored(false),
            next_notice: stored(0),
        }
    }

    pub fn backend(&self) -> Arc<dyn Backend> {
        self.backend.get()
    }

    /// Show `page`.
    pub fn open(self, page: Page) {
        if let Page::Service(kind) = page {
            self.focus.set(kind);
        }
        if untracked(|| self.page.get()) != page {
            self.page.set(page);
        }
    }

    /// The Logs page, on `kind`'s logs.
    pub fn open_logs(self, kind: ServiceKind) {
        self.focus.set(kind);
        self.open(Page::Logs);
    }

    pub fn busy(&self) -> bool {
        self.job.with(Option::is_some)
    }

    /// A job runs on `subject`.
    pub fn busy_on(&self, subject: &Subject) -> bool {
        self.job
            .with(|j| j.as_ref().is_some_and(|j| j.subject == *subject))
    }

    pub fn service(&self, kind: ServiceKind) -> Option<Svc> {
        self.services
            .with(|list| list.iter().find(|s| s.kind == kind).cloned())
    }

    /// The site named `name`, as last read.
    pub fn site(&self, name: &str) -> Option<Site> {
        self.sites.with(|s| s.get(name).cloned())
    }

    /// The MySQL root password is needed and none was given.
    pub fn needs_password(&self) -> bool {
        !self.sites.with(|s| s.has_password) && self.root_password.with(Option::is_none)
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

    /// Read the sites (and whether a root password and which PHP versions
    /// there are) again.
    pub fn load_sites(self) {
        let backend = self.backend();
        self.in_root(|| {
            spawn(async move {
                let result = blocking(move || {
                    let sites = backend.sites();
                    (sites, backend.has_root_password(), backend.php_versions())
                })
                .await;
                let next = match result {
                    Ok((Ok((root, list)), has_password, php)) => Sites {
                        loaded: true,
                        root,
                        list: list.iter().map(Site::from).collect(),
                        has_password,
                        php,
                        error: None,
                    },
                    Ok((Err(e), has_password, php)) => Sites {
                        loaded: true,
                        has_password,
                        php,
                        error: Some(e.message),
                        ..Sites::default()
                    },
                    Err(e) => Sites {
                        loaded: true,
                        has_password: true,
                        error: Some(e.to_string()),
                        ..Sites::default()
                    },
                };
                if untracked(|| self.sites.get()) != next {
                    self.sites.set(next);
                }
                // A site that went away: back to the Overview (unless its page
                // still shows a login to save, and the list only failed).
                if let Page::Site(name) = untracked(|| self.page.get())
                    && untracked(|| self.site(&name)).is_none()
                    && !untracked(|| self.logins.with(|l| l.iter().any(|(n, _)| *n == name)))
                {
                    self.page.set(Page::Overview);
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

    /// Ask the release feed for a newer wsv, showing "Checking…" (at launch
    /// and Check now). The result shows on the Settings page, at the
    /// sidebar's foot and in the tray.
    pub fn check_update(self) {
        self.update.set(UpdateState::Checking);
        self.ask_for_update();
    }

    /// Ask again in the background (the app's update timer).
    pub fn check_update_quietly(self) {
        self.ask_for_update();
    }

    /// One request to the feed at a time. Unless "Checking…" shows (a check
    /// the user sees), a failure keeps what was known: a background check
    /// while offline neither hides an offer nor reports an error.
    fn ask_for_update(self) {
        if self.update_asking.replace(true) {
            return;
        }
        let backend = self.backend();
        self.in_root(|| {
            spawn(async move {
                let found = blocking(move || backend.check_update()).await;
                self.update_asking.replace(false);
                let seen = untracked(|| self.update.get()) == UpdateState::Checking;
                let state = match found {
                    Ok(Ok(Found::UpToDate)) => UpdateState::UpToDate,
                    Ok(Ok(Found::Newer(offer))) => UpdateState::Available(offer),
                    Ok(Err(_)) | Err(_) if !seen => return,
                    Ok(Err(e)) => UpdateState::Failed(e.message),
                    Err(e) => UpdateState::Failed(e.to_string()),
                };
                if untracked(|| self.update.get()) != state {
                    self.update.set(state);
                }
                self.prepare_update();
            })
        });
    }

    /// The newer wsv to tell about: what the feed offers, unless the user
    /// skipped that version. Nothing until the settings say.
    pub fn offer(self) -> Option<Offer> {
        let UpdateState::Available(offer) = self.update.get() else {
            return None;
        };
        let skipped = self
            .settings
            .with(|s| s.as_ref().map(|s| s.updates.skipped.clone()))?;
        (skipped.as_deref() != Some(offer.version.as_str())).then_some(offer)
    }

    /// Download the version on offer in the background, unless it is
    /// skipped or the settings say no; then only delete what was
    /// downloaded before. Quiet: if it fails, installing downloads it as
    /// usual, and the next check tries again.
    fn prepare_update(self) {
        let settled = untracked(|| {
            self.settings.with(Option::is_some)
                && matches!(
                    self.update.get(),
                    UpdateState::UpToDate | UpdateState::Available(_)
                )
        });
        if !settled {
            return;
        }
        if self.preparing.replace(true) {
            self.prepare_again.replace(true);
            return;
        }
        let wanted = untracked(|| {
            self.offer().filter(|_| {
                self.settings
                    .with(|s| s.as_ref().is_some_and(|s| s.updates.download))
            })
        });
        let backend = self.backend();
        self.in_root(|| {
            spawn(async move {
                let version = wanted.as_ref().map(|o| o.version.clone());
                let ready = blocking(move || backend.prepare_update(wanted.as_ref())).await;
                self.downloaded
                    .set(version.filter(|_| matches!(ready, Ok(Ok(())))));
                self.preparing.replace(false);
                if self.prepare_again.replace(false) {
                    self.prepare_update();
                }
            })
        });
    }

    /// "Skip this version" (`None`: undo it), saved in the settings.
    pub fn skip_update(self, version: Option<String>) {
        if let Some(mut s) = untracked(|| self.settings.get()) {
            s.updates.skipped = version;
            self.save_settings(s);
        }
    }

    /// Install `offer` as a job, then restart into it.
    pub fn install_update(self, offer: Offer) {
        let title = format!("Update wsv to {}", offer.version);
        self.run_job_then(
            Subject::Wsv,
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
                    self.prepare_update();
                }
            })
        });
    }

    /// Save changed settings (and tell the supervisor). Shown at once; a
    /// failure puts the saved ones back.
    pub fn save_settings(self, next: Settings) {
        if untracked(|| self.settings.with(|s| s.as_ref() == Some(&next))) {
            return;
        }
        self.settings.set(Some(next.clone()));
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
                self.prepare_update();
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
    pub(crate) fn in_root<R>(self, f: impl FnOnce() -> R) -> R {
        self.owner.run(f)
    }

    /// Run `work` on a worker thread as the one job, showing its progress,
    /// then a toast with its result. Does nothing while another job runs
    /// (the buttons that start jobs are disabled then).
    pub fn run_job(
        self,
        title: impl Into<String>,
        work: impl FnOnce(&dyn Backend, &JobReporter) -> Result<Done, Error> + Send + 'static,
    ) {
        self.run_job_then(Subject::None, title, work, || {});
    }

    /// [`Store::run_job`] on `subject` (its row shows it busy).
    pub fn run_job_on(
        self,
        subject: Subject,
        title: impl Into<String>,
        work: impl FnOnce(&dyn Backend, &JobReporter) -> Result<Done, Error> + Send + 'static,
    ) {
        self.run_job_then(subject, title, work, || {});
    }

    /// [`Store::run_job_on`], then `then` if the job succeeded.
    pub fn run_job_then(
        self,
        subject: Subject,
        title: impl Into<String>,
        work: impl FnOnce(&dyn Backend, &JobReporter) -> Result<Done, Error> + Send + 'static,
        then: impl FnOnce() + 'static,
    ) {
        // A service's failure offers its logs.
        let remedies = match subject {
            Subject::Service(kind) => vec![Remedy::Logs(kind)],
            _ => Vec::new(),
        };
        self.run(subject, remedies, title.into(), work, then);
    }

    /// The one job runner: a failure's toast offers `remedies`.
    fn run(
        self,
        subject: Subject,
        remedies: Vec<Remedy>,
        title: String,
        work: impl FnOnce(&dyn Backend, &JobReporter) -> Result<Done, Error> + Send + 'static,
        then: impl FnOnce() + 'static,
    ) {
        if self.busy() {
            return;
        }
        self.job.set(Some(JobView {
            title,
            step: String::new(),
            fraction: None,
            subject,
        }));
        let site = untracked(|| {
            self.job.with(|j| match j.as_ref().map(|j| &j.subject) {
                Some(Subject::Site(name)) => Some(name.clone()),
                _ => None,
            })
        });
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
                // Every result also goes into Activity.
                let (tone, line) = match &result {
                    Ok(Ok(done)) => (Tone::Success, done.message.clone()),
                    Ok(Err(e)) => (Tone::Error, e.message.clone()),
                    Err(e) => (Tone::Error, format!("The job failed: {e}")),
                };
                self.log_activity(tone, line);
                match result {
                    Ok(Ok(done)) => {
                        let mut notes = done.notes;
                        notes.extend(warnings);
                        if let (Some(name), Some(login)) = (site, done.login) {
                            self.forget_login(&name);
                            self.logins.update(|l| l.push((name, login)));
                        }
                        let id =
                            self.push_notice(Tone::Success, done.message, notes, None, Vec::new());
                        if !done.keep {
                            self.dismiss_later(id);
                        }
                        then();
                    }
                    Ok(Err(e)) => {
                        self.push_notice(Tone::Error, e.message, warnings, e.hint, remedies);
                    }
                    Err(e) => {
                        let message = format!("The job failed: {e}");
                        self.push_notice(Tone::Error, message, warnings, None, remedies);
                    }
                }
                self.changes.update(|n| *n += 1);
                self.refresh();
                self.load_sites();
                // A job may have started (or stopped) the supervisor.
                self.watch();
                self.poll_supervisor();
            })
        });
    }

    /// Start, stop or restart one service. A failed start offers to try
    /// again, and the service's logs.
    pub fn act(self, kind: ServiceKind, action: Action) {
        let title = format!("{} {}", action.label(), kind.display_name());
        let remedies = if action == Action::Stop {
            vec![Remedy::Logs(kind)]
        } else {
            vec![Remedy::Retry(kind, action), Remedy::Logs(kind)]
        };
        self.run(
            Subject::Service(kind),
            remedies,
            title,
            move |b, r| b.act(kind, action, r),
            || {},
        );
    }
    /// The services "all" means: the shown ones ([`Svc::shown`]: the core
    /// ones and installed optional ones), in dependency order for `action`.
    fn all_for(self, action: Action) -> Vec<ServiceKind> {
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
        match action {
            Action::Stop => order,
            _ => wsv_core::service::startable(&order),
        }
    }

    /// Something "Start all" would start is stopped.
    pub fn any_to_start(self) -> bool {
        let order = self.all_for(Action::Start);
        self.services.with(|list| {
            list.iter()
                .any(|s| order.contains(&s.kind) && s.installed && !s.running())
        })
    }

    /// Something runs.
    pub fn any_running(self) -> bool {
        self.services.with(|list| list.iter().any(Svc::running))
    }

    /// Start or stop every shown service, in dependency order. A failure
    /// doesn't stop the rest; the toast lists each result.
    pub fn act_all(self, action: Action) {
        let order = self.all_for(action);
        let title = format!("{} all services", action.label());
        self.run_job_on(Subject::All, title, move |b, r| {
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
                    ..Done::default()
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

    /// Install the catalog's default release of Nginx, PHP and MySQL (what
    /// `wsv stack install` does), for a machine with nothing installed.
    pub fn install_stack(self) {
        self.run_job_on(Subject::All, "Install the stack", |b, r| {
            let versions = b.versions()?;
            let mut done = Vec::new();
            for kind in [ServiceKind::Nginx, ServiceKind::Php, ServiceKind::Mysql] {
                let Some(v) = versions
                    .iter()
                    .find(|s| s.stack == kind)
                    .and_then(|s| s.default.as_deref())
                else {
                    continue;
                };
                done.push(b.install(kind, v, r)?.message);
            }
            Ok(Done {
                message: "The stack is installed.".into(),
                notes: done,
                ..Done::default()
            })
        });
    }

    /// Show a toast; a success goes away by itself after a while.
    pub fn notify(self, tone: Tone, message: String, notes: Vec<String>, hint: Option<String>) {
        let id = self.push_notice(tone, message, notes, hint, Vec::new());
        if tone == Tone::Success {
            self.dismiss_later(id);
        }
    }

    fn dismiss_later(self, id: u64) {
        self.in_root(|| set_timeout(TOAST_LIFETIME, move || self.dismiss(id)));
    }

    /// Add a toast that stays until dismissed, and its line in Activity;
    /// returns its id.
    fn push_notice(
        self,
        tone: Tone,
        message: String,
        notes: Vec<String>,
        hint: Option<String>,
        remedies: Vec<Remedy>,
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
                remedies,
            });
            let excess = list.len().saturating_sub(TOASTS_SHOWN);
            list.drain(..excess);
        });
        id
    }

    /// A line in Activity (its first line only).
    pub fn log_activity(self, tone: Tone, message: String) {
        self.activity.update(|list| {
            list.push(Activity {
                at: SystemTime::now(),
                tone,
                message: message.lines().next().unwrap_or_default().to_owned(),
            });
            let excess = list.len().saturating_sub(ACTIVITY_KEPT);
            list.drain(..excess);
        });
    }

    /// Do what a toast offers.
    pub fn remedy(self, id: u64, remedy: Remedy) {
        self.dismiss(id);
        match remedy {
            Remedy::Retry(kind, action) => self.act(kind, action),
            Remedy::Logs(kind) => self.open_logs(kind),
        }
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

    /// Open a folder in VS Code.
    pub fn open_in_editor(self, path: PathBuf) {
        let backend = self.backend();
        self.in_root(|| {
            spawn(async move {
                let p = path.clone();
                match blocking(move || backend.open_in_editor(&p)).await {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => self.notify(Tone::Error, e.message, Vec::new(), e.hint),
                    Err(e) => self.notify(Tone::Error, e.to_string(), Vec::new(), None),
                }
            })
        });
    }

    /// Put `text` on the clipboard, with a quiet confirmation.
    pub fn copy(self, text: String, what: &str) {
        drop(set_clipboard_text(text));
        self.notify(Tone::Success, format!("{what} copied."), Vec::new(), None);
    }

    /// `site`'s generated login was saved (or the site is gone).
    pub fn forget_login(self, site: &str) {
        self.logins.update(|l| l.retain(|(name, _)| name != site));
    }

    pub fn dismiss(self, id: u64) {
        self.notices.update(|list| list.retain(|n| n.id != id));
    }
}

/// The store the root provided; read it while building, never in a listener.
pub fn store() -> Store {
    use_context::<Store>().expect("the root provides the store")
}
