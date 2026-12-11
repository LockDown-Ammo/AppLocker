#![windows_subsystem = "windows"]

use std::collections::BTreeMap;
use std::ffi::{c_void, OsString};
use std::mem::size_of;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex, MutexGuard};
use std::time::Duration;

use applocker_core::store::{self, Rules, Secrets};
use applocker_core::{dlog, names, paths, proto, util};
use applocker_ifeo as ifeo;
use windows_service::define_windows_service;
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::service_dispatcher;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{
    FlushFileBuffers, ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};

#[derive(Clone)]
struct OpenApp {
    path: Option<String>, // full exe path, learned from the RUN message
    since: u64,           // when it was unlocked
}

struct State {
    open: BTreeMap<String, OpenApp>, // apps whose IFEO entry is currently removed
}

static STATE: Mutex<State> = Mutex::new(State {
    open: BTreeMap::new(),
});
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static LAST: AtomicU64 = AtomicU64::new(0);

const MAX_CLIENTS: usize = 32;
const IDLE_SECS: u64 = 45;
const MAX_AUTH_PER_CONN: u32 = 5;
const RUN_GRACE_SECS: u64 = 30; // Relock timer if launch fails
const ERROR_PIPE_CONNECTED: u32 = 535;

define_windows_service!(ffi_service_main, service_main);

fn main() {
    let _ = service_dispatcher::start(proto::SERVICE_NAME, ffi_service_main);
}

fn service_main(_args: Vec<OsString>) {
    let _ = run_service();
}

fn touch() {
    LAST.store(util::now_secs(), Ordering::SeqCst);
}

fn lock() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn status(state: ServiceState, accept: ServiceControlAccept) -> ServiceStatus {
    ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted: accept,
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    }
}

// Tracking unlocked apps

fn gate_value() -> String {
    ifeo::gate_value(&paths::gate_exe())
}

fn persist(g: &State) {
    let list: Vec<(String, String)> = g
        .open
        .iter()
        .map(|(n, a)| (n.clone(), a.path.clone().unwrap_or_default()))
        .collect();
    let _ = store::open_save(&list);
}

fn relock_app(name: &str) -> bool {
    let still_locked = Rules::load()
        .map(|r| r.find(name).is_some())
        .unwrap_or(false);
    if !still_locked {
        util::audit(&format!("Relock skipped (rule removed) app={}", name));
        return true;
    }
    let ok = ifeo::set_entry(&gate_value(), name, true);
    util::audit(&format!("Relock app={} ok={}", name, ok));
    ok
}

fn relock_all() {
    let mut g = lock();
    let names_v: Vec<String> = g.open.keys().cloned().collect();
    for n in names_v {
        if relock_app(&n) {
            g.open.remove(&n);
        }
    }
    persist(&g);
}

/// Monitor for relock
/// If never opened => we relock after the grace period
/// If had opened but all windows currently closed => we relock
fn monitor() {
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let mut g = lock();
        if g.open.is_empty() {
            continue;
        }
        let now = util::now_secs();
        let snapshot: Vec<(String, OpenApp)> =
            g.open.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let mut changed = false;
        for (name, app) in snapshot {
            let done = match &app.path {
                Some(p) => !util::app_running(p, &name),
                None => now.saturating_sub(app.since) > RUN_GRACE_SECS,
            };
            if done && relock_app(&name) {
                g.open.remove(&name);
                changed = true;
            }
        }
        if changed {
            persist(&g);
            touch();
        }
    }
}

fn run_service() -> windows_service::Result<()> {
    let (tx, rx) = mpsc::channel::<()>();
    let handler = move |ctrl| match ctrl {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            let _ = tx.send(());
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let h = service_control_handler::register(proto::SERVICE_NAME, handler)?;
    touch();

    // Ensure monitoring apps to relock even after crash/restart
    {
        let mut g = lock();
        for (n, p) in store::open_load() {
            g.open.insert(
                n,
                OpenApp {
                    path: if p.is_empty() { None } else { Some(p) },
                    since: util::now_secs(),
                },
            );
        }
    }
    std::thread::spawn(monitor);
    std::thread::spawn(serve);
    h.set_service_status(status(
        ServiceState::Running,
        ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
    ))?;

    loop {
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(_) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let idle = util::now_secs().saturating_sub(LAST.load(Ordering::SeqCst));
                let nothing_open = lock().open.is_empty();
                if ACTIVE.load(Ordering::SeqCst) == 0 && idle > IDLE_SECS && nothing_open {
                    dlog!("idle; stopping");
                    break;
                }
            }
        }
    }
    relock_all(); // Ensures if service stopped => All apps are locked
    h.set_service_status(status(ServiceState::Stopped, ServiceControlAccept::empty()))?;
    Ok(())
}

// Pipe Server

/// Pipe DACL: Authenticated Users (SYSTEM/admin) may only read/write
/// Mask 0x120083 doesnt have create-instance right, so users cannot add pipe instances
fn serve() {
    let sddl = util::wide("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x120083;;;AU)");
    let name = util::wide(proto::PIPE_NAME);
    let mut sd: *mut c_void = null_mut();
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    };
    if ok == 0 {
        util::audit("Broker: could not build pipe security descriptor");
        std::process::exit(1);
    }
    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd,
        bInheritHandle: 0,
    };

    let mut first = true;
    loop {
        let mut open_mode = PIPE_ACCESS_DUPLEX;
        if first {
            open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE; // Ensure failure if name is taken
        }
        let h = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                open_mode,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                4096,
                4096,
                0,
                &sa,
            )
        };
        if h == INVALID_HANDLE_VALUE {
            if first {
                util::audit("Broker: Pipe name already in use (possible squatting)");
                std::process::exit(1);
            }
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        first = false;
        let connected = unsafe {
            ConnectNamedPipe(h, null_mut()) != 0 || GetLastError() == ERROR_PIPE_CONNECTED
        };
        if !connected {
            unsafe { CloseHandle(h) };
            continue;
        }
        if ACTIVE.load(Ordering::SeqCst) >= MAX_CLIENTS {
            unsafe {
                DisconnectNamedPipe(h);
                CloseHandle(h);
            }
            continue;
        }
        ACTIVE.fetch_add(1, Ordering::SeqCst);
        touch();
        let hv = h as usize;
        std::thread::spawn(move || {
            handle_client(hv as HANDLE);
            ACTIVE.fetch_sub(1, Ordering::SeqCst);
            touch();
        });
    }
}

fn read_line(h: HANDLE) -> Option<String> {
    let mut out = Vec::new();
    let mut b = [0u8; 1];
    loop {
        let mut n = 0u32;
        let ok = unsafe { ReadFile(h, b.as_mut_ptr() as *mut _, 1, &mut n, null_mut()) };
        if ok == 0 || n == 0 {
            return None;
        }
        if b[0] == b'\n' {
            break;
        }
        out.push(b[0]);
        if out.len() > proto::MAX_LINE {
            return None;
        }
    }
    String::from_utf8(out).ok()
}

fn write_line(h: HANDLE, s: &str) -> bool {
    let mut m = s.as_bytes().to_vec();
    m.push(b'\n');
    let mut n = 0u32;
    unsafe {
        let ok = WriteFile(h, m.as_ptr(), m.len() as u32, &mut n, null_mut());
        FlushFileBuffers(h);
        ok != 0
    }
}

fn handle_client(h: HANDLE) {
    let mut authed: Option<String> = None;
    let mut attempts = 0u32;
    while let Some(line) = read_line(h) {
        touch();
        let parts: Vec<&str> = line.split('\t').collect();
        let reply = match parts.as_slice() {
            ["AUTH", name, pw] => {
                attempts += 1;
                if attempts > MAX_AUTH_PER_CONN {
                    "ERR".to_string()
                } else {
                    do_auth(name, pw, &mut authed)
                }
            }
            ["OPEN", name] => do_open(name, authed.as_deref()),
            ["RUN", name, pid] => do_run(name, pid, authed.as_deref()),
            _ => "ERR".to_string(),
        };
        if !write_line(h, &reply) {
            break;
        }
    }
    unsafe {
        DisconnectNamedPipe(h);
        CloseHandle(h);
    }
}

// Message Handlers

fn do_auth(name: &str, pw_hex: &str, authed: &mut Option<String>) -> String {
    let _g = lock(); // Serialize password checks and Argon2 memory
    let name = match names::validate_name(name) {
        Ok(n) => n,
        Err(_) => return "ERR".into(),
    };
    let secrets = match Secrets::load() {
        Some(s) => s,
        None => return "ERR".into(),
    };
    let hash = match secrets.hash_for(&name) {
        Some(h) => h.clone(),
        None => return "ERR".into(), // No password set
    };

    let (count, last) = store::fails_get(&name);
    let remaining =
        store::backoff_secs(count).saturating_sub(util::now_secs().saturating_sub(last));
    if remaining > 0 {
        return format!("LOCKED\t{}", remaining);
    }

    let pw = match proto::hex_decode(pw_hex) {
        Some(b) => String::from_utf8_lossy(&b).to_string(),
        None => return "ERR".into(),
    };
    if store::verify_password(&pw, &hash) {
        store::fails_set(&name, 0, 0);
        util::audit(&format!("auth_ok app={}", name));
        *authed = Some(name);
        "OK".into()
    } else {
        let c = count + 1;
        store::fails_set(&name, c, util::now_secs());
        util::audit(&format!("auth_fail app={} count={}", name, c));
        format!("BAD\t{}", store::backoff_secs(c))
    }
}

/// Unlock only after AUTH ok for the same app and only for apps that have a rule.
/// Removes the IFEO entry (both registry views) and marks the app unlocked.
fn do_open(name: &str, authed: Option<&str>) -> String {
    let mut g = lock();
    let name = match names::validate_name(name) {
        Ok(n) => n,
        Err(_) => return "ERR".into(),
    };
    if authed != Some(name.as_str()) {
        return "ERR".into();
    }
    let has_rule = Rules::load()
        .map(|r| r.find(&name).is_some())
        .unwrap_or(false);
    if !has_rule {
        return "ERR".into();
    }
    if !ifeo::set_entry(&gate_value(), &name, false) {
        util::audit(&format!("Open failed (ifeo) app={}", name));
        return "ERR".into();
    }
    util::audit(&format!("Open app={}", name));
    g.open.entry(name).or_insert(OpenApp {
        path: None,
        since: util::now_secs(),
    });
    persist(&g);
    "OK".into()
}

/// Run app using path from old pid (cause we dont trust client)
/// Also start watching it till process ended
fn do_run(name: &str, pid_s: &str, authed: Option<&str>) -> String {
    let mut g = lock();
    let name = match names::validate_name(name) {
        Ok(n) => n,
        Err(_) => return "ERR".into(),
    };
    if authed != Some(name.as_str()) || !g.open.contains_key(&name) {
        return "ERR".into();
    }
    let pid: u32 = match pid_s.parse() {
        Ok(p) => p,
        Err(_) => return "ERR".into(),
    };
    let img = match util::image_path(pid) {
        Some(p) => p,
        None => return "ERR".into(),
    };
    let file_ok = Path::new(&img)
        .file_name()
        .map(|f| f.to_string_lossy().to_lowercase() == name)
        .unwrap_or(false);
    if !file_ok {
        return "ERR".into();
    }
    if let Some(app) = g.open.get_mut(&name) {
        app.path = Some(img);
    }
    persist(&g);
    "OK".into()
}
