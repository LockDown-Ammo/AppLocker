// AppLockerGate: runs (unelevated, short-lived) whenever Windows launches a locked exe.
//   Windows starts:  "AppLockerGate.exe" <original command line>
//
// Unlock model (fixes Chromium/Electron apps whose helper processes were being re-launched
// by the gate without their inherited handles):
//   password OK -> broker removes this app's IFEO entry -> gate starts the app with a PLAIN
//   CreateProcess -> helpers/new windows start natively -> broker restores IFEO after the
//   last process of the app exits.
// The debug-launch trick (skips IFEO for one process, then detaches) is only used for
// pass-through cases where IFEO must stay in place.
// Release builds write no logs and show only generic messages.
#![windows_subsystem = "windows"]

mod broker_client;

use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null;
use std::time::Duration;

use applocker_core::store::{self, Rules};
use applocker_core::util::{self, from_wide};
use applocker_core::{dlog, ui};
use broker_client::{AuthResult, Session};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Diagnostics::Debug::{
    ContinueDebugEvent, DebugActiveProcessStop, DebugSetProcessKillOnExit, WaitForDebugEvent,
    CREATE_PROCESS_DEBUG_EVENT, DEBUG_EVENT, EXCEPTION_DEBUG_EVENT, EXIT_PROCESS_DEBUG_EVENT,
    LOAD_DLL_DEBUG_EVENT,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, GetCurrentProcessId, GetExitCodeProcess, IsWow64Process, WaitForSingleObject,
    DEBUG_ONLY_THIS_PROCESS, INFINITE, PROCESS_INFORMATION, STARTUPINFOW,
};

const DBG_CONTINUE: u32 = 0x0001_0002;
const DBG_EXCEPTION_NOT_HANDLED: u32 = 0x8001_0001;
const STATUS_BREAKPOINT: u32 = 0x8000_0003;
const STATUS_WX86_BREAKPOINT: u32 = 0x4000_001F;

/// An app counts as unlocked only while a process from its recorded path is really running.
/// (A stale open.dat entry after a crash must never let a launch skip the password.)
fn unlocked_now(name: &str) -> bool {
    store::open_load()
        .iter()
        .any(|(n, p)| n == name && !p.is_empty() && util::app_running(p, n))
}

fn wide_path(p: &Path) -> Vec<u16> {
    let mut v: Vec<u16> = p.as_os_str().encode_wide().collect();
    v.push(0);
    v
}

/// Pass-through launch: start the target as a debuggee (this skips the IFEO redirect for this one
/// process), detach at the loader breakpoint, optionally wait. IFEO stays in place.
fn launch_debug(target: &Path, cmdline_rest: &[u16], wait: bool) -> i32 {
    unsafe {
        let app = wide_path(target);
        let mut cl = cmdline_rest.to_vec();
        cl.push(0);

        let mut si: STARTUPINFOW = zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = zeroed();

        // bInheritHandles = TRUE: forward any handles the caller passed to us.
        let ok = CreateProcessW(
            app.as_ptr(),
            cl.as_mut_ptr(),
            null(),
            null(),
            1,
            DEBUG_ONLY_THIS_PROCESS,
            null(),
            null(),
            &si,
            &mut pi,
        );
        if ok == 0 {
            dlog!("debug CreateProcessW failed");
            return 4;
        }
        dlog!("debug launch pid={}", pi.dwProcessId);

        DebugSetProcessKillOnExit(0);

        let mut wow: i32 = 0;
        IsWow64Process(pi.hProcess, &mut wow);
        let need = if wow != 0 {
            STATUS_WX86_BREAKPOINT
        } else {
            STATUS_BREAKPOINT
        };
        dlog!("wow64={} waiting for {:#x}", wow != 0, need);

        let mut rc = 0;
        let mut detached = false;
        loop {
            let mut ev: DEBUG_EVENT = zeroed();
            if WaitForDebugEvent(&mut ev, 10_000) == 0 {
                dlog!("WaitForDebugEvent timeout/failed; detaching anyway");
                DebugActiveProcessStop(pi.dwProcessId);
                rc = 5;
                break;
            }
            let mut status = DBG_CONTINUE;
            let mut done = false;
            match ev.dwDebugEventCode {
                CREATE_PROCESS_DEBUG_EVENT => {
                    let h = ev.u.CreateProcessInfo.hFile;
                    if !h.is_null() {
                        CloseHandle(h);
                    }
                }
                LOAD_DLL_DEBUG_EVENT => {
                    let h = ev.u.LoadDll.hFile;
                    if !h.is_null() {
                        CloseHandle(h);
                    }
                }
                EXCEPTION_DEBUG_EVENT => {
                    let code = ev.u.Exception.ExceptionRecord.ExceptionCode as u32;
                    if code == need {
                        done = true;
                    } else if code != STATUS_BREAKPOINT && code != STATUS_WX86_BREAKPOINT {
                        status = DBG_EXCEPTION_NOT_HANDLED;
                    }
                }
                EXIT_PROCESS_DEBUG_EVENT => {
                    dlog!("target exited before detach");
                    ContinueDebugEvent(ev.dwProcessId, ev.dwThreadId, DBG_CONTINUE as i32);
                    rc = 6;
                    break;
                }
                _ => {}
            }
            ContinueDebugEvent(ev.dwProcessId, ev.dwThreadId, status as i32);
            if done {
                let d = DebugActiveProcessStop(pi.dwProcessId);
                dlog!("detached ok={}", d != 0);
                detached = d != 0;
                break;
            }
        }
        if detached && wait {
            WaitForSingleObject(pi.hProcess, INFINITE);
            let mut code = 0u32;
            GetExitCodeProcess(pi.hProcess, &mut code);
            rc = code as i32;
        }
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        rc
    }
}

/// After a successful unlock (IFEO already removed by the broker): a normal, full-fidelity launch.
fn launch_plain(
    target: &Path,
    cmdline_rest: &[u16],
    sess: &mut Session,
    name: &str,
    wait: bool,
) -> i32 {
    unsafe {
        let app = wide_path(target);
        let mut cl = cmdline_rest.to_vec();
        cl.push(0);
        let mut si: STARTUPINFOW = zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = zeroed();

        let ok = CreateProcessW(
            app.as_ptr(),
            cl.as_mut_ptr(),
            null(),
            null(),
            1,
            0,
            null(),
            null(),
            &si,
            &mut pi,
        );
        if ok == 0 {
            dlog!("plain CreateProcessW failed");
            return 4; // the broker re-locks by itself if it never hears about a process
        }
        dlog!("plain launch pid={}", pi.dwProcessId);
        let reg = sess.run(name, pi.dwProcessId);
        dlog!("run registered ok={}", reg);

        let mut rc = 0;
        if wait {
            WaitForSingleObject(pi.hProcess, INFINITE);
            let mut code = 0u32;
            GetExitCodeProcess(pi.hProcess, &mut code);
            rc = code as i32;
        }
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        rc
    }
}

/// Prompt loop. The broker owns the lockout: we only relay its verdicts.
fn authenticate(name: &str) -> Option<Session> {
    let mut s = match Session::open() {
        Some(s) => s,
        None => {
            ui::message(
                "The AppLocker service is unavailable. Launch blocked.",
                ui::ICON_ERR,
            );
            return None;
        }
    };
    for _ in 0..5 {
        let pw = ui::password_prompt("AppLocker", &format!("Password for {}:", name))?;
        match s.auth(name, &pw) {
            AuthResult::Ok => return Some(s),
            AuthResult::Bad(wait) if wait <= 10 => {
                ui::message("Wrong password.", ui::ICON_ERR);
                std::thread::sleep(Duration::from_secs(wait));
            }
            AuthResult::Bad(wait) => {
                ui::message(
                    &format!("Wrong password. Try again in {} seconds.", wait),
                    ui::ICON_ERR,
                );
                return None;
            }
            AuthResult::Locked(secs) => {
                ui::message(
                    &format!("Too many failed attempts. Try again in {} seconds.", secs),
                    ui::ICON_ERR,
                );
                return None;
            }
            AuthResult::Error => {
                ui::message(
                    "Could not verify the password. Launch blocked.",
                    ui::ICON_ERR,
                );
                return None;
            }
        }
    }
    None
}

fn run() -> i32 {
    let cl = util::command_line();
    let (_me, after_me) = util::split_first_token(&cl);
    let rest = util::trim_start(after_me);
    if rest.is_empty() {
        return 2; // started by hand: nothing to do
    }
    let (tok, _) = util::split_first_token(rest);

    dlog!("raw cmdline: {}", from_wide(&cl));
    dlog!(
        "{} cwd={:?}",
        util::token_info(),
        std::env::current_dir().ok()
    );

    let parent = util::parent_pid().and_then(|p| util::image_path(p).map(|path| (p, path)));
    let caller_exe = parent.as_ref().map(|(_, p)| p.as_str());

    let target = match util::resolve_target(&tok, caller_exe) {
        Some(t) => t,
        None => {
            dlog!("cannot resolve '{}'; failing closed", from_wide(&tok));
            ui::message("AppLocker could not start this application.", ui::ICON_ERR);
            return 3;
        }
    };
    let target_s = target.to_string_lossy().to_string();
    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    let mut session = 0u32;
    unsafe {
        ProcessIdToSessionId(GetCurrentProcessId(), &mut session);
    }
    dlog!(
        "resolved={} session={} parent={:?}",
        target_s,
        session,
        parent
    );

    // Missing/unreadable rules fail CLOSED for apps that have an IFEO entry.
    let rules = match Rules::load() {
        Some(r) => r,
        None => {
            ui::message(
                "AppLocker configuration could not be read. Launch blocked.",
                ui::ICON_ERR,
            );
            return 7;
        }
    };
    let rule = match rules.find(&file_name) {
        Some(r) => r.clone(),
        None => {
            dlog!("no rule for {}; pass-through", file_name);
            return launch_debug(&target, rest, false);
        }
    };

    let cmd_lower = from_wide(rest).to_lowercase();
    if let Some(p) = &rule.prompt_if {
        if !cmd_lower.contains(&p.to_lowercase()) {
            dlog!("prompt_if not matched; pass-through");
            return launch_debug(&target, rest, rule.wait);
        }
    }
    if session == 0 {
        dlog!("session 0 pass-through");
        return launch_debug(&target, rest, rule.wait);
    }
    // Race window only: the app is already unlocked but this launch still reached us.
    if unlocked_now(&rule.name) {
        dlog!("app is open; pass-through");
        return launch_debug(&target, rest, rule.wait);
    }
    if parent
        .as_ref()
        .map(|(_, p)| p.eq_ignore_ascii_case(&target_s))
        .unwrap_or(false)
    {
        dlog!("parent is same exe; pass-through");
        return launch_debug(&target, rest, rule.wait);
    }

    let mut sess = match authenticate(&rule.name) {
        Some(s) => s,
        None => return 1,
    };
    if !sess.unlock(&rule.name) {
        ui::message("AppLocker could not unlock this application.", ui::ICON_ERR);
        return 1;
    }
    launch_plain(&target, rest, &mut sess, &rule.name, rule.wait)
}

fn main() {
    std::process::exit(run());
}
