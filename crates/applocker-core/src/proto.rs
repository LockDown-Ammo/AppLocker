pub const PIPE_NAME: &str = r"\\.\pipe\AppLockerBroker";
pub const SERVICE_NAME: &str = "AppLockerBroker";
pub const MAX_LINE: usize = 2048;

pub fn hex_encode(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || s.len() > 1024 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}
