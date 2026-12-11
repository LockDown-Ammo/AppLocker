use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};

use crate::paths;

pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

// Rules

#[derive(Clone, Debug)]
pub struct Rule {
    pub name: String,              // lowercase file name
    pub wait: bool,                // keep the gate alive until the app exits
    pub prompt_if: Option<String>, // only prompt if text persent
}

pub struct Rules {
    pub rules: Vec<Rule>,
}

impl Rules {
    /// None if the file is unreadable (the gate then fails closed)
    pub fn load() -> Option<Rules> {
        let text = fs::read_to_string(paths::rules_path()).ok()?;
        let mut rules = Vec::new();
        for l in text.lines() {
            let t = l.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if let Some(v) = t.strip_prefix("app=") {
                let mut parts = v.split(';');
                let name = parts.next().unwrap_or("").trim().to_lowercase();
                if name.is_empty() {
                    continue;
                }
                let mut r = Rule {
                    name,
                    wait: false,
                    prompt_if: None,
                };
                for o in parts {
                    let o = o.trim();
                    if o.eq_ignore_ascii_case("wait") {
                        r.wait = true;
                    } else if let Some(x) = o.strip_prefix("prompt_if=") {
                        r.prompt_if = Some(x.to_string());
                    }
                }
                rules.push(r);
            }
        }
        Some(Rules { rules })
    }

    pub fn find(&self, name_lower: &str) -> Option<&Rule> {
        self.rules.iter().find(|r| r.name == name_lower)
    }

    pub fn save(rules: &[Rule]) -> io::Result<()> {
        let mut out = String::from("# AppLocker rules (managed by AppLockerElevator)\r\n");
        for r in rules {
            out.push_str(&format!("app={}", r.name));
            if r.wait {
                out.push_str(";wait");
            }
            if let Some(p) = &r.prompt_if {
                out.push_str(&format!(";prompt_if={}", p));
            }
            out.push_str("\r\n");
        }
        write_atomic(&paths::rules_path(), &out)
    }
}

// Secrets

#[derive(Default, Clone)]
pub struct Secrets {
    pub global: Option<String>,
    pub apps: BTreeMap<String, String>, // name -> argon2 PHC string
}

impl Secrets {
    fn path() -> PathBuf {
        paths::secure_dir().join("secrets.conf")
    }

    /// Some(empty) if no file yet; None if it exists but cannot be read.
    pub fn load() -> Option<Secrets> {
        let text = match fs::read_to_string(Self::path()) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Some(Secrets::default()),
            Err(_) => return None,
        };
        let mut s = Secrets::default();
        for l in text.lines() {
            let t = l.trim();
            if let Some(v) = t.strip_prefix("global=") {
                s.global = Some(v.to_string());
            } else if let Some(v) = t.strip_prefix("app.") {
                if let Some((n, h)) = v.split_once('=') {
                    s.apps.insert(n.to_lowercase(), h.to_string());
                }
            }
        }
        Some(s)
    }

    pub fn save(&self) -> io::Result<()> {
        let mut out = String::new();
        if let Some(g) = &self.global {
            out.push_str(&format!("global={}\r\n", g));
        }
        for (n, h) in &self.apps {
            out.push_str(&format!("app.{}={}\r\n", n, h));
        }
        write_atomic(&Self::path(), &out)
    }

    /// Per-app password if set, otherwise the global one.
    pub fn hash_for(&self, name: &str) -> Option<&String> {
        self.apps.get(name).or(self.global.as_ref())
    }
}

// Argon2id

pub fn hash_password(pw: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    // 64 MiB, 4 passes, 1 lane (Tested: 247 ms on average)
    let params = Params::new(65536, 4, 1, None).map_err(|e| e.to_string())?;
    let a = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    a.hash_password(pw.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| e.to_string())
}

pub fn verify_password(pw: &str, stored: &str) -> bool {
    match PasswordHash::new(stored) {
        Ok(parsed) => Argon2::default()
            .verify_password(pw.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

// Time Lockout counters

/// Time delays: 0, 1, 2, 4, 8 ... 256, then 300 s.
pub fn backoff_secs(count: u32) -> u64 {
    if count == 0 {
        0
    } else {
        (1u64 << (count - 1).min(9)).min(300)
    }
}

fn fails_path() -> PathBuf {
    paths::secure_dir().join("fails.dat")
}

fn fails_read() -> BTreeMap<String, (u32, u64)> {
    let text = fs::read_to_string(fails_path()).unwrap_or_default();
    let mut m = BTreeMap::new();
    for l in text.lines() {
        let mut it = l.split('|');
        if let (Some(n), Some(c), Some(t)) = (it.next(), it.next(), it.next()) {
            if let (Ok(c), Ok(t)) = (c.parse(), t.parse()) {
                m.insert(n.to_string(), (c, t));
            }
        }
    }
    m
}

/// Get time for previous failurs that acts as key
pub fn fails_get(key: &str) -> (u32, u64) {
    fails_read().get(key).copied().unwrap_or((0, 0))
}

pub fn fails_set(key: &str, count: u32, ts: u64) {
    let mut m = fails_read();
    if count == 0 {
        m.remove(key);
    } else {
        m.insert(key.to_string(), (count, ts));
    }
    let out: String = m
        .iter()
        .map(|(k, (c, t))| format!("{}|{}|{}\r\n", k, c, t))
        .collect();
    let _ = write_atomic(&fails_path(), &out);
}

// Unlocked apps

fn open_path() -> PathBuf {
    paths::state_dir().join("open.dat")
}

pub fn open_load() -> Vec<(String, String)> {
    let text = fs::read_to_string(open_path()).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let (n, p) = l.split_once('|')?;
            if n.is_empty() {
                None
            } else {
                Some((n.to_string(), p.to_string()))
            }
        })
        .collect()
}

pub fn open_save(list: &[(String, String)]) -> io::Result<()> {
    let out: String = list
        .iter()
        .map(|(n, p)| format!("{}|{}\r\n", n, p))
        .collect();
    write_atomic(&open_path(), &out)
}

pub fn is_open(name: &str) -> bool {
    open_load().iter().any(|(n, _)| n == name)
}
