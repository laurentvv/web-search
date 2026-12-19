use std::env;
pub fn key(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}
pub struct Config {
    pub host: String,
    pub port: u16,
    pub search: i64,
    pub read: i64,
    pub timeout: u64,
    pub cooldown: u64,
}
fn number(name: &str, default: u64, max: u64) -> Result<u64, String> {
    match key(name) {
        None => Ok(default),
        Some(s) => s
            .parse()
            .ok()
            .filter(|n| (1..=max).contains(n))
            .ok_or_else(|| format!("{name} must be 1..={max}")),
    }
}
impl Config {
    pub fn load() -> Result<Self, String> {
        Ok(Self {
            host: key("HOST").unwrap_or_else(|| "127.0.0.1".into()),
            port: number("PORT", 8787, 65535)? as u16,
            search: number("CACHE_SEARCH_TTL_HOURS", 24, 876000)? as i64 * 3600,
            read: number("CACHE_READ_TTL_HOURS", 72, 876000)? as i64 * 3600,
            timeout: number("TIMEOUT_SECONDS", 10, 300)?,
            cooldown: number("PROVIDER_COOLDOWN_SECONDS", 300, 86400)?,
        })
    }
}
