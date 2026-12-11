use std::path::PathBuf;

pub fn install_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_default()
}

pub fn program_data() -> PathBuf {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
    PathBuf::from(base).join("AppLocker")
}

pub fn secure_dir() -> PathBuf {
    program_data().join("secure")
}

pub fn state_dir() -> PathBuf {
    program_data().join("state")
}

pub fn rules_path() -> PathBuf {
    install_dir().join("applocker.conf")
}

pub fn gate_exe() -> PathBuf {
    install_dir().join("AppLockerGate.exe")
}

pub fn broker_exe() -> PathBuf {
    install_dir().join("AppLockerBroker.exe")
}

pub fn elevator_exe() -> PathBuf {
    install_dir().join("AppLockerElevator.exe")
}
