use std::ptr::null;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

use crate::{dlog, store, ui, util};

const MAX_ATTEMPTS: u32 = 5;

/// counter is the lockout bucket name (like "elevator").
pub fn authenticate_local(what: &str, counter: &str, hash: &str) -> bool {
    let name = util::wide("Local\\AppLockerAuthLocal");
    unsafe {
        let m = CreateMutexW(null(), 0, name.as_ptr());
        if m.is_null() {
            return false;
        }
        let w = WaitForSingleObject(m, 120_000);
        if w != 0 && w != 0x80 {
            CloseHandle(m);
            return false;
        }
        let ok = inner(what, counter, hash);
        ReleaseMutex(m);
        CloseHandle(m);
        ok
    }
}

fn inner(what: &str, counter: &str, hash: &str) -> bool {
    let (mut fails, last) = store::fails_get(counter);
    let wait_s = store::backoff_secs(fails).saturating_sub(util::now_secs().saturating_sub(last));
    if wait_s > 0 {
        ui::message(
            &format!("Failed. Try again in {} seconds", wait_s),
            ui::ICON_ERR,
        );
        return false;
    }
    for _ in 0..MAX_ATTEMPTS {
        let pw = match ui::password_prompt("AppLocker", &format!("Password for {}:", what)) {
            Some(p) => p,
            None => return false,
        };
        let t = Instant::now();
        let ok = store::verify_password(&pw, hash);
        dlog!("local verify={} took {} ms", ok, t.elapsed().as_millis());
        if ok {
            store::fails_set(counter, 0, 0);
            return true;
        }
        fails += 1;
        store::fails_set(counter, fails, util::now_secs());
        util::audit(&format!("auth_fail bucket={} count={}", counter, fails));
        ui::message("Wrong password", ui::ICON_ERR);
        let b = store::backoff_secs(fails);
        if b > 10 {
            ui::message(&format!("Try again in {} seconds", b), ui::ICON_ERR);
            return false;
        }
        std::thread::sleep(Duration::from_secs(b));
    }
    false
}

/// New password
pub fn prompt_new_password(title: &str) -> Option<String> {
    let p1 = ui::password_prompt(title, "New password (min 8 characters):")?;
    if p1.chars().count() < 8 {
        ui::message("Password must be at least 8 characters.", ui::ICON_ERR);
        return None;
    }
    let p2 = ui::password_prompt(title, "Confirm new password:")?;
    if p1 != p2 {
        ui::message("Passwords did not match.", ui::ICON_ERR);
        return None;
    }
    Some(p1)
}
