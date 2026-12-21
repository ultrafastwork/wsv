//! One module per screen.

mod dashboard;
mod logs;
mod settings;
mod sites;
mod stack;

pub use dashboard::dashboard;
pub use logs::logs;
pub use settings::settings;
pub use sites::sites;
pub use stack::stack;
