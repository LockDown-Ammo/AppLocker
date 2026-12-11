// Talks to AppLockerBroker (on-demand SYSTEM service) over a named pipe.
// Before sending ANY password the client checks that the pipe server really is
// our installed AppLockerBroker.exe (stops a user process squatting the pipe name).
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::mem::{size_of, zeroed};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::ptr::null;
use std::time::Duration;

use applocker_core::{dlog, proto, util};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, StartServiceW,
    SC_STATUS_PROCESS_INFO, SERVICE_STATUS_PROCESS,
};

const SC_MANAGER_CONNECT: u32 = 0x0001;
const SERVICE_START: u32 = 0x0010;
const SERVICE_QUERY_STATUS: u32 = 0x0004;
const SERVICE_RUNNING: u32 = 4;
/// Must stay inside the broker's pipe DACL for normal users (0x120083):
/// FILE_READ_DATA | FILE_WRITE_DATA | FILE_READ_ATTRIBUTES | READ_CONTROL | SYNCHRONIZE.
/// (GENERIC_READ|GENERIC_WRITE would also ask for rights the DACL deliberately withholds.)
const PIPE_CLIENT_ACCESS: u32 = 0x0012_0083;

pub enum AuthResult {
    Ok,
    Bad(u64),
    Locked(u64),
    Error,
}

pub struct Session {
    f: File,
}

fn start_service() {
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return;
        }
        let name = util::wide(proto::SERVICE_NAME);
        let svc = OpenServiceW(scm, name.as_ptr(), SERVICE_START);
        if !svc.is_null() {
            StartServiceW(svc, 0, null());
            CloseServiceHandle(svc);
        }
        CloseServiceHandle(scm);
    }
}

/// PID of the running AppLockerBroker service according to the Service Control Manager.
/// Normal users may query this (service DACL grants QUERY_STATUS), unlike opening the process.
fn service_pid() -> Option<u32> {
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return None;
        }
        let name = util::wide(proto::SERVICE_NAME);
        let svc = OpenServiceW(scm, name.as_ptr(), SERVICE_QUERY_STATUS);
        let mut pid = None;
        if !svc.is_null() {
            let mut st: SERVICE_STATUS_PROCESS = zeroed();
            let mut needed = 0u32;
            let ok = QueryServiceStatusEx(
                svc,
                SC_STATUS_PROCESS_INFO,
                &mut st as *mut _ as *mut u8,
                size_of::<SERVICE_STATUS_PROCESS>() as u32,
                &mut needed,
            );
            if ok != 0 && st.dwCurrentState == SERVICE_RUNNING && st.dwProcessId != 0 {
                pid = Some(st.dwProcessId);
            }
            CloseServiceHandle(svc);
        }
        CloseServiceHandle(scm);
        pid
    }
}

/// The pipe server must be exactly the process the SCM says is our broker service.
/// A user-run squatter has a different PID, so no password is ever sent to it.
fn server_is_ours(f: &File) -> bool {
    let mut pid = 0u32;
    let ok = unsafe { GetNamedPipeServerProcessId(f.as_raw_handle() as HANDLE, &mut pid) };
    if ok == 0 {
        dlog!("GetNamedPipeServerProcessId failed");
        return false;
    }
    let sp = service_pid();
    dlog!("pipe server pid={} service pid={:?}", pid, sp);
    sp == Some(pid)
}

fn connect() -> Option<File> {
    for i in 0..40 {
        match OpenOptions::new()
            .access_mode(PIPE_CLIENT_ACCESS)
            .open(proto::PIPE_NAME)
        {
            Ok(f) => {
                let ours = server_is_ours(&f);
                dlog!("pipe connected after {} tries; server is ours: {}", i, ours);
                return if ours { Some(f) } else { None };
            }
            Err(e) => {
                dlog!("pipe open attempt {} failed: {}", i, e);
                if i % 10 == 0 {
                    start_service();
                }
                std::thread::sleep(Duration::from_millis(150));
            }
        }
    }
    None
}

fn read_line(f: &mut File) -> Option<String> {
    let mut out = Vec::new();
    let mut b = [0u8; 1];
    loop {
        if f.read(&mut b).ok()? == 0 {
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

fn exchange(f: &mut File, line: &str) -> Option<String> {
    let mut msg = line.to_string();
    msg.push('\n');
    f.write_all(msg.as_bytes()).ok()?;
    read_line(f)
}

impl Session {
    pub fn open() -> Option<Session> {
        connect().map(|f| Session { f })
    }

    pub fn auth(&mut self, name: &str, password: &str) -> AuthResult {
        let line = format!("AUTH\t{}\t{}", name, proto::hex_encode(password.as_bytes()));
        let reply = match exchange(&mut self.f, &line) {
            Some(r) => r,
            None => return AuthResult::Error,
        };
        parse_reply(&reply)
    }

    /// After a successful auth: ask the broker to take the IFEO entry off this app so it (and its
    /// helper processes) start natively while unlocked.
    pub fn unlock(&mut self, name: &str) -> bool {
        exchange(&mut self.f, &format!("OPEN\t{}", name)).as_deref() == Some("OK")
    }

    /// After the app was started: tell the broker which process, so it can watch for the last exit.
    pub fn run(&mut self, name: &str, pid: u32) -> bool {
        exchange(&mut self.f, &format!("RUN\t{}\t{}", name, pid)).as_deref() == Some("OK")
    }
}

fn parse_reply(reply: &str) -> AuthResult {
    let mut parts = reply.split('\t');
    match parts.next() {
        Some("OK") => AuthResult::Ok,
        Some("BAD") => AuthResult::Bad(parts.next().and_then(|x| x.parse().ok()).unwrap_or(5)),
        Some("LOCKED") => {
            AuthResult::Locked(parts.next().and_then(|x| x.parse().ok()).unwrap_or(30))
        }
        _ => AuthResult::Error,
    }
}
