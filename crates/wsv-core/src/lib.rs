//! wsv core: everything except presentation. The CLI (`wsv-cli`) and the GUI
//! (`wsv-gui`) are thin layers over this crate.
//!
//! No async runtime: parallel work uses `std::thread::scope`.

pub mod catalog;
pub mod certs;
pub mod config;
pub mod error;
pub mod fsutil;
pub mod hosts;
pub mod install;
pub mod internal;
pub mod logs;
pub mod platform;
pub mod process;
pub mod secrets;
pub mod service;
pub mod settings;
pub mod site;
pub mod supervisor;
#[cfg(windows)]
pub mod uninstall;
pub mod update;
pub mod upstream;
pub mod version;
pub mod versions;

pub use config::Config;
pub use error::{Error, Result};
pub use service::{Outcome, OutcomeKind, Reporter, Service, ServiceKind, ServiceStatus, State};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
