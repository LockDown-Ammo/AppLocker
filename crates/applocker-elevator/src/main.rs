#![windows_subsystem = "windows"]

use applocker_ifeo as ifeo;

use std::collections::BTreeSet;
use std::fs;
use std::mem::{size_of, zeroed};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use applocker_core::store::{self, Rule, Rules, Secrets};
use applocker_core::util::{self, wide};
use applocker_core::{auth, dlog, names, paths, proto, ui, DIAG};
use serde::Deserialize;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW};
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE};
use winreg::RegKey;

const SEE_MASK_NOCLOSEPROCESS: u32 = 0x40;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Req {
    apps: Vec<AppReq>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppReq {
    name: String,
    #[serde(default)]
    wait: bool,
    #[serde(default)]
    prompt_if: Option<String>,
}

fn in_program_files(dir: &Path) -> bool {
    let d = dir.to_string_lossy().to_lowercase();
    ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .any(|pf| d.starts_with(&format!("{}\\", pf.trim_end_matches('\\').to_lowercase())))
}

/// Get currently open apps
fn running_open_names() -> Vec<String> {
    store::open_load()
        .into_iter()
        .filter(|(n, p)| !p.is_empty() && util::app_running(p, n))
        .map(|(n, _)| n)
        .collect()
}

fn sys32(exe: &str) -> PathBuf {
    PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()))
        .join("System32")
        .join(exe)
}

/// Run a System32 tool by absolute path
fn run_tool(exe: &str, args: &[&str]) -> bool {
    Command::new(sys32(exe))
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn load_request(path: &str) -> Result<Vec<Rule>, String> {
    let meta = fs::metadata(path).map_err(|_| "cannot read request".to_string())?;
    if !meta.is_file() || meta.len() > 65_536 {
        return Err("request must be a file under 64 KiB".into());
    }
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let req: Req = serde_json::from_str(&text).map_err(|e| format!("bad JSON: {}", e))?;
    if req.apps.len() > 200 {
        return Err("too many apps (max 200)".into());
    }
    let mut seen = BTreeSet::new();
    let mut rules = Vec::new();
    for a in req.apps {
        let name = names::validate_name(&a.name)?;
        if !seen.insert(name.clone()) {
            continue;
        }
        let prompt_if = match a.prompt_if {
            Some(p) if !p.trim().is_empty() => {
                if p.len() > 200 || p.chars().any(|c| c.is_control() || c == ';') {
                    return Err(format!("illegal prompt_if for {}", name));
                }
                Some(p)
            }
            _ => None,
        };
        rules.push(Rule {
            name,
            wait: a.wait,
            prompt_if,
        });
    }
    Ok(rules)
}

/// Relaunch with UAC prompt and return error code
fn relaunch_elevated() -> i32 {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(_) => return 20,
    };
    let params: Vec<String> = std::env::args()
        .skip(1)
        .map(|a| format!("\"{}\"", a.replace('"', "")))
        .collect();
    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let par = wide(&params.join(" "));
    unsafe {
        let mut sei: SHELLEXECUTEINFOW = zeroed();
        sei.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = SEE_MASK_NOCLOSEPROCESS;
        sei.lpVerb = verb.as_ptr();
        sei.lpFile = file.as_ptr();
        sei.lpParameters = par.as_ptr();
        sei.nShow = 1;
        if ShellExecuteExW(&mut sei) == 0 || sei.hProcess.is_null() {
            return 20;
        }
        WaitForSingleObject(sei.hProcess, INFINITE);
        let mut code = 0u32;
        GetExitCodeProcess(sei.hProcess, &mut code);
        CloseHandle(sei.hProcess);
        code as i32
    }
}

fn summarize(rep: &[String], ok_msg: &str) -> i32 {
    for l in rep {
        util::audit(&format!("ifeo {}", l));
    }
    let problems: Vec<&String> = rep
        .iter()
        .filter(|l| l.starts_with("ERROR") || l.starts_with("SKIPPED"))
        .collect();
    if problems.is_empty() {
        ui::message(ok_msg, ui::ICON_INFO);
        0
    } else {
        let txt = if DIAG {
            problems
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            format!("{} entr(ies) could not be applied.", problems.len())
        };
        ui::message(
            &format!("Completed with problems:\n\n{}", txt),
            ui::ICON_ERR,
        );
        4
    }
}

fn load_secrets() -> Option<Secrets> {
    let s = Secrets::load();
    if s.is_none() {
        ui::message("Could not read AppLocker secure storage.", ui::ICON_ERR);
    }
    s
}

fn authorize(sec: &Secrets) -> bool {
    match &sec.global {
        Some(h) => auth::authenticate_local("AppLocker settings", "elevator", h),
        None => {
            ui::message("Set a password first (set-password).", ui::ICON_ERR);
            false
        }
    }
}

/// Verifies ImagePath as broker path
fn fix_service_image_path() -> bool {
    let quoted = format!("\"{}\"", paths::broker_exe().display());
    let key = format!(r"SYSTEM\CurrentControlSet\Services\{}", proto::SERVICE_NAME);
    match RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(&key, KEY_READ | KEY_WRITE) {
        Ok(k) => {
            k.set_value("ImagePath", &quoted).is_ok()
                && k.get_value::<String, _>("ImagePath")
                    .map(|v| v == quoted)
                    .unwrap_or(false)
        }
        Err(_) => false,
    }
}

fn cmd_init() -> i32 {
    let (pd, secure, state) = (
        paths::program_data(),
        paths::secure_dir(),
        paths::state_dir(),
    );
    for d in [&pd, &secure, &state] {
        if fs::create_dir_all(d).is_err() {
            ui::message("Could not create AppLocker data folders.", ui::ICON_ERR);
            return 3;
        }
    }
    // Enforce Access rules
    let pds = pd.to_string_lossy().to_string();
    let sts = state.to_string_lossy().to_string();
    let a = run_tool(
        "icacls.exe",
        &[
            pds.as_str(),
            "/inheritance:r",
            "/grant:r",
            "*S-1-5-18:(OI)(CI)F",
            "*S-1-5-32-544:(OI)(CI)F",
        ],
    );
    let b = run_tool(
        "icacls.exe",
        &[sts.as_str(), "/grant:r", "*S-1-5-32-545:(OI)(CI)RX"],
    );

    // Configuring broker service as ON_DEMAND
    let bin = format!("\"{}\"", paths::broker_exe().display());
    let svc = proto::SERVICE_NAME;
    let created = run_tool(
        "sc.exe",
        &[
            "create",
            svc,
            "binPath=",
            bin.as_str(),
            "start=",
            "demand",
            "obj=",
            "LocalSystem",
            "DisplayName=",
            "AppLocker Broker",
        ],
    );
    if !created {
        run_tool(
            "sc.exe",
            &["config", svc, "binPath=", bin.as_str(), "start=", "demand"],
        );
    }
    // Verifying service path ourselves
    let d = fix_service_image_path();
    // Restart broker on failure
    run_tool(
        "sc.exe",
        &[
            "failure",
            svc,
            "reset=",
            "60",
            "actions=",
            "restart/5000/restart/5000/restart/5000",
        ],
    );
    run_tool(
        "sc.exe",
        &[
            "description",
            svc,
            "On-demand password broker for AppLocker (stops itself when idle).",
        ],
    );
    let sddl =
        "D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;LCRPLOCRRC;;;AU)";
    let c = run_tool("sc.exe", &["sdset", svc, sddl]);

    util::audit(&format!(
        "init acl_root={} acl_state={} sddl={} imagepath={}",
        a, b, c, d
    ));
    if a && b && c && d {
        ui::message("AppLocker is set up.", ui::ICON_INFO);
        0
    } else {
        ui::message(
            "Setup finished with errors. Check the audit log.",
            ui::ICON_ERR,
        );
        5
    }
}

fn cmd_uninstall(purge: bool) -> i32 {
    let sec = match load_secrets() {
        Some(s) => s,
        None => return 3,
    };
    if sec.global.is_some() && !authorize(&sec) {
        return 1;
    }
    let _ = Rules::save(&[]);
    let rep = ifeo::sync(&ifeo::gate_value(&paths::gate_exe()), &[]);
    for l in &rep {
        util::audit(&format!("ifeo {}", l));
    }
    run_tool("sc.exe", &["stop", proto::SERVICE_NAME]);
    run_tool("sc.exe", &["delete", proto::SERVICE_NAME]);
    if purge {
        let _ = fs::remove_dir_all(paths::program_data());
    }
    0
}

fn cmd_set_password() -> i32 {
    let mut sec = match load_secrets() {
        Some(s) => s,
        None => return 3,
    };
    if let Some(h) = &sec.global {
        if !auth::authenticate_local("AppLocker settings (current password)", "elevator", h) {
            return 1;
        }
    }
    let pw = match auth::prompt_new_password("AppLocker - new password") {
        Some(p) => p,
        None => return 1,
    };
    match store::hash_password(&pw) {
        Ok(h) => sec.global = Some(h),
        Err(_) => {
            ui::message("Could not hash the password.", ui::ICON_ERR);
            return 1;
        }
    }
    if sec.save().is_err() {
        ui::message("Could not save the password.", ui::ICON_ERR);
        return 3;
    }
    util::audit("global password changed");
    ui::message("Password saved.", ui::ICON_INFO);
    0
}

fn cmd_set_app_password(app: &str, clear: bool) -> i32 {
    let name = match names::validate_name(app) {
        Ok(n) => n,
        Err(e) => {
            ui::message(
                &format!("Invalid app name. {}", applocker_core::detail(&e)),
                ui::ICON_ERR,
            );
            return 2;
        }
    };
    let mut sec = match load_secrets() {
        Some(s) => s,
        None => return 3,
    };
    if !authorize(&sec) {
        return 1;
    }
    if clear {
        sec.apps.remove(&name);
    } else {
        let pw = match auth::prompt_new_password(&format!("AppLocker - password for {}", name)) {
            Some(p) => p,
            None => return 1,
        };
        match store::hash_password(&pw) {
            Ok(h) => {
                sec.apps.insert(name.clone(), h);
            }
            Err(_) => return 1,
        }
    }
    if sec.save().is_err() {
        ui::message("Could not save the password.", ui::ICON_ERR);
        return 3;
    }
    util::audit(&format!(
        "app password {} app={}",
        if clear { "cleared" } else { "set" },
        name
    ));
    ui::message("Saved.", ui::ICON_INFO);
    0
}

fn cmd_apply(path: &str) -> i32 {
    let rules = match load_request(path) {
        Ok(r) => r,
        Err(e) => {
            ui::message(
                &format!("Invalid request. {}", applocker_core::detail(&e)),
                ui::ICON_ERR,
            );
            return 2;
        }
    };
    let mut sec = match load_secrets() {
        Some(s) => s,
        None => return 3,
    };
    if !authorize(&sec) {
        return 1;
    }
    let gate = paths::gate_exe();
    if !gate.is_file() {
        ui::message(
            "AppLockerGate.exe not found next to the elevator.",
            ui::ICON_ERR,
        );
        return 3;
    }
    if Rules::save(&rules).is_err() {
        ui::message("Could not save applocker.conf.", ui::ICON_ERR);
        return 3;
    }
    // Clear individual passwords for unlocked app
    let names_v: Vec<String> = rules.iter().map(|r| r.name.clone()).collect();
    sec.apps.retain(|k, _| names_v.contains(k));
    let _ = sec.save();
    util::audit(&format!("apply count={}", names_v.len()));
    let skip = running_open_names();
    let enforce: Vec<String> = names_v
        .iter()
        .filter(|n| !skip.contains(n))
        .cloned()
        .collect();
    let rep = ifeo::sync(&ifeo::gate_value(&gate), &enforce);
    summarize(&rep, &format!("{} app(s) locked.", names_v.len()))
}

fn cmd_remove_all() -> i32 {
    let mut sec = match load_secrets() {
        Some(s) => s,
        None => return 3,
    };
    if sec.global.is_some() && !authorize(&sec) {
        return 1;
    }
    let _ = Rules::save(&[]);
    sec.apps.clear();
    let _ = sec.save();
    util::audit("remove-all");
    let _ = store::open_save(&[]);
    let rep = ifeo::sync(&ifeo::gate_value(&paths::gate_exe()), &[]);
    summarize(&rep, "All locks removed.")
}

fn cmd_verify(repair: bool, show: bool) -> i32 {
    let say = |t: &str, icon: u32| {
        if show {
            ui::message(t, icon)
        }
    };
    let rules = match Rules::load() {
        Some(r) => r,
        None => {
            util::audit("verify: applocker.conf missing or unreadable");
            say("AppLocker configuration is missing.", ui::ICON_ERR);
            return 12;
        }
    };
    let gate = paths::gate_exe();
    if !gate.is_file() {
        util::audit("verify: AppLockerGate.exe missing");
        say("AppLockerGate.exe is missing.", ui::ICON_ERR);
        return 13;
    }
    let gv = ifeo::gate_value(&gate);
    let skip = running_open_names();
    if repair {
        // Update list of opened sesions (drops old sessions)
        let keep: Vec<(String, String)> = store::open_load()
            .into_iter()
            .filter(|(n, _)| skip.contains(n))
            .collect();
        let _ = store::open_save(&keep);
    }
    let names_v: Vec<String> = rules
        .rules
        .iter()
        .map(|r| r.name.clone())
        .filter(|n| !skip.contains(n))
        .collect();
    let d = ifeo::drift(&gv, &names_v);
    if d.is_empty() {
        say("No drift.", ui::ICON_INFO);
        return 0;
    }
    util::audit(&format!("verify drift entries={}", d.len()));
    for l in &d {
        dlog!("drift: {}", l);
    }
    if repair {
        for l in ifeo::sync(&gv, &names_v) {
            dlog!("repair: {}", l);
        }
        if ifeo::drift(&gv, &names_v).is_empty() {
            util::audit("verify: repaired");
            say("Drift found and repaired.", ui::ICON_INFO);
            return 0;
        }
        say("Repair incomplete.", ui::ICON_ERR);
        return 14;
    }
    say(
        &format!("Drift detected ({} entries).", d.len()),
        ui::ICON_ERR,
    );
    10
}

fn run() -> i32 {
    let raw: Vec<String> = std::env::args().skip(1).collect();

    #[cfg(debug_assertions)]
    let dev = raw.iter().any(|a| a == "--dev");
    #[cfg(not(debug_assertions))]
    let dev = false;
    let args: Vec<String> = raw.iter().filter(|a| *a != "--dev").cloned().collect();

    let cmd = args.first().cloned().unwrap_or_default();
    let repair = args.iter().any(|a| a == "--repair");
    let show = args.iter().any(|a| a == "--show");
    let purge = args.iter().any(|a| a == "--purge");

    let known = [
        "init",
        "uninstall",
        "set-password",
        "set-app-password",
        "clear-app-password",
        "apply",
        "remove-all",
        "verify",
    ];
    if !known.contains(&cmd.as_str()) {
        ui::message("AppLockerElevator: unknown command.", ui::ICON_INFO);
        return 64;
    }
    let needs_admin = cmd != "verify" || repair;

    if needs_admin && !dev && !in_program_files(&paths::install_dir()) {
        ui::message(
            "AppLocker must be installed in Program Files to run this command.",
            ui::ICON_ERR,
        );
        return 21;
    }
    if needs_admin && !util::is_elevated() {
        return relaunch_elevated();
    }
    dlog!("elevator cmd={} {}", cmd, util::token_info());

    match cmd.as_str() {
        "init" => cmd_init(),
        "uninstall" => cmd_uninstall(purge),
        "set-password" => cmd_set_password(),
        "set-app-password" | "clear-app-password" => match args.get(1) {
            Some(n) => cmd_set_app_password(n, cmd == "clear-app-password"),
            None => 64,
        },
        "apply" => match args.get(1) {
            Some(p) => cmd_apply(p),
            None => 64,
        },
        "remove-all" => cmd_remove_all(),
        _ => cmd_verify(repair, show),
    }
}

fn main() {
    std::process::exit(run());
}
