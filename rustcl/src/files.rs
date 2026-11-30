//! Server folder preparation, config placeholders, crash dumps, log archiving.
use anyhow::{Context, Result};
use base64::Engine;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// server.properties keys the CloudBridge reads (v4 PocketMineServerProperties).
pub const SERVER_PROPERTIES: &[(&str, &str)] = &[
    ("language", "eng"), ("motd", "§b%name%"), ("server-port", "%server_port%"), ("server-portv6", "%server_portv6%"),
    ("server-ip", "%server_ip%"), ("server-ipv6", "::1"), ("enable-ipv6", "on"), ("white-list", "off"),
    ("max-players", "%max_players%"), ("gamemode", "SURVIVAL"), ("force-gamemode", "off"), ("hardcore", "off"),
    ("pvp", "on"), ("difficulty", "2"), ("generator-settings", ""), ("level-name", "world"), ("level-seed", ""),
    ("level-type", "DEFAULT"), ("enable-query", "on"), ("auto-save", "off"), ("view-distance", "16"),
    ("xbox-auth", "off"), ("server-uuid", "%uuid%"), ("server-name", "%name%"), ("template", "%template%"),
    ("cloud-address", "%address%"), ("cloud-port", "%port%"), ("network-encryption", "%encryption%"),
    ("cloud-language", "%language%"), ("cloud-path", "%cloud_path%"), ("server-timeout", "%timeout%"),
    ("auth-key", "%auth_key%"), ("packet-size-limit", "%packet_size_limit%"),
];

/// Top-level keys the proxy bridge reads from WaterdogPE's config.yml.
pub const PROXY_KEYS: &[(&str, &str)] = &[
    ("server-uuid", "%uuid%"), ("cloud-address", "%address%"), ("cloud-port", "%port%"), ("server-name", "%name%"),
    ("template", "%template%"), ("network-encryption", "%encryption%"), ("cloud-language", "%language%"),
    ("cloud-path", "%cloud_path%"), ("server-timeout", "%timeout%"), ("auth-key", "%auth_key%"),
    ("packet-size-limit", "%packet_size_limit%"),
];

pub const PROXY_CONFIG: &str = "listener:
  motd: \"%name%\"
  name: \"§bWaterdog§3PE\"
  priorities: []
  host: 0.0.0.0:%server_port%
  max_players: %max_players%
  forced_hosts: {}
  additional_ports: []
  join_handler: DefaultJoinHandler
  reconnect_handler: DefaultReconnectHandler
servers: {}
network_settings:
  connection_throttle: 10
  connection_throttle_time: 1000
  enable_ipv6: false
  max_user_mtu: 1400
  enable_cookies: true
  login_throttle: 2
  max_downstream_mtu: 1400
  connection_timeout: 15
permissions: {}
permissions_default: []
enable_debug: false
upstream_encryption: true
online_mode: true
use_login_extras: false
use_certificate_payload: true
replace_username_spaces: false
enable_query: true
prefer_fast_transfer: true
inject_proxy_commands: true
compression: zlib
upstream_compression_level: 6
downstream_compression_level: 2
enable_edu_features: true
enable_packs: true
overwrite_client_packs: false
force_server_packs: false
pack_cache_size: 16
default_idle_threads: -1
enable_statistics: true
enable_error_reporting: true
";

pub fn config_file(kind: &str) -> &'static str { if kind == "proxy" { "config.yml" } else { "server.properties" } }
pub fn log_file(kind: &str) -> &'static str { if kind == "proxy" { "logs/server.log" } else { "server.log" } }
/// Files copied back into the template on save (v4 savable files).
pub fn savable(kind: &str) -> &'static [&'static str] {
    if kind == "proxy" { &["logs", "packs", "lang.ini"] } else {
        &["crashdumps", "log_archive", "players", "plugin_data", "resource_packs", "virions", "worlds", "pocketmine.yml",
          "banned-ips.txt", "banned-players.txt", "ops.txt", "plugin_list.yml", "server.log", "white-list.txt"]
    }
}

/// Appends missing `key<sep>value` lines and replaces `%placeholders%`.
pub fn fill_and_replace(text: &str, defaults: &[(&str, &str)], sep: &str, vars: &[(String, String)]) -> String {
    let mut out = text.to_string();
    if !out.is_empty() && !out.ends_with('\n') { out.push('\n'); }
    let key_sep = sep.trim_end();
    for (k, v) in defaults {
        let prefix = format!("{k}{key_sep}");
        if !out.lines().any(|l| l.starts_with(&prefix)) {
            out.push_str(&format!("{k}{sep}{v}\n"));
        }
    }
    for (k, v) in vars { out = out.replace(k, v); }
    out
}

/// Writes the global template defaults on startup, adding keys missing from an older file.
pub fn write_global_defaults(global: &dyn Fn(&str) -> PathBuf) -> Result<()> {
    let props = global("server").join("server.properties");
    let text = fs::read_to_string(&props).unwrap_or_default();
    fs::write(&props, fill_and_replace(&text, SERVER_PROPERTIES, "=", &[]))?;
    let proxy = global("proxy").join("config.yml");
    let text = fs::read_to_string(&proxy).unwrap_or_else(|_| PROXY_CONFIG.to_string());
    fs::write(&proxy, fill_and_replace(&text, PROXY_KEYS, ": ", &[]))?;
    Ok(())
}

pub struct PrepareJob {
    pub kind: String,
    pub server_path: PathBuf,
    pub global_path: PathBuf,
    pub template_path: PathBuf,
    pub group_path: Option<PathBuf>,
    pub is_static: bool,
    pub copy_sources: bool,
    pub vars: Vec<(String, String)>,
}

impl PrepareJob {
    pub fn run(&self) -> Result<()> {
        archive_log(&self.server_path, &self.kind, &self.template_path);
        if self.server_path.exists() && !self.is_static {
            fs::remove_dir_all(&self.server_path).context("remove old server folder")?;
        }
        copy_dir(&self.global_path, &self.server_path, &[])?;
        if self.copy_sources {
            if let Some(g) = &self.group_path { copy_dir(g, &self.server_path, &[])?; }
            copy_dir(&self.template_path, &self.server_path, &["cloud_log_archive"])?;
        }
        let file = self.server_path.join(config_file(&self.kind));
        if !self.copy_sources { fs::copy(self.global_path.join(config_file(&self.kind)), &file)?; }
        let text = fs::read_to_string(&file).unwrap_or_default();
        let (defaults, sep) = if self.kind == "proxy" { (PROXY_KEYS, ": ") } else { (SERVER_PROPERTIES, "=") };
        fs::write(&file, fill_and_replace(&text, defaults, sep, &self.vars))?;
        // A log saved into the template must not be inherited by the new server (v4 does the same).
        let _ = fs::remove_file(self.server_path.join(log_file(&self.kind)));
        Ok(())
    }
}

pub fn copy_dir(src: &Path, dst: &Path, skip: &[&str]) -> Result<()> {
    fs::create_dir_all(dst)?;
    if !src.exists() { return Ok(()); }
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if skip.iter().any(|s| name == *s) { continue; }
        let target = dst.join(&name);
        if entry.file_type()?.is_dir() { copy_dir(&entry.path(), &target, &[])?; } else { fs::copy(entry.path(), target)?; }
    }
    Ok(())
}

/// Copies the server's log into `<template>/cloud_log_archive/` and deletes it.
pub fn archive_log(server_path: &Path, kind: &str, template_path: &Path) {
    let log = server_path.join(log_file(kind));
    if !log.exists() { return; }
    let dir = template_path.join("cloud_log_archive");
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
    let _ = fs::create_dir_all(&dir).and_then(|_| fs::copy(&log, dir.join(format!("{stamp}_server.log"))));
    let _ = fs::remove_file(log);
}

/// Copies the savable files of a server back into its template. Each item (each world separately) is copied
/// to a staging path first and only replaces the template's copy when every file copied, so a file the running
/// server keeps locked (Windows: LevelDB, server.log) never leaves a half-copied world. Returns skipped items.
pub fn save_to_template(server_path: &Path, kind: &str, template_path: &Path) -> Result<Vec<String>> {
    let mut items: Vec<String> = vec![];
    for f in savable(kind) {
        let src = server_path.join(f);
        match fs::read_dir(&src) {
            Ok(worlds) if *f == "worlds" => items.extend(worlds.flatten().map(|w| format!("worlds/{}", w.file_name().to_string_lossy()))),
            _ if src.exists() => items.push(f.to_string()),
            _ => {}
        }
    }
    let mut skipped = vec![];
    for item in items {
        let (src, dst) = (server_path.join(&item), template_path.join(&item));
        let staging = template_path.join(format!("{item}.saving"));
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_file(&staging);
        let copied = if src.is_dir() { copy_dir(&src, &staging, &[]).is_ok() } else {
            fs::create_dir_all(staging.parent().unwrap_or(template_path)).is_ok() && fs::copy(&src, &staging).is_ok()
        };
        if copied {
            let _ = if dst.is_dir() { fs::remove_dir_all(&dst) } else { fs::remove_file(&dst) };
            fs::rename(&staging, &dst)?;
        } else {
            let _ = if staging.is_dir() { fs::remove_dir_all(&staging) } else { fs::remove_file(&staging) };
            skipped.push(item);
        }
    }
    Ok(skipped)
}

/// PocketMine crash dump written in the last 60 s: base64(zlib(json)) between the BEGIN/END markers.
pub fn read_crash(server_path: &Path) -> Option<Value> {
    let recent = SystemTime::now() - Duration::from_secs(60);
    fs::read_dir(server_path.join("crashdumps")).ok()?.flatten().find_map(|e| {
        let path = e.path();
        let fresh = e.metadata().ok()?.modified().ok()? >= recent;
        if !fresh || path.extension()? != "log" { return None; }
        parse_crash(&fs::read_to_string(path).ok()?)
    })
}

pub fn parse_crash(text: &str) -> Option<Value> {
    let start = text.find("===BEGIN CRASH DUMP===")? + "===BEGIN CRASH DUMP===".len();
    let end = text[start..].find("===END CRASH DUMP===")? + start;
    let b64: String = text[start..end].split_whitespace().collect();
    let zipped = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let mut json = Vec::new();
    flate2::read::ZlibDecoder::new(&zipped[..]).read_to_end(&mut json).ok()?;
    serde_json::from_slice(&json).ok()
}

/// Human-readable crash report like v4's CrashChecker::writeCrashFile.
pub fn crash_report(c: &Value) -> String {
    let e = &c["error"];
    let code = c["code"].as_object().map(|m| m.iter().map(|(k, v)| format!("[{k}] {}", v.as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n")).unwrap_or_default();
    let trace = c["trace"].as_array().map(|t| t.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n")).unwrap_or_default();
    let mut msg = e["message"].as_str().unwrap_or("Unknown error").to_string();
    msg.truncate(256);
    format!(
        "Exception Class: {}\nError: {msg}\nFile: {}\nLine: {}\nPlugin involved: {}\nPlugin: {}\nCode: \n{code}\n\nTrace: \n{trace}\nServer Uptime: {}\nServer Git Commit: {}\n",
        e["type"].as_str().unwrap_or("?"), e["file"].as_str().unwrap_or("?"), e["line"], c["plugin_involvement"].as_str().unwrap_or("?"),
        c["plugin"].as_str().unwrap_or("?"), c["uptime"], c["general"]["git"].as_str().unwrap_or("?")
    )
}

/// Last `n` lines of a text file.
pub fn tail(path: &Path, n: usize) -> Vec<String> {
    let text = fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].iter().map(|s| s.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn fills_missing_keys_and_replaces() {
        let vars = vec![("%server_port%".into(), "40001".into()), ("%auth_key%".into(), "k".into())];
        let out = fill_and_replace("server-port=%server_port%\nmotd=hi", &[("server-port", "x"), ("auth-key", "%auth_key%")], "=", &vars);
        assert_eq!(out, "server-port=40001\nmotd=hi\nauth-key=k\n");
        let y = fill_and_replace("host: 0.0.0.0:%server_port%\n", &[("auth-key", "%auth_key%")], ": ", &vars);
        assert_eq!(y, "host: 0.0.0.0:40001\nauth-key: k\n");
    }

    #[test]
    fn parses_pocketmine_crash_dump() {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(br##"{"error":{"type":"Error","message":"boom","file":"a.php","line":3},"trace":["#0 x"]}"##).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(z.finish().unwrap());
        let text = format!("junk\n===BEGIN CRASH DUMP===\n{}\n{}\n===END CRASH DUMP===\n", &b64[..10], &b64[10..]);
        let c = parse_crash(&text).unwrap();
        assert_eq!(c["error"]["message"], "boom");
        assert!(crash_report(&c).contains("Trace: \n#0 x"));
    }

    #[test]
    fn save_replaces_whole_worlds() {
        let base = std::env::temp_dir().join(format!("rustcl-save-{}", uuid::Uuid::new_v4().simple()));
        let (srv, tpl) = (base.join("srv"), base.join("tpl"));
        fs::create_dir_all(srv.join("worlds/w1")).unwrap();
        fs::create_dir_all(tpl.join("worlds/w1")).unwrap();
        fs::write(srv.join("worlds/w1/new.ldb"), "n").unwrap();
        fs::write(srv.join("ops.txt"), "me").unwrap();
        fs::write(tpl.join("worlds/w1/old.ldb"), "o").unwrap();
        assert!(save_to_template(&srv, "server", &tpl).unwrap().is_empty());
        assert!(tpl.join("worlds/w1/new.ldb").exists() && !tpl.join("worlds/w1/old.ldb").exists());
        assert!(tpl.join("ops.txt").exists() && !tpl.join("worlds/w1.saving").exists());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn prepare_copies_and_configures() {
        let base = std::env::temp_dir().join(format!("rustcl-test-{}", uuid::Uuid::new_v4().simple()));
        let (global, tpl) = (base.join("global"), base.join("tpl"));
        fs::create_dir_all(global.join("plugins")).unwrap();
        fs::create_dir_all(tpl.join("cloud_log_archive")).unwrap();
        fs::write(global.join("plugins/CloudBridge.phar"), "x").unwrap();
        fs::write(global.join("server.properties"), "server-port=%server_port%\n").unwrap();
        fs::write(tpl.join("ops.txt"), "me").unwrap();
        let job = PrepareJob {
            kind: "server".into(), server_path: base.join("srv"), global_path: global, template_path: tpl, group_path: None,
            is_static: false, copy_sources: true, vars: vec![("%server_port%".into(), "40000".into())],
        };
        job.run().unwrap();
        let props = fs::read_to_string(base.join("srv/server.properties")).unwrap();
        assert!(props.starts_with("server-port=40000\n") && props.contains("auth-key=%auth_key%"));
        assert!(base.join("srv/plugins/CloudBridge.phar").exists() && base.join("srv/ops.txt").exists());
        assert!(!base.join("srv/cloud_log_archive").exists());
        let _ = fs::remove_dir_all(base);
    }
}
