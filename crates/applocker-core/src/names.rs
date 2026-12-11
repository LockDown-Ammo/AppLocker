/// Not lockable to keep our machine safe
pub const DENY: &[&str] = &[
    "explorer.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "regedit.exe",
    "reg.exe",
    "taskmgr.exe",
    "mmc.exe",
    "svchost.exe",
    "csrss.exe",
    "winlogon.exe",
    "lsass.exe",
    "services.exe",
    "wininit.exe",
    "conhost.exe",
    "wt.exe",
    "msiexec.exe",
    "rundll32.exe",
    "wscript.exe",
    "cscript.exe",
    "dllhost.exe",
    "sihost.exe",
    "smss.exe",
    "dwm.exe",
    "fontdrvhost.exe",
    "ctfmon.exe",
    "runtimebroker.exe",
    "searchhost.exe",
    "taskhostw.exe",
    "audiodg.exe",
    "lsm.exe",
    "wermgr.exe",
    "werfault.exe",
    "sc.exe",
    "schtasks.exe",
    "net.exe",
    "net1.exe",
    "bcdedit.exe",
    "mshta.exe",
    "icacls.exe",
    "applockergate.exe",
    "applockerbroker.exe",
    "applockerelevator.exe",
    "applocker.exe",
];

pub fn validate_name(n: &str) -> Result<String, String> {
    let l = n.trim().to_ascii_lowercase();
    if l.len() < 5 || l.len() > 64 {
        return Err(format!("bad name length: {:?}", n));
    }
    if !l.ends_with(".exe") || l.starts_with('.') {
        return Err(format!("must be a bare *.exe file name: {:?}", n));
    }
    if !l
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
    {
        return Err(format!("illegal characters in {:?}", n));
    }
    if DENY.contains(&l.as_str()) {
        return Err(format!("{} is on the hard denylist", l));
    }
    Ok(l)
}
