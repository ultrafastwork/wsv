//! - The app icon and version info in `wsv-gui.exe` (see `assets/resources.rs`).
//! - The sidebar's logo (`assets/wsv-mark.png`) as a `data:` URI the app
//!   includes (`$OUT_DIR/wsv-mark.uri`), so it needs no file at run time.

#[path = "../../assets/resources.rs"]
mod resources;

use std::path::PathBuf;

fn main() {
    resources::embed("wsv-gui.exe", "wsv");

    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let mark = manifest.join("../../assets/wsv-mark.png");
    println!("cargo:rerun-if-changed={}", mark.display());
    let png = std::fs::read(&mark).expect("read assets/wsv-mark.png");
    let uri = format!("data:image/png;base64,{}", base64(&png));
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("set by cargo"));
    std::fs::write(out.join("wsv-mark.uri"), uri).expect("write wsv-mark.uri");
}

/// Standard base64 with padding.
fn base64(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}
