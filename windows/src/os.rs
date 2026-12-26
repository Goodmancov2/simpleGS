//! What only Windows can do. On other systems these do as good as nothing, so that the app can be looked at there while it is made.
use std::path::{Path, PathBuf};

#[cfg(windows)]
mod here {
    use super::*;
    use windows::{Win32::{Foundation::*, Storage::FileSystem::*, System::{Com::*, Power::*, Registry::*}, UI::{Shell::*, WindowsAndMessaging::*}}, core::*};

    fn wide(p: impl AsRef<std::ffi::OsStr>) -> HSTRING { HSTRING::from(p.as_ref()) }
    pub fn open(what: &str) { unsafe { ShellExecuteW(None, w!("open"), &wide(what), None, None, SW_SHOWNORMAL); } }
    pub fn show(p: &Path) { use std::os::windows::process::CommandExt; let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", p.display())).spawn(); }
    pub fn room(p: &Path) -> Option<u64> { let mut n = 0; unsafe { GetDiskFreeSpaceExW(&wide(p), Some(&mut n), None, None) }.ok()?; Some(n) }
    /// Not sleeping lasts as long as the thread that asked for it, or until it says so.
    pub fn stay_awake(on: bool) { unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }); } }
    pub fn date(t: std::time::SystemTime) -> String {
        let n = t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64 / 100) + 116_444_736_000_000_000;
        let f = FILETIME { dwLowDateTime: n as u32, dwHighDateTime: (n >> 32) as u32 };
        let (mut l, mut s) = (FILETIME::default(), SYSTEMTIME::default());
        unsafe { let _ = FileTimeToLocalFileTime(&f, &mut l); let _ = windows::Win32::System::Time::FileTimeToSystemTime(&l, &mut s); }
        super::day(s.wYear as i64, s.wMonth as usize, s.wDay as u32)
    }

    pub fn read(key: &str, name: &str) -> Option<String> {
        let mut b = [0u16; 2048];
        let mut n = std::mem::size_of_val(&b) as u32;
        unsafe { RegGetValueW(HKEY_CURRENT_USER, &wide(key), &wide(name), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)) }.ok().ok()?;
        Some(String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]))
    }
    pub fn write(key: &str, name: &str, v: &str) -> bool { let w: Vec<u16> = v.encode_utf16().chain([0]).collect(); unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &wide(key), &wide(name), REG_SZ.0, Some(w.as_ptr().cast()), w.len() as u32 * 2) }.is_ok() }
    pub fn write_number(key: &str, name: &str, v: u32) { unsafe { let _ = RegSetKeyValueW(HKEY_CURRENT_USER, &wide(key), &wide(name), REG_DWORD.0, Some((&raw const v).cast()), 4); } }
    pub fn forget(key: &str) { unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &wide(key)); } }
    pub fn forget_value(key: &str, name: &str) { unsafe { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &wide(key), &wide(name)); } }
    /// Lets Explorer know that a kind of file has a new app.
    pub fn kinds_changed() { unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) } }

    pub fn shortcut(at: &Path, to: &Path) -> std::result::Result<(), String> {
        let make = || -> Result<()> { unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            l.SetPath(&wide(to))?;
            if let Some(d) = to.parent() { l.SetWorkingDirectory(&wide(d))?; }
            l.cast::<IPersistFile>()?.Save(&wide(at), true)
        } };
        make().map_err(|e| e.message().to_string())
    }
    pub fn programs() -> PathBuf { PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Microsoft\\Windows\\Start Menu\\Programs") }
}

#[cfg(not(windows))]
mod here {
    use super::*;
    pub fn open(what: &str) { let _ = std::process::Command::new("/usr/bin/open").arg(what).spawn(); }
    pub fn show(p: &Path) { let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(p).spawn(); }
    pub fn room(_: &Path) -> Option<u64> { None }
    pub fn stay_awake(_: bool) {}
    pub fn date(t: std::time::SystemTime) -> String {
        let z = t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64 / 86400) + 719_468;
        let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        super::day(yoe + era * 400 + (m <= 2) as i64, m as usize, (doy - (153 * mp + 2) / 5 + 1) as u32)
    }
    pub fn read(_: &str, _: &str) -> Option<String> { None }
    pub fn write(_: &str, _: &str, _: &str) -> bool { false }
    pub fn write_number(_: &str, _: &str, _: u32) {}
    pub fn forget(_: &str) {}
    pub fn forget_value(_: &str, _: &str) {}
    pub fn kinds_changed() {}
    pub fn shortcut(_: &Path, _: &Path) -> Result<(), String> { Err("Only on Windows".into()) }
    pub fn programs() -> PathBuf { PathBuf::new() }
}
pub use here::*;

fn day(y: i64, m: usize, d: u32) -> String { format!("{d} {} {y}", ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sept", "Oct", "Nov", "Dec"][m.clamp(1, 12) - 1]) }

/// The window as the owner of a dialog that runs on another thread.
pub struct Owner(pub std::sync::Arc<winit::window::Window>);
impl winit::raw_window_handle::HasWindowHandle for Owner {
    fn window_handle(&self) -> Result<winit::raw_window_handle::WindowHandle<'_>, winit::raw_window_handle::HandleError> {
        #[cfg(windows)]
        { use winit::platform::windows::WindowExtWindows; unsafe { self.0.window_handle_any_thread() } }
        #[cfg(not(windows))]
        self.0.window_handle()
    }
}
impl winit::raw_window_handle::HasDisplayHandle for Owner { fn display_handle(&self) -> Result<winit::raw_window_handle::DisplayHandle<'_>, winit::raw_window_handle::HandleError> { self.0.display_handle() } }
