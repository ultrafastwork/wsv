//! Shared by the `wsv` and `wsv-gui` build scripts (included with `#[path]`):
//! embeds the app icon (`assets/wsv.ico`, resource 1, which Explorer, the
//! Start menu, the taskbar and the window's title bar show) and the version
//! info (what Task Manager and the file's properties name it) into the
//! Windows executable. Does nothing for other targets.

use std::path::{Path, PathBuf};

/// `file`: the executable's file name ("wsv-gui.exe"); `description`: its
/// name in Task Manager ("wsv").
pub fn embed(file: &str, description: &str) {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let assets = manifest.join("../../assets");
    let ico = assets.join("wsv.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", ico.display());
    println!(
        "cargo:rerun-if-changed={}",
        assets.join("resources.rs").display()
    );
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let env = |key: &str| std::env::var(key).expect("set by cargo");
    let version = env("CARGO_PKG_VERSION");
    let numeric = format!(
        "{},{},{},0",
        env("CARGO_PKG_VERSION_MAJOR"),
        env("CARGO_PKG_VERSION_MINOR"),
        env("CARGO_PKG_VERSION_PATCH")
    );
    let name = file.trim_end_matches(".exe");
    let rc = format!(
        r#"#include <winver.h>

1 ICON "{ico}"

VS_VERSION_INFO VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEFLAGSMASK VS_FFI_FILEFLAGSMASK
FILEFLAGS 0
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_APP
FILESUBTYPE VFT2_UNKNOWN
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "{description}"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "{name}"
            VALUE "OriginalFilename", "{file}"
            VALUE "ProductName", "wsv"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#,
        ico = rc_path(&ico),
    );
    let out = PathBuf::from(env("OUT_DIR")).join("wsv.rc");
    std::fs::write(&out, rc).expect("write wsv.rc");
    embed_resource::compile(&out, embed_resource::NONE)
        .manifest_required()
        .expect("compile the Windows resources (needs the Windows SDK's rc.exe)");
}

/// An absolute path for an `.rc` string: backslashes doubled.
fn rc_path(path: &Path) -> String {
    std::path::absolute(path)
        .expect("absolute path")
        .display()
        .to_string()
        .replace('\\', "\\\\")
}
