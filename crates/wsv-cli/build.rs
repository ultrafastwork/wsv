//! Windows only:
//! - The app icon and version info in `wsv.exe` (see `assets/resources.rs`;
//!   resources are data, so startup loads nothing more).
//! - Delay-load user32.dll (MSVC): crossterm (behind the prompts) imports a
//!   few of its functions, and loading user32 at startup (it pulls in gdi32
//!   and win32u) made every `wsv` command ~5 ms slower. Now it loads only
//!   when a prompt actually reads a key.

#[path = "../../assets/resources.rs"]
mod resources;

fn main() {
    resources::embed("wsv.exe", "wsv command line");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if windows && msvc {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:user32.dll");
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
    }
}
