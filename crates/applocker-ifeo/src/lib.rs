use std::collections::BTreeSet;
use std::path::Path;

use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, KEY_WRITE};
use winreg::RegKey;

const IFEO: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options";
const VIEWS: [(u32, &str); 2] = [
    (KEY_WOW64_64KEY, "64-bit view"),
    (KEY_WOW64_32KEY, "32-bit view"),
];

pub fn gate_value(gate: &Path) -> String {
    format!("\"{}\"", gate.display())
}

fn root(flags: u32, write: bool) -> std::io::Result<RegKey> {
    let perms = KEY_READ | flags | if write { KEY_WRITE } else { 0 };
    RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(IFEO, perms)
}

fn debugger_of(root: &RegKey, name: &str, flags: u32) -> Option<String> {
    root.open_subkey_with_flags(name, KEY_READ | flags)
        .ok()?
        .get_value::<String, _>("Debugger")
        .ok()
}

/// Names whose Debugger is exactly our gate in this view.
fn managed_in(root: &RegKey, gate_val: &str, flags: u32) -> BTreeSet<String> {
    root.enum_keys()
        .filter_map(|k| k.ok())
        .filter(|n| {
            debugger_of(root, n, flags)
                .map(|d| d.eq_ignore_ascii_case(gate_val))
                .unwrap_or(false)
        })
        .map(|n| n.to_ascii_lowercase())
        .collect()
}

/// Make the registry match desired in both views. Returns report lines that start with OK / SKIPPED / ERROR / REMOVED
pub fn sync(gate_val: &str, desired: &[String]) -> Vec<String> {
    let want: BTreeSet<String> = desired.iter().cloned().collect();
    let mut rep = Vec::new();
    for (flags, label) in VIEWS {
        let r = match root(flags, true) {
            Ok(r) => r,
            Err(e) => {
                rep.push(format!("ERROR {}: cannot open IFEO ({})", label, e));
                continue;
            }
        };
        for name in &want {
            if let Some(d) = debugger_of(&r, name, flags) {
                if !d.eq_ignore_ascii_case(gate_val) {
                    rep.push(format!(
                        "SKIPPED {} {}: already has a different Debugger ({})",
                        label, name, d
                    ));
                    continue;
                }
            }
            let res = r
                .create_subkey_with_flags(name, KEY_READ | KEY_WRITE | flags)
                .and_then(|(k, _)| k.set_value("Debugger", &gate_val.to_string()));
            match res {
                Ok(_) => rep.push(format!("OK {} {}", label, name)),
                Err(e) => rep.push(format!("ERROR {} {}: {}", label, name, e)),
            }
        }
        for name in managed_in(&r, gate_val, flags) {
            if want.contains(&name) {
                continue;
            }
            let res = (|| -> std::io::Result<()> {
                let k = r.open_subkey_with_flags(&name, KEY_READ | KEY_WRITE | flags)?;
                k.delete_value("Debugger")?;
                let empty = k
                    .query_info()
                    .map(|i| i.sub_keys == 0 && i.values == 0)
                    .unwrap_or(false);
                drop(k);
                if empty {
                    r.delete_subkey(&name)?;
                }
                Ok(())
            })();
            match res {
                Ok(_) => rep.push(format!("REMOVED {} {}", label, name)),
                Err(e) => rep.push(format!("ERROR {} remove {}: {}", label, name, e)),
            }
        }
    }
    rep
}

/// Compares our list with Registry. Returns the diff between them (Empty if everything matches)
pub fn drift(gate_val: &str, desired: &[String]) -> Vec<String> {
    let want: BTreeSet<String> = desired.iter().cloned().collect();
    let mut out = Vec::new();
    for (flags, label) in VIEWS {
        let r = match root(flags, false) {
            Ok(r) => r,
            Err(e) => {
                out.push(format!("ERROR {}: cannot open IFEO ({})", label, e));
                continue;
            }
        };
        let have = managed_in(&r, gate_val, flags);
        for n in want.difference(&have) {
            out.push(format!("MISSING {} {}", label, n));
        }
        for n in have.difference(&want) {
            out.push(format!("EXTRA {} {}", label, n));
        }
    }
    out
}

/// Add or remove entry of a name for both views. Skips if something is already registered.
/// Returns success
pub fn set_entry(gate_val: &str, name: &str, present: bool) -> bool {
    let mut all_ok = true;
    for (flags, _label) in VIEWS {
        let r = match root(flags, true) {
            Ok(r) => r,
            Err(_) => {
                all_ok = false;
                continue;
            }
        };
        let cur = debugger_of(&r, name, flags);
        let ours = cur
            .as_deref()
            .map(|d| d.eq_ignore_ascii_case(gate_val))
            .unwrap_or(false);
        if present {
            if cur.is_some() && !ours {
                all_ok = false; // Something already registed => We skip to avoid breaking stuff
                continue;
            }
            let res = r
                .create_subkey_with_flags(name, KEY_READ | KEY_WRITE | flags)
                .and_then(|(k, _)| k.set_value("Debugger", &gate_val.to_string()));
            if res.is_err() {
                all_ok = false;
            }
        } else if ours {
            let res = (|| -> std::io::Result<()> {
                let k = r.open_subkey_with_flags(name, KEY_READ | KEY_WRITE | flags)?;
                k.delete_value("Debugger")?;
                let empty = k
                    .query_info()
                    .map(|i| i.sub_keys == 0 && i.values == 0)
                    .unwrap_or(false);
                drop(k);
                if empty {
                    r.delete_subkey(name)?;
                }
                Ok(())
            })();
            if res.is_err() {
                all_ok = false;
            }
        }
    }
    all_ok
}
