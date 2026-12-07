//! storage/config.json, storage/server_settings.yml, storage/log_settings.yml (v4 key names).
use anyhow::{Context, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct MainConfig {
    pub cloud_name: String,
    /// Look for a newer RustCL on GitHub releases at startup.
    pub check_updates: bool,
    pub network: Network,
    pub http_server: HttpServer,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Network {
    pub address: String,
    pub port: u16,
    pub encryption: bool,
    pub packet_size_limit: usize,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct HttpServer {
    pub enabled: bool,
    pub address: String,
    pub port: u16,
    #[serde(rename = "auth-key")]
    pub auth_key: String,
}

impl Default for MainConfig {
    fn default() -> Self {
        Self { cloud_name: "main-cloud".into(), check_updates: true, network: Network::default(), http_server: HttpServer::default() }
    }
}
impl Default for Network {
    fn default() -> Self { Self { address: "127.0.0.1".into(), port: 3656, encryption: true, packet_size_limit: 10 * 1024 * 1024 } }
}
impl Default for HttpServer {
    fn default() -> Self { Self { enabled: true, address: "127.0.0.1".into(), port: 8000, auth_key: random_key(10) } }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Kinds<T> {
    pub server: T,
    pub proxy: T,
}
impl<T> Kinds<T> {
    pub fn get(&self, kind: &str) -> &T { if kind == "proxy" { &self.proxy } else { &self.server } }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct PortRange {
    pub start: u16,
    pub end: u16,
    #[serde(rename = "random-ports")]
    pub random: bool,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerSettings {
    pub start_commands: Kinds<String>,
    pub server_timeouts: Kinds<u64>,
    pub server_port_ranges: Kinds<PortRange>,
    /// PHP binary archive for PocketMine (zip on Windows, tar.gz on Linux).
    pub binaries: BTreeMap<String, String>,
    /// Download URLs of the server software. An empty `server` uses the Axolotl-PM phar bundled in RustCL.
    pub software: Kinds<String>,
}

impl Default for ServerSettings {
    fn default() -> Self {
        let (php_cmd, php_url) = if cfg!(windows) {
            ("%BINARY_PATH%bin/php/php.exe", "") // Windows always uses the PHP bundled in the exe
        } else {
            ("%BINARY_PATH%bin/php7/bin/php", "https://github.com/pmmp/PHP-Binaries/releases/latest/download/PHP-8.4-Linux-x86_64-PM5.tar.gz")
        };
        Self {
            start_commands: Kinds {
                server: format!("{php_cmd} %SOFTWARE_PATH%PocketMine-MP.phar --no-wizard"),
                proxy: "java -jar %SOFTWARE_PATH%Waterdog.jar".into(),
            },
            server_timeouts: Kinds { server: 15, proxy: 20 },
            server_port_ranges: Kinds {
                server: PortRange { start: 40000, end: 65535, random: true },
                proxy: PortRange { start: 19132, end: 20000, random: false },
            },
            binaries: BTreeMap::from([("server".into(), php_url.into())]),
            software: Kinds {
                server: String::new(),
                proxy: "https://github.com/WaterdogPE/WaterdogPE/releases/download/latest/Waterdog.jar".into(),
            },
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct LogSettings {
    pub debug_mode: bool,
    pub discord_webhook: Webhook,
    pub player_logs: BTreeMap<String, Channels>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Webhook {
    pub enabled: bool,
    #[serde(rename = "webhook-url")]
    pub url: String,
    pub notifications: BTreeMap<String, bool>,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
pub struct Channels {
    pub console: bool,
    pub in_game: bool,
}

impl Default for Webhook {
    fn default() -> Self {
        let n = ["crashed_servers", "timed_out_servers", "failed_server_starts", "failed_player_joins", "player_kicks"];
        Self { enabled: false, url: "your-discord-webhook-url".into(), notifications: n.iter().map(|k| (k.to_string(), true)).collect() }
    }
}

impl Default for LogSettings {
    fn default() -> Self {
        let c = ["connection_lifecycle", "failed_joins", "kicks", "server_switched"];
        Self {
            debug_mode: false,
            discord_webhook: Webhook::default(),
            player_logs: c.iter().map(|k| (k.to_string(), Channels { console: true, in_game: true })).collect(),
        }
    }
}

impl LogSettings {
    fn category(kind: &str) -> Option<&'static str> {
        Some(match kind {
            "PLAYER_JOINED" | "PLAYER_LEFT" => "connection_lifecycle",
            "PLAYER_JOIN_FAILED" => "failed_joins",
            "PLAYER_KICKED" => "kicks",
            "PLAYER_SWITCHED_SERVER" => "server_switched",
            _ => return None,
        })
    }
    fn channels(&self, kind: &str) -> Channels {
        Self::category(kind).and_then(|c| self.player_logs.get(c).copied()).unwrap_or(Channels { console: true, in_game: true })
    }
    pub fn can_log(&self, kind: &str) -> bool { self.channels(kind).console }
    pub fn can_notify(&self, kind: &str) -> bool { self.channels(kind).in_game }
    pub fn can_webhook(&self, kind: &str) -> bool {
        let key = match kind {
            "SERVER_CRASHED" => "crashed_servers",
            "SERVER_TIMED_OUT" | "SERVER_STOP_TIMED_OUT" => "timed_out_servers",
            "SERVER_START_FAILED" => "failed_server_starts",
            "PLAYER_JOIN_FAILED" => "failed_player_joins",
            "PLAYER_KICKED" => "player_kicks",
            _ => return false,
        };
        let w = &self.discord_webhook;
        w.enabled && w.url.starts_with("http") && w.notifications.get(key).copied().unwrap_or(true)
    }
}

/// Loads a config (missing keys take defaults) and writes it back so new keys show up in the file.
pub fn load<T: Default + Serialize + DeserializeOwned>(path: &Path) -> Result<T> {
    let yaml = path.extension().is_some_and(|e| e == "yml");
    let value: T = if path.exists() {
        let text = std::fs::read_to_string(path)?;
        let parsed = if yaml { serde_yaml::from_str(&text).map_err(anyhow::Error::from) } else { serde_json::from_str(&text).map_err(anyhow::Error::from) };
        parsed.with_context(|| format!("invalid config file {}", path.display()))?
    } else {
        T::default()
    };
    save(path, &value)?;
    Ok(value)
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let yaml = path.extension().is_some_and(|e| e == "yml");
    let text = if yaml { serde_yaml::to_string(value)? } else { serde_json::to_string_pretty(value)? };
    std::fs::write(path, text)?;
    Ok(())
}

pub fn random_key(len: usize) -> String {
    let mut s = String::new();
    while s.len() < len { s.push_str(&uuid::Uuid::new_v4().simple().to_string()); }
    s.truncate(len);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_keys_get_defaults() {
        let c: MainConfig = serde_json::from_str(r#"{"cloudName":"x","network":{"port":1}}"#).unwrap();
        assert_eq!(c.cloud_name, "x");
        assert_eq!(c.network.port, 1);
        assert!(c.network.encryption);
        assert_eq!(c.http_server.port, 8000);
        let s: ServerSettings = serde_yaml::from_str("serverTimeouts:\n  server: 30\n  proxy: 40\n").unwrap();
        assert_eq!(*s.server_timeouts.get("server"), 30);
        assert_eq!(s.server_port_ranges.get("proxy").start, 19132);
    }

    #[test]
    fn log_categories() {
        let mut l = LogSettings::default();
        l.player_logs.get_mut("kicks").unwrap().in_game = false;
        assert!(!l.can_notify("PLAYER_KICKED"));
        assert!(l.can_notify("SERVER_CRASHED"));
        assert!(!l.can_webhook("SERVER_CRASHED"));
    }
}
