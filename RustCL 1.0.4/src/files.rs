//! Server folder preparation, config placeholders, crash dumps, log archiving.
use anyhow::{Context, Result};
use base64::Engine;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Default server.properties; the cloud-* keys are what RustBridge reads.
pub const SERVER_PROPERTIES: &[(&str, &str)] = &[
    ("language", "eng"), ("motd", "§b%name%"), ("server-port", "%server_port%"), ("server-portv6", "%server_portv6%"),
    ("server-ip", "%server_ip%"), ("transfer-address", "127.0.0.1"), ("server-ipv6", "::1"), ("enable-ipv6", "on"), ("white-list", "off"),
    ("max-players", "%max_players%"), ("gamemode", "SURVIVAL"), ("force-gamemode", "off"), ("hardcore", "off"),
    ("pvp", "on"), ("difficulty", "2"), ("generator-settings", ""), ("level-name", "world"), ("level-seed", ""),
    ("level-type", "DEFAULT"), ("enable-query", "on"), ("auto-save", "off"), ("view-distance", "16"),
    ("xbox-auth", "off"), ("server-uuid", "%uuid%"), ("server-name", "%name%"), ("template", "%template%"),
    ("cloud-address", "%address%"), ("cloud-port", "%port%"), ("network-encryption", "%encryption%"),
    ("server-timeout", "%timeout%"),
    ("auth-key", "%auth_key%"), ("packet-size-limit", "%packet_size_limit%"),
];

/// Top-level keys RustBridge reads from WaterdogPE's config.yml.
pub const PROXY_KEYS: &[(&str, &str)] = &[
    ("server-uuid", "%uuid%"), ("cloud-address", "%address%"), ("cloud-port", "%port%"), ("server-name", "%name%"),
    ("template", "%template%"), ("network-encryption", "%encryption%"),
    ("server-timeout", "%timeout%"), ("auth-key", "%auth_key%"),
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
    /// Proxies only: the PocketMine resource_packs/ folders whose packs the proxy sends to players.
    pub pack_sources: Vec<PathBuf>,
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
        // plugins/ and resource_packs/ always mirror global + group + template, also on static servers, so a file
        // removed from the template is gone on the next start.
        // Keep the template's own resource_packs.yml listing what is in its folder, like PocketMine's.
        if self.kind == "server" { let _ = write_pack_list(&self.template_path.join("resource_packs")); }
        for dir in content_dirs(&self.kind) {
            let _ = fs::create_dir_all(self.template_path.join(dir));
            let target = self.server_path.join(dir);
            if target.exists() { fs::remove_dir_all(&target).with_context(|| format!("clear {}", target.display()))?; }
            copy_dir(&self.global_path.join(dir), &target, &[])?;
            if let Some(g) = &self.group_path { copy_dir(&g.join(dir), &target, &[])?; }
            copy_dir(&self.template_path.join(dir), &target, &[])?;
        }
        if self.kind == "server" { write_pack_list(&self.server_path.join("resource_packs"))?; }
        if self.kind == "proxy" { self.proxy_packs()?; }
        Ok(())
    }

    /// Behind WaterdogPE, players only get the packs the proxy sends when they join, never a sub-server's.
    /// So the proxy gets every PocketMine template's packs in its packs/ folder, and forces them when any
    /// template's resource_packs.yml has force_resources: true.
    fn proxy_packs(&self) -> Result<()> {
        let target = self.server_path.join("packs");
        fs::create_dir_all(&target)?;
        let mut force = false;
        for src in &self.pack_sources {
            if !src.is_dir() { continue; }
            let _ = write_pack_list(src);
            let list: serde_yaml::Value = fs::read_to_string(src.join("resource_packs.yml")).ok().and_then(|t| serde_yaml::from_str(&t).ok()).unwrap_or_default();
            force |= list["force_resources"].as_bool().unwrap_or(false);
            for pack in list["resource_stack"].as_sequence().into_iter().flatten().filter_map(|v| v.as_str()) {
                let from = src.join(pack);
                if !safe_name(pack) || !from.exists() { continue; }
                if from.is_dir() { copy_dir(&from, &target.join(pack), &[])?; } else { fs::copy(&from, target.join(pack))?; }
            }
        }
        if force {
            let file = self.server_path.join("config.yml");
            let text = fs::read_to_string(&file)?;
            fs::write(&file, text.replace("force_server_packs: false", "force_server_packs: true"))?;
        }
        Ok(())
    }
}

/// Folders a template controls completely: `plugins/` for both kinds, `resource_packs/` for PocketMine.
pub fn content_dirs(kind: &str) -> &'static [&'static str] {
    if kind == "proxy" { &["plugins"] } else { &["plugins", "resource_packs"] }
}

/// The folders users drop content into: plugins, packs and (servers only) worlds.
/// worlds/ is not mirrored like content_dirs, so static servers keep their own worlds.
pub fn make_template_dirs(path: &Path, kind: &str) {
    let worlds: &[&str] = if kind == "proxy" { &[] } else { &["worlds"] };
    for dir in content_dirs(kind).iter().chain(worlds) { let _ = fs::create_dir_all(path.join(dir)); }
    if kind != "proxy" { let _ = write_pack_list(&path.join("resource_packs")); }
}

const PACK_LIST_HEADER: &str = "# Resource packs of this folder, like PocketMine-MP's resource_packs.yml.
# Drop .zip or .mcpack packs (or unzipped pack folders) here; RustCL adds them to resource_stack on the next start.
# To drop a pack, delete its file.
# resource_stack: the packs players get, the first one has the highest priority. Reorder the lines to change it.
# force_resources: true makes players accept the packs before they can join.
# With a WaterdogPE proxy, players get the packs from the proxy when they connect, so the proxy sends the packs of
# every template, and forces them when any template sets force_resources: true.
";

/// Lists every pack in `dir` (.zip, .mcpack or a folder) in its resource_packs.yml, so PocketMine loads them.
/// Packs already listed keep their order; `force_resources` from a template's own file is kept.
pub fn write_pack_list(dir: &Path) -> Result<()> {
    let file = dir.join("resource_packs.yml");
    let old: serde_yaml::Value = fs::read_to_string(&file).ok().and_then(|t| serde_yaml::from_str(&t).ok()).unwrap_or_default();
    let force = old["force_resources"].as_bool().unwrap_or(false);
    let mut found: Vec<String> = fs::read_dir(dir)?.flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().to_string();
        let lower = name.to_lowercase();
        (e.path().is_dir() || lower.ends_with(".zip") || lower.ends_with(".mcpack")).then_some(name)
    }).collect();
    found.sort();
    let listed: Vec<String> = old["resource_stack"].as_sequence().map(|s| s.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
    let mut stack: Vec<String> = listed.into_iter().filter(|p| found.contains(p)).collect();
    for p in found { if !stack.contains(&p) { stack.push(p); } }
    let yaml = serde_yaml::to_string(&serde_json::json!({ "force_resources": force, "resource_stack": stack }))?;
    let text = format!("{PACK_LIST_HEADER}{yaml}");
    if fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) { fs::write(&file, text)?; }
    Ok(())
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

/// Template folders the web panel can list, upload into and delete from.
pub fn editable_dirs(kind: &str) -> &'static [&'static str] {
    if kind == "proxy" { &["plugins"] } else { &["plugins", "resource_packs", "worlds"] }
}

/// A plain file or folder name from the web panel; never a path, so nothing outside the template can be touched.
pub fn safe_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 200 && !name.starts_with('.') && !name.contains(['/', '\\', ':', '\0'])
}

fn size_of(path: &Path) -> u64 {
    if path.is_dir() { fs::read_dir(path).map(|d| d.flatten().map(|e| size_of(&e.path())).sum()).unwrap_or(0) } else { fs::metadata(path).map(|m| m.len()).unwrap_or(0) }
}

/// Entries of a template folder for the web panel, folders first.
pub fn list_entries(dir: &Path) -> Vec<Value> {
    let mut items: Vec<(bool, String, u64)> = fs::read_dir(dir).map(|d| d.flatten()
        .map(|e| (e.path().is_dir(), e.file_name().to_string_lossy().to_string(), size_of(&e.path())))
        .filter(|(_, n, _)| !n.starts_with('.') && n != "resource_packs.yml")
        .collect()).unwrap_or_default();
    items.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.to_lowercase().cmp(&b.1.to_lowercase())));
    items.into_iter().map(|(folder, name, size)| serde_json::json!({ "name": name, "folder": folder, "size": size })).collect()
}

/// Stores an upload in a template folder. Worlds come as a .zip of the world folder and are unpacked.
/// Returns the name of what was added.
pub fn add_entry(dir: &Path, worlds: bool, name: &str, bytes: &[u8]) -> Result<String> {
    fs::create_dir_all(dir)?;
    if !worlds {
        let part = dir.join(format!(".{name}.part"));
        fs::write(&part, bytes)?;
        fs::rename(&part, dir.join(name))?;
        return Ok(name.to_string());
    }
    let stem = name.strip_suffix(".zip").or_else(|| name.strip_suffix(".ZIP")).context("upload a world as a .zip of its folder")?;
    let staging = dir.join(format!(".upload-{}", uuid::Uuid::new_v4().simple()));
    let res = (|| -> Result<String> {
        // extract() refuses entries whose path would land outside `staging`.
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).context("not a valid .zip")?.extract(&staging)?;
        let (root, world) = if staging.join("level.dat").exists() {
            (staging.clone(), stem.to_string())
        } else {
            let mut found = fs::read_dir(&staging)?.flatten().filter(|e| e.path().join("level.dat").exists());
            let e = found.next().context("no level.dat found; zip the world folder itself")?;
            (e.path(), e.file_name().to_string_lossy().to_string())
        };
        anyhow::ensure!(safe_name(&world), "invalid world name {world}");
        let target = dir.join(&world);
        if target.exists() { fs::remove_dir_all(&target)?; }
        fs::rename(&root, &target)?;
        Ok(world)
    })();
    let _ = fs::remove_dir_all(&staging);
    res
}

/// Deletes a file or folder from a template folder. Returns false when it did not exist.
pub fn remove_entry(path: &Path) -> Result<bool> {
    if path.is_dir() { fs::remove_dir_all(path)?; } else if path.exists() { fs::remove_file(path)?; } else { return Ok(false); }
    Ok(true)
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
        fs::write(global.join("plugins/RustBridge.phar"), "x").unwrap();
        fs::write(global.join("server.properties"), "server-port=%server_port%\n").unwrap();
        fs::write(tpl.join("ops.txt"), "me").unwrap();
        let job = PrepareJob {
            kind: "server".into(), server_path: base.join("srv"), global_path: global, template_path: tpl, group_path: None,
            is_static: false, copy_sources: true, vars: vec![("%server_port%".into(), "40000".into())], pack_sources: vec![],
        };
        job.run().unwrap();
        let props = fs::read_to_string(base.join("srv/server.properties")).unwrap();
        assert!(props.starts_with("server-port=40000\n") && props.contains("auth-key=%auth_key%"));
        assert!(base.join("srv/plugins/RustBridge.phar").exists() && base.join("srv/ops.txt").exists());
        assert!(!base.join("srv/cloud_log_archive").exists());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn static_server_mirrors_template_plugins_and_packs() {
        let base = std::env::temp_dir().join(format!("rustcl-test-{}", uuid::Uuid::new_v4().simple()));
        let (global, tpl, srv) = (base.join("global"), base.join("tpl"), base.join("srv"));
        for d in [global.join("plugins"), tpl.join("plugins"), tpl.join("resource_packs/folder_pack"), srv.join("plugins")] { fs::create_dir_all(d).unwrap(); }
        fs::write(global.join("plugins/RustBridge.phar"), "x").unwrap();
        fs::write(global.join("server.properties"), "").unwrap();
        fs::write(tpl.join("plugins/Kits.phar"), "k").unwrap();
        fs::write(tpl.join("resource_packs/b.mcpack"), "p").unwrap();
        fs::write(tpl.join("resource_packs/a.zip"), "p").unwrap();
        fs::write(tpl.join("resource_packs/resource_packs.yml"), "force_resources: true\nresource_stack: [b.mcpack, gone.zip]\n").unwrap();
        fs::write(srv.join("plugins/Removed.phar"), "old").unwrap();
        let job = PrepareJob {
            kind: "server".into(), server_path: srv.clone(), global_path: global, template_path: tpl.clone(), group_path: None,
            is_static: true, copy_sources: false, vars: vec![], pack_sources: vec![],
        };
        job.run().unwrap();
        assert!(srv.join("plugins/RustBridge.phar").exists() && srv.join("plugins/Kits.phar").exists());
        assert!(!srv.join("plugins/Removed.phar").exists());
        let packs: serde_yaml::Value = serde_yaml::from_str(&fs::read_to_string(srv.join("resource_packs/resource_packs.yml")).unwrap()).unwrap();
        assert_eq!(packs["force_resources"].as_bool(), Some(true));
        let stack: Vec<&str> = packs["resource_stack"].as_sequence().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(stack, ["b.mcpack", "a.zip", "folder_pack"]);
        // The template's own file now lists its packs too, with the explanation on top.
        let own = fs::read_to_string(tpl.join("resource_packs/resource_packs.yml")).unwrap();
        assert!(own.starts_with("# Resource packs") && own.contains("a.zip") && !own.contains("gone.zip"));

        // A proxy gets the PocketMine packs and forces them, since the template forces its packs.
        let (pglobal, ptpl, proxy) = (base.join("pglobal"), base.join("ptpl"), base.join("proxy"));
        fs::create_dir_all(pglobal.join("plugins")).unwrap();
        fs::write(pglobal.join("config.yml"), PROXY_CONFIG).unwrap();
        let job = PrepareJob {
            kind: "proxy".into(), server_path: proxy.clone(), global_path: pglobal, template_path: ptpl, group_path: None,
            is_static: false, copy_sources: true, vars: vec![], pack_sources: vec![tpl.join("resource_packs"), base.join("missing")],
        };
        job.run().unwrap();
        assert!(proxy.join("packs/a.zip").exists() && proxy.join("packs/b.mcpack").exists() && proxy.join("packs/folder_pack").is_dir());
        assert!(fs::read_to_string(proxy.join("config.yml")).unwrap().contains("force_server_packs: true"));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn template_editor_uploads_and_deletes() {
        let dir = std::env::temp_dir().join(format!("rustcl-editor-{}", uuid::Uuid::new_v4().simple()));
        let worlds = dir.join("worlds");
        // A zip holding MyWorld/level.dat unpacks to worlds/MyWorld.
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            z.start_file("MyWorld/level.dat", zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, b"x").unwrap();
            z.finish().unwrap();
        }
        assert_eq!(add_entry(&worlds, true, "upload.zip", buf.get_ref()).unwrap(), "MyWorld");
        assert!(worlds.join("MyWorld/level.dat").exists());
        assert!(add_entry(&worlds, true, "plain.phar", b"x").is_err());
        assert!(add_entry(&worlds, true, "bad.zip", b"not a zip").is_err());
        assert_eq!(fs::read_dir(&worlds).unwrap().count(), 1, "staging folders are cleaned up");
        add_entry(&dir.join("plugins"), false, "Test.phar", b"abc").unwrap();
        assert_eq!(list_entries(&dir.join("plugins"))[0]["size"], 3);
        assert!(remove_entry(&worlds.join("MyWorld")).unwrap() && !worlds.join("MyWorld").exists());
        assert!(!remove_entry(&worlds.join("MyWorld")).unwrap());
        for bad in ["", "..", ".hidden", "a/b", "a\\b", "C:x"] { assert!(!safe_name(bad), "{bad}"); }
        assert!(safe_name("My World.zip"));
        let _ = fs::remove_dir_all(&dir);
    }
}
