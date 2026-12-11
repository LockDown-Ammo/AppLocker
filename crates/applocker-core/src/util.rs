use std::ffi::{c_void, OsString};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{CloseHandle, FALSE, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenElevation,
    TokenIntegrityLevel, TOKEN_ELEVATION, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Environment::GetCommandLineW;
use windows_sys::Win32::System::SystemInformation::{GetSystemDirectoryW, GetWindowsDirectoryW};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetExitCodeProcess, GetProcessTimes, OpenProcess,
    OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(s: &[u16]) -> String {
    String::from_utf16_lossy(s)
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Folder for the debug logs for each user
pub fn user_log_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let p = PathBuf::from(base).join("AppLocker");
    let _ = fs::create_dir_all(&p);
    p
}

pub fn log(msg: &str) {
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(user_log_dir().join("applocker-debug.log"))
    {
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let _ = writeln!(
            f,
            "[{} pid={}] {}",
            t,
            unsafe { GetCurrentProcessId() },
            msg
        );
    }
}

pub fn command_line() -> Vec<u16> {
    unsafe {
        let p = GetCommandLineW();
        let mut n = 0usize;
        while *p.add(n) != 0 {
            n += 1;
        }
        std::slice::from_raw_parts(p, n).to_vec()
    }
}

fn is_ws(c: u16) -> bool {
    c == b' ' as u16 || c == b'\t' as u16
}

pub fn trim_start(s: &[u16]) -> &[u16] {
    let mut i = 0;
    while i < s.len() && is_ws(s[i]) {
        i += 1;
    }
    &s[i..]
}

/// Gives extracted first token and reference to remaining
pub fn split_first_token(s: &[u16]) -> (Vec<u16>, &[u16]) {
    let q = b'"' as u16;
    let s = trim_start(s);
    if !s.is_empty() && s[0] == q {
        match s[1..].iter().position(|&c| c == q) {
            Some(p) => (s[1..1 + p].to_vec(), &s[p + 2..]),
            None => (s[1..].to_vec(), &s[s.len()..]),
        }
    } else {
        let p = s.iter().position(|&c| is_ws(c)).unwrap_or(s.len());
        (s[..p].to_vec(), &s[p..])
    }
}

fn add_exe(p: PathBuf) -> PathBuf {
    if p.extension().is_none() {
        let mut s = p.into_os_string();
        s.push(".exe");
        PathBuf::from(s)
    } else {
        p
    }
}

fn win_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    unsafe {
        let mut b = vec![0u16; 512];
        let n = GetSystemDirectoryW(b.as_mut_ptr(), 512) as usize;
        if n > 0 && n < 512 {
            v.push(PathBuf::from(OsString::from_wide(&b[..n])));
        }
        let n = GetWindowsDirectoryW(b.as_mut_ptr(), 512) as usize;
        if n > 0 && n < 512 {
            v.push(PathBuf::from(OsString::from_wide(&b[..n])));
        }
    }
    v
}

/// Mimics target resolution from callers perspective
pub fn resolve_target(tok: &[u16], caller_exe: Option<&str>) -> Option<PathBuf> {
    let name = OsString::from_wide(tok);
    let p = PathBuf::from(&name);
    let cwd = std::env::current_dir().ok();
    let has_sep = tok
        .iter()
        .any(|&c| c == b'\\' as u16 || c == b'/' as u16 || c == b':' as u16);

    if has_sep {
        let full = if p.is_absolute() { p } else { cwd?.join(p) };
        let full = add_exe(full);
        return if full.is_file() { Some(full) } else { None };
    }

    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(c) = caller_exe {
        if let Some(d) = Path::new(c).parent() {
            dirs.push(d.to_path_buf());
        }
    }
    if let Some(c) = cwd {
        dirs.push(c);
    }
    dirs.extend(win_dirs());
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    let file = add_exe(PathBuf::from(&name));
    for d in dirs {
        let cand = d.join(&file);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

pub fn parent_pid() -> Option<u32> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let me = GetCurrentProcessId();
        let mut e: PROCESSENTRY32W = zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut found = None;
        if Process32FirstW(snap, &mut e) != 0 {
            loop {
                if e.th32ProcessID == me {
                    found = Some(e.th32ParentProcessID);
                    break;
                }
                if Process32NextW(snap, &mut e) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
        found
    }
}

pub fn image_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        let ok = windows_sys::Win32::System::Threading::QueryFullProcessImageNameW(
            h,
            0,
            buf.as_mut_ptr(),
            &mut len,
        );
        CloseHandle(h);
        if ok == 0 {
            None
        } else {
            Some(from_wide(&buf[..len as usize]))
        }
    }
}

fn ft_to_u64(f: &FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// Creation time of an open process handle (handle needs to be safe)
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn process_ctime(h: HANDLE) -> Option<u64> {
    unsafe {
        let mut c: FILETIME = zeroed();
        let mut e: FILETIME = zeroed();
        let mut k: FILETIME = zeroed();
        let mut u: FILETIME = zeroed();
        if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) == 0 {
            None
        } else {
            Some(ft_to_u64(&c))
        }
    }
}

/// Matches recorded creation time along with normal process alive
pub fn process_alive(pid: u32, ctime: u64) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
        if h.is_null() {
            return false;
        }
        let ct = process_ctime(h);
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
        ok != 0 && code == 259 /* STILL_ACTIVE */ && ct == Some(ctime)
    }
}

pub fn is_elevated() -> bool {
    token_info().contains("elevated=true")
}

/// "elevated=<bool> integrity=0x<RID>" for the log (0x2000 medium, 0x3000 high, 0x4000 system).
pub fn token_info() -> String {
    unsafe {
        let mut tok: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
            return "token=unavailable".into();
        }
        let mut ret = 0u32;
        let mut el = TOKEN_ELEVATION { TokenIsElevated: 0 };
        GetTokenInformation(
            tok,
            TokenElevation,
            &mut el as *mut _ as *mut c_void,
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret,
        );
        let mut buf = vec![0u64; 32]; // u64 buffer keeps the struct cast aligned
        let mut integ = 0u32;
        if GetTokenInformation(
            tok,
            TokenIntegrityLevel,
            buf.as_mut_ptr() as *mut c_void,
            (buf.len() * 8) as u32,
            &mut ret,
        ) != 0
        {
            let l = &*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL);
            let sid = l.Label.Sid;
            let n = *GetSidSubAuthorityCount(sid);
            if n > 0 {
                integ = *GetSidSubAuthority(sid, (n - 1) as u32);
            }
        }
        CloseHandle(tok);
        format!(
            "elevated={} integrity={:#x}",
            el.TokenIsElevated != 0,
            integ
        )
    }
}

pub fn audit(event: &str) {
    let dir = crate::paths::secure_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("audit.log"))
    {
        let _ = writeln!(f, "{} {}", now_secs(), event);
    }
}

/// Creation time of a process by PID if exists
pub fn pid_ctime(pid: u32) -> Option<u64> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
        if h.is_null() {
            return None;
        }
        let c = process_ctime(h);
        CloseHandle(h);
        c
    }
}

/// Fetch PID by image file name
pub fn pids_named(name_lower: &str) -> Vec<u32> {
    let mut v = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return v;
        }
        let mut e: PROCESSENTRY32W = zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut e) != 0 {
            loop {
                let len = e
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(e.szExeFile.len());
                if String::from_utf16_lossy(&e.szExeFile[..len]).eq_ignore_ascii_case(name_lower) {
                    v.push(e.th32ProcessID);
                }
                if Process32NextW(snap, &mut e) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    v
}

/// Checks if a specefic process is running
pub fn app_running(path: &str, name_lower: &str) -> bool {
    pids_named(name_lower).into_iter().any(|pid| {
        image_path(pid)
            .map(|p| p.eq_ignore_ascii_case(path))
            .unwrap_or(false)
    })
}
