//! `wsv-gui`: the desktop app. `--hidden` starts it in the tray only (for
//! starting it at login). A second launch brings the running one forward.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use std::process::ExitCode;

#[cfg(target_os = "windows")]
fn main() -> ExitCode {
    use nsh_platform_windows as platform;
    use std::sync::Arc;
    use wsv_gui::backend::Core;
    use wsv_gui::{APPEARANCE, App, AppProps};

    // The PHP watchdog and the elevated hosts edit re-run this executable
    // when the GUI started them: answer those before opening any window.
    if let Some(code) = wsv_core::internal::dispatch() {
        return ExitCode::from(u8::try_from(code).unwrap_or(1));
    }
    log_panics(
        wsv_core::Config::load()
            .logs_dir()
            .join("wsv-gui-crash.log"),
    );
    // The old exes an update renamed (in use until that copy quit).
    wsv_core::update::clean_up();
    let hidden = std::env::args().skip(1).any(|a| a == "--hidden");
    let props = AppProps::new(Arc::new(Core::load())).hidden(hidden);

    platform::run_app(
        platform::AppSource::Rust(
            platform::Root::new::<App>(move || props.clone())
                .tokens(wsv_gui::tokens())
                .appearance(APPEARANCE),
        ),
        platform::AppOptions {
            title: "wsv".to_owned(),
            // Another id: a test copy that runs beside the installed app.
            app_id: std::env::var("WSV_GUI_APP_ID")
                .ok()
                .filter(|id| !id.trim().is_empty())
                .unwrap_or_else(|| wsv_core::update::APP_ID.to_owned()),
            size: (960, 680),
            single_instance: true,
            ..Default::default()
        },
    )
}

/// A release build aborts on a panic, and the app has no console to show
/// it: keep the message, where it happened and the backtrace in `file`.
#[cfg(target_os = "windows")]
fn log_panics(file: std::path::PathBuf) {
    use std::io::Write;
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)
        {
            let now = wsv_core::service::watchdog::iso8601(std::time::SystemTime::now());
            let _ = writeln!(
                f,
                "[{now}] wsv-gui {}: {info}\n{backtrace}\n",
                env!("CARGO_PKG_VERSION")
            );
        }
        default(info);
    }));
}

#[cfg(not(target_os = "windows"))]
fn main() -> ExitCode {
    // Internal commands still work, so a core that re-runs this binary isn't stuck.
    if let Some(code) = wsv_core::internal::dispatch() {
        return ExitCode::from(u8::try_from(code).unwrap_or(1));
    }
    // The macOS and Linux backends come with Phase 7c.
    eprintln!("wsv-gui runs on Windows for now; use the `wsv` CLI.");
    ExitCode::FAILURE
}
