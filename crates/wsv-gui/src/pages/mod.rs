//! One module per screen.

mod logs;
mod overview;
mod service;
mod settings;
mod site;
mod sites;

pub use logs::logs;
pub use overview::overview;
pub use service::service;
pub use settings::settings;
pub use site::site;
pub use sites::new_site;
