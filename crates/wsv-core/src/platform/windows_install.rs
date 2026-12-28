//! What installing wsv leaves in Windows outside its folder: the user's
//! `PATH` entry, the Start Menu shortcut and the "Installed apps" entry
//! (all per user, no administrator rights), plus what removing a running
//! program takes.
//!
//! Tests and sandboxes point these elsewhere: `WSV_REGISTRY_ROOT` is a key
//! under `HKEY_CURRENT_USER` used in its place, `WSV_START_MENU` a folder
//! used instead of the user's Start Menu. The scripts honor both too.

use super::windows::{from_wide_buf, hide_window, system_fn, wide};
use std::ffi::{OsStr, c_void};
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HANDLE, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Console::GetConsoleProcessList;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_DWORD, REG_EXPAND_SZ, REG_SZ, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ,
    RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject,
};

const REGISTRY_ROOT_ENV: &str = "WSV_REGISTRY_ROOT";
const START_MENU_ENV: &str = "WSV_START_MENU";
const APP_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\wsv";

/// The per-user folder `scripts/install.ps1` installs into.
pub fn default_install_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Programs").join("wsv"))
}

// ---------------------------------------------------------------------------
// Registry (the current user's)

fn key(sub: &str) -> Vec<u16> {
    let path = match std::env::var(REGISTRY_ROOT_ENV) {
        Ok(root) if !root.trim().is_empty() => format!("{}\\{sub}", root.trim_matches('\\')),
        _ => sub.to_owned(),
    };
    wide(OsStr::new(&path))
}

fn check(code: u32) -> io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

/// A text value as stored (`%NAME%` not expanded), and its type.
fn get_text(sub: &str, name: &str) -> io::Result<Option<(String, u32)>> {
    let (sub, name) = (key(sub), wide(OsStr::new(name)));
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let (mut kind, mut bytes) = (0u32, 0u32);
    let mut read = |data: *mut c_void, bytes: &mut u32| {
        // SAFETY: NUL-terminated names; `data` is null or `bytes` long.
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                sub.as_ptr(),
                name.as_ptr(),
                flags,
                &mut kind,
                data,
                bytes,
            )
        }
    };
    match read(null_mut(), &mut bytes) {
        ERROR_FILE_NOT_FOUND => return Ok(None),
        code => check(code)?,
    }
    let mut buf = vec![0u16; (bytes as usize).div_ceil(2) + 1];
    bytes = (buf.len() * 2) as u32;
    check(read(buf.as_mut_ptr().cast(), &mut bytes))?;
    Ok(Some((from_wide_buf(&buf), kind)))
}

fn set_value(sub: &str, name: &str, kind: u32, data: &[u8]) -> io::Result<()> {
    let (sub, name) = (key(sub), wide(OsStr::new(name)));
    // SAFETY: NUL-terminated names and `data.len()` readable bytes.
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            name.as_ptr(),
            kind,
            data.as_ptr().cast(),
            data.len() as u32,
        )
    })
}

fn set_text(sub: &str, name: &str, kind: u32, text: &str) -> io::Result<()> {
    let bytes: Vec<u8> = wide(OsStr::new(text))
        .iter()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    set_value(sub, name, kind, &bytes)
}

// ---------------------------------------------------------------------------
// PATH

/// `%NAME%` replaced by the environment's value (unknown names stay).
fn expand(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after
            .find('%')
            .and_then(|end| Some((std::env::var(&after[..end]).ok()?, end)))
        {
            Some((value, end)) => {
                out.push_str(&value);
                rest = &after[end + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out + rest
}

fn is_entry(entry: &str, dir: &Path) -> bool {
    let entry = expand(entry.trim().trim_matches('"'));
    Path::new(&entry).is_absolute()
        && crate::process::normalize_path(Path::new(&entry)) == crate::process::normalize_path(dir)
}

/// `path` without its entries for `dir`; `None` if it has none. The other
/// entries stay exactly as they are.
fn without_entry(path: &str, dir: &Path) -> Option<String> {
    let kept: Vec<&str> = path.split(';').filter(|e| !is_entry(e, dir)).collect();
    (kept.len() < path.split(';').count()).then(|| kept.join(";"))
}

/// Whether the user's `PATH` names `dir`.
pub fn user_path_has(dir: &Path) -> bool {
    get_text("Environment", "Path")
        .ok()
        .flatten()
        .is_some_and(|(p, _)| without_entry(&p, dir).is_some())
}

/// Takes `dir` out of the user's `PATH`. `false` if it wasn't in it.
pub fn user_path_remove(dir: &Path) -> io::Result<bool> {
    let Some((path, kind)) = get_text("Environment", "Path")? else {
        return Ok(false);
    };
    let Some(next) = without_entry(&path, dir) else {
        return Ok(false);
    };
    let kind = if kind == REG_EXPAND_SZ {
        REG_EXPAND_SZ
    } else {
        REG_SZ
    };
    set_text("Environment", "Path", kind, &next)?;
    announce_environment();
    Ok(true)
}

/// Tells running programs (Explorer) that the environment changed, so new
/// terminals get it.
fn announce_environment() {
    type SendMessageTimeoutWFn =
        unsafe extern "system" fn(*mut c_void, u32, usize, isize, u32, u32, *mut usize) -> isize;
    const HWND_BROADCAST: *mut c_void = 0xffff as *mut c_void;
    const WM_SETTINGCHANGE: u32 = 0x001a;
    const SMTO_ABORTIFHUNG: u32 = 0x0002;
    // SAFETY: the signature of SendMessageTimeoutW.
    let send: Option<SendMessageTimeoutWFn> =
        unsafe { system_fn("user32.dll", c"SendMessageTimeoutW") };
    if let Some(send) = send {
        let what = wide(OsStr::new("Environment"));
        // SAFETY: the text outlives the call, which waits for the replies.
        unsafe {
            send(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                what.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                1000,
                null_mut(),
            )
        };
    }
}

// ---------------------------------------------------------------------------
// Start Menu

fn start_menu() -> Option<PathBuf> {
    match std::env::var_os(START_MENU_ENV) {
        Some(d) if !d.is_empty() => Some(PathBuf::from(d)),
        _ => std::env::var_os("APPDATA").map(|d| {
            PathBuf::from(d)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
        }),
    }
}

/// The Start Menu shortcut `wsv.lnk`, if it starts the wsv in `dir` (it
/// may belong to another copy).
pub fn start_menu_shortcut(dir: &Path) -> Option<PathBuf> {
    let lnk = start_menu()?.join("wsv.lnk");
    let data = std::fs::read(&lnk).ok()?;
    shortcut_names(&data, dir).then_some(lnk)
}

/// Whether a shortcut file holds `dir`'s path followed by a separator or
/// the end of the text (its target and working folder are in it as UTF-16).
fn shortcut_names(data: &[u8], dir: &Path) -> bool {
    let dir = dir.to_string_lossy().replace('/', "\\").to_lowercase();
    let dir = dir.trim_end_matches('\\');
    // UTF-16 text may start at an even or an odd offset.
    [0, 1].iter().any(|&start| {
        let units: Vec<u16> = data
            .get(start..)
            .unwrap_or_default()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let text = String::from_utf16_lossy(&units).to_lowercase();
        text.match_indices(dir).any(|(i, _)| {
            !matches!(text[i + dir.len()..].chars().next(),
                Some(c) if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '))
        })
    })
}

// ---------------------------------------------------------------------------
// Installed apps

/// Where the wsv listed in "Installed apps" lives, if one is.
pub fn installed_app() -> Option<PathBuf> {
    get_text(APP_KEY, "InstallLocation")
        .ok()
        .flatten()
        .map(|(p, _)| PathBuf::from(p))
}

/// Lists the wsv in `dir` in "Installed apps" (or corrects its entry).
/// Keep the values the same as `scripts/install.ps1` writes.
pub fn write_installed_app(dir: &Path, version: &str) -> io::Result<()> {
    let dir_text = dir.to_string_lossy().replace('/', "\\");
    let cli = format!("{dir_text}\\wsv.exe");
    let size: u64 = std::fs::read_dir(dir)?
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(std::fs::Metadata::is_file)
        .map(|m| m.len())
        .sum();
    for (name, value) in [
        ("DisplayName", "wsv"),
        ("DisplayVersion", version),
        ("Publisher", "Ultrafast Work"),
        ("DisplayIcon", &format!("{dir_text}\\wsv-gui.exe,0")),
        ("InstallLocation", &dir_text),
        ("UninstallString", &format!("\"{cli}\" uninstall")),
        (
            "QuietUninstallString",
            &format!("\"{cli}\" uninstall --yes --quiet"),
        ),
        ("URLInfoAbout", "https://wsv.ultrafast.work"),
    ] {
        set_text(APP_KEY, name, REG_SZ, value)?;
    }
    let kib = u32::try_from(size / 1024).unwrap_or(u32::MAX);
    for (name, value) in [("NoModify", 1), ("NoRepair", 1), ("EstimatedSize", kib)] {
        set_value(APP_KEY, name, REG_DWORD, &u32::to_le_bytes(value))?;
    }
    Ok(())
}

/// Takes wsv out of "Installed apps".
pub fn remove_installed_app() -> io::Result<()> {
    let sub = key(APP_KEY);
    // SAFETY: a NUL-terminated key name.
    match unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, sub.as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        code => check(code),
    }
}

// ---------------------------------------------------------------------------
// Running programs

/// How the uninstaller asks the desktop app in one folder to quit: a named
/// event the app looks at ([`QuitSignal::requested`]).
pub struct QuitSignal(HANDLE);

// SAFETY: an event handle may be used from any thread.
unsafe impl Send for QuitSignal {}
// SAFETY: as above; waiting on it changes nothing in this process.
unsafe impl Sync for QuitSignal {}

fn quit_event(dir: &Path) -> Vec<u16> {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(crate::process::normalize_path(dir).as_bytes());
    let name = format!("Local\\wsv-gui-quit-{}", crate::install::hex(&digest[..8]));
    wide(OsStr::new(&name))
}

impl QuitSignal {
    /// The signal of the app running from `dir`.
    pub fn new(dir: &Path) -> Option<Self> {
        let name = quit_event(dir);
        // SAFETY: a NUL-terminated name; null means failure.
        let h = unsafe { CreateEventW(null(), 1, 0, name.as_ptr()) };
        (!h.is_null()).then_some(Self(h))
    }

    /// Someone asked the app to quit.
    pub fn requested(&self) -> bool {
        // SAFETY: a valid event handle; a zero timeout only polls.
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for QuitSignal {
    fn drop(&mut self) {
        // SAFETY: we own this handle and close it exactly once.
        unsafe { CloseHandle(self.0) };
    }
}

/// Asks the app running from `dir` to quit. `false` if it doesn't listen
/// (an older version).
pub fn ask_to_quit(dir: &Path) -> bool {
    let name = quit_event(dir);
    // SAFETY: a NUL-terminated name; the handle is closed below.
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if h.is_null() {
            return false;
        }
        let ok = SetEvent(h) != 0;
        CloseHandle(h);
        ok
    }
}

/// Deletes `file` once this process has exited (a running program can't
/// delete itself): a hidden `cmd` tries for about a minute.
pub fn delete_after_exit(file: &Path) -> io::Result<()> {
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let cmd = PathBuf::from(system).join("System32").join("cmd.exe");
    // The path goes in through the environment, so cmd can't misread it.
    hide_window(
        Command::new(cmd)
            .raw_arg(
                "/d /v:on /c \"for /l %i in (1,1,60) do @if exist \"!WSV_DELETE!\" \
                 (del /f /q \"!WSV_DELETE!\" 2>nul & if exist \"!WSV_DELETE!\" ping -n 2 127.0.0.1 >nul)\"",
            )
            .env("WSV_DELETE", file)
            .current_dir(std::env::temp_dir())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    )
    .spawn()
    .map(|_| ())
}

/// Whether this program's console window was opened for it alone (started
/// from Windows' Settings), so it closes with the program.
pub fn own_console() -> bool {
    let mut pids = [0u32; 2];
    // SAFETY: a buffer of two entries, as stated.
    unsafe { GetConsoleProcessList(pids.as_mut_ptr(), 2) == 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_entries() {
        let dir = Path::new(r"C:\Users\me\AppData\Local\Programs\wsv");
        let path = r"%USERPROFILE%\bin;c:\users\me\appdata\local\programs\WSV\;C:\x;;C:\Users\me\AppData\Local\Programs\wsv2";
        assert_eq!(
            without_entry(path, dir).as_deref(),
            Some(r"%USERPROFILE%\bin;C:\x;;C:\Users\me\AppData\Local\Programs\wsv2")
        );
        assert_eq!(without_entry(r"C:\x;C:\y", dir), None);
        assert_eq!(without_entry("", dir), None);
        assert_eq!(
            without_entry(&dir.to_string_lossy(), dir).as_deref(),
            Some("")
        );
        // An entry through a variable.
        let root = std::env::var("SystemRoot").unwrap();
        assert_eq!(
            without_entry(r"%SystemRoot%\wsv;D:\a", &Path::new(&root).join("wsv")).as_deref(),
            Some(r"D:\a")
        );
        assert_eq!(expand("50% of %NO_SUCH_VAR_X%"), "50% of %NO_SUCH_VAR_X%");
    }

    #[test]
    fn shortcuts_name_their_folder() {
        let lnk = |target: &str, odd: bool| {
            let mut data = vec![0x4c, 0, 0, 0];
            if odd {
                data.push(7);
            }
            data.extend(target.encode_utf16().flat_map(u16::to_le_bytes));
            data.extend([0, 0]);
            data
        };
        let dir = Path::new("C:/apps/wsv");
        for odd in [false, true] {
            assert!(shortcut_names(&lnk(r"C:\Apps\wsv\wsv-gui.exe", odd), dir));
            assert!(shortcut_names(&lnk(r"C:\Apps\wsv", odd), dir));
            assert!(!shortcut_names(
                &lnk(r"C:\Apps\wsv-old\wsv-gui.exe", odd),
                dir
            ));
        }
        assert!(!shortcut_names(&[], dir));
    }

    #[test]
    fn quit_signal() {
        let dir = std::env::temp_dir().join(format!("wsv-quit-{}", std::process::id()));
        assert!(!ask_to_quit(&dir));
        let signal = QuitSignal::new(&dir).unwrap();
        assert!(!signal.requested());
        assert!(ask_to_quit(&dir));
        assert!(signal.requested());
    }

    #[test]
    fn deletes_a_file_later() {
        let file = std::env::temp_dir().join(format!("wsv & del (%TEMP%) {}", std::process::id()));
        std::fs::write(&file, "x").unwrap();
        delete_after_exit(&file).unwrap();
        assert!(crate::process::wait_until(
            std::time::Duration::from_secs(20),
            std::time::Duration::from_millis(50),
            || !file.exists()
        ));
    }
}
