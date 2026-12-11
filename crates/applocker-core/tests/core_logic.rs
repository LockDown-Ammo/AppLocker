use applocker_core::{names, proto, store, util};

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[test]
fn hex_roundtrip() {
    let data = [0u8, 1, 0x7f, 0x80, 0xff];
    let h = proto::hex_encode(&data);
    assert_eq!(h, "00017f80ff");
    assert_eq!(proto::hex_decode(&h), Some(data.to_vec()));
}

#[test]
fn hex_empty_is_ok() {
    assert_eq!(proto::hex_encode(&[]), "");
    assert_eq!(proto::hex_decode(""), Some(Vec::new()));
}

#[test]
fn hex_rejects_odd_length_non_hex_and_oversize() {
    assert!(proto::hex_decode("abc").is_none(), "odd length");
    assert!(proto::hex_decode("zz").is_none(), "not hex");
    assert!(
        proto::hex_decode(&"aa".repeat(512)).is_some(),
        "1024 chars is the maximum"
    );
    assert!(
        proto::hex_decode(&"aa".repeat(513)).is_none(),
        "1026 chars is too long"
    );
}

#[test]
fn validate_name_normalises_case_and_whitespace() {
    assert_eq!(names::validate_name("Chrome.EXE").unwrap(), "chrome.exe");
    assert_eq!(
        names::validate_name("  spotify.exe ").unwrap(),
        "spotify.exe"
    );
    assert_eq!(
        names::validate_name("my-app_2.exe").unwrap(),
        "my-app_2.exe"
    );
}

#[test]
fn validate_name_rejects_unsafe_input() {
    let long = format!("{}.exe", "a".repeat(61)); // 65 chars
    for bad in [
        "",
        ".exe",
        "chrome",
        "chrome.dll",
        "dir\\chrome.exe",
        "dir/chrome.exe",
        "C:chrome.exe",
        "chrome exe.exe",
        ".hidden.exe",
        long.as_str(),
    ] {
        assert!(
            names::validate_name(bad).is_err(),
            "should reject {:?}",
            bad
        );
    }
}

#[test]
fn validate_name_enforces_the_denylist_case_insensitively() {
    for bad in [
        "cmd.exe",
        "CMD.EXE",
        "explorer.exe",
        "powershell.exe",
        "regedit.exe",
        "AppLockerGate.exe",
        "applockerbroker.exe",
        "AppLockerElevator.exe",
    ] {
        assert!(
            names::validate_name(bad).is_err(),
            "must never be lockable: {}",
            bad
        );
    }
}

#[test]
fn backoff_schedule() {
    let expected = [
        (0, 0),
        (1, 1),
        (2, 2),
        (3, 4),
        (4, 8),
        (5, 16),
        (9, 256),
        (10, 300),
        (11, 300),
    ];
    for (count, secs) in expected {
        assert_eq!(store::backoff_secs(count), secs, "count={}", count);
    }
    assert_eq!(store::backoff_secs(u32::MAX), 300, "must not overflow");
}

#[test]
fn backoff_never_decreases_and_is_capped() {
    let mut prev = 0;
    for c in 0..100 {
        let b = store::backoff_secs(c);
        assert!(b >= prev, "backoff dropped at count {}", c);
        assert!(b <= 300);
        prev = b;
    }
}

#[test]
fn split_first_token_quoted_path_with_spaces() {
    let s = w("\"C:\\Program Files\\App\\a.exe\" --flag x");
    let (tok, rest) = util::split_first_token(&s);
    assert_eq!(
        String::from_utf16_lossy(&tok),
        "C:\\Program Files\\App\\a.exe"
    );
    assert_eq!(String::from_utf16_lossy(rest), " --flag x");
}

#[test]
fn split_first_token_unquoted_keeps_remainder_verbatim() {
    let s = w("notepad.exe  a b");
    let (tok, rest) = util::split_first_token(&s);
    assert_eq!(String::from_utf16_lossy(&tok), "notepad.exe");
    assert_eq!(String::from_utf16_lossy(rest), "  a b");
}

#[test]
fn split_first_token_skips_leading_whitespace() {
    let s = w("   \t x.exe y");
    let (tok, rest) = util::split_first_token(&s);
    assert_eq!(String::from_utf16_lossy(&tok), "x.exe");
    assert_eq!(String::from_utf16_lossy(rest), " y");
}

#[test]
fn split_first_token_edge_cases() {
    let inp = w("");
    let (tok, rest) = util::split_first_token(&inp);
    assert!(tok.is_empty() && rest.is_empty());

    let s = w("\"unterminated path");
    let (tok, rest) = util::split_first_token(&s);
    assert_eq!(String::from_utf16_lossy(&tok), "unterminated path");
    assert!(rest.is_empty());
}

#[test]
fn trim_start_only_trims_spaces_and_tabs() {
    let s = w(" \t  x  ");
    assert_eq!(String::from_utf16_lossy(util::trim_start(&s)), "x  ");
}
