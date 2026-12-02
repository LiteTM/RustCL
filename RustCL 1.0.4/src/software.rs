//! Installs PocketMine (bundled), WaterdogPE, the PHP binary and the RustBridge plugins the first time a template type starts.
use crate::paths;
use anyhow::{bail, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());

/// Axolotl-PM, used for every PocketMine server unless `software.server` in server_settings.yml names a download URL.
const POCKETMINE: &[u8] = include_bytes!("../bundled/PocketMine-MP.phar");
const BRIDGE_SERVER: &[u8] = include_bytes!("../bundled/RustBridge.phar");
/// RustBridge without /hub and /lobby, installed while hub_command_module is off.
const BRIDGE_SERVER_LBF: &[u8] = include_bytes!("../bundled/RustBridgeLBF.phar");
const BRIDGE_PROXY: &[u8] = include_bytes!("../bundled/RustBridge.jar");
/// PHP 8.4 for every PocketMine server on Windows (with ext-webrtc, so Axolotl's NetherNet transport works).
#[cfg(windows)]
const PHP: &[u8] = include_bytes!("../bundled/php-windows.zip");

/// Where `%BINARY_PATH%` points. The bundled PHP gets a folder per RustCL version, so an update never touches a PHP
/// that running servers still use.
pub fn binary_dir(kind: &str) -> PathBuf {
    if cfg!(windows) && kind == "server" { paths::binaries().join(concat!("php-", env!("CARGO_PKG_VERSION"))) } else { paths::binaries().join(kind) }
}

pub fn software_file(kind: &str) -> &'static str { if kind == "proxy" { "Waterdog.jar" } else { "PocketMine-MP.phar" } }
pub fn bridge_file(kind: &str, hub: bool) -> PathBuf {
    paths::global(kind).join("plugins").join(match (kind, hub) { ("proxy", _) => "RustBridge.jar", (_, true) => "RustBridge.phar", _ => "RustBridgeLBF.phar" })
}

/// Makes sure everything a server of `kind` needs is on disk. Returns what was installed.
pub fn ensure(kind: &str, software_url: &str, php_url: Option<&str>, hub: bool) -> Result<Vec<String>> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut done = vec![];
    let sw = paths::software().join(software_file(kind));
    if !sw.exists() {
        if kind == "server" && software_url.is_empty() { fs::write(&sw, POCKETMINE)? } else { download(software_url, &sw)? }
        done.push(software_file(kind).to_string());
    }
    // Rewritten whenever it differs, so a RustCL update also updates the bridge.
    let bridge = bridge_file(kind, hub);
    let bytes = match (kind, hub) { ("proxy", _) => BRIDGE_PROXY, (_, true) => BRIDGE_SERVER, _ => BRIDGE_SERVER_LBF };
    // Only one of the two PocketMine bridges may be installed.
    if kind == "server" { let _ = fs::remove_file(bridge_file(kind, !hub)); }
    if fs::read(&bridge).ok().as_deref() != Some(bytes) {
        fs::create_dir_all(bridge.parent().unwrap())?;
        fs::write(&bridge, bytes)?;
        done.push("RustBridge".to_string());
    }
    // A CloudBridge left over from PocketCloud or RustCL 1.0 would connect a second time and get the server denied.
    for old in ["CloudBridge.phar", "CloudBridge.jar"] { let _ = fs::remove_file(paths::global(kind).join("plugins").join(old)); }
    #[cfg(windows)]
    if kind == "server" {
        let _ = php_url;
        let dir = binary_dir(kind);
        if !dir.join("bin/php/php.exe").exists() {
            let part = paths::binaries().join("php.part");
            let _ = fs::remove_dir_all(&part);
            zip::ZipArchive::new(std::io::Cursor::new(PHP))?.extract(&part)?;
            fs::rename(&part, &dir)?;
            done.push("PHP binary".to_string());
        }
        // Older PHP folders stay locked while their servers run, so they go on a later start.
        for e in fs::read_dir(paths::binaries())?.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if e.path() != dir && (name == "server" || name.starts_with("php-")) { let _ = fs::remove_dir_all(e.path()); }
        }
        return Ok(done);
    }
    if let Some(url) = php_url {
        let dir = paths::binaries().join(kind);
        if fs::read_dir(&dir).map(|mut d| d.next().is_none()).unwrap_or(true) {
            fs::create_dir_all(&dir)?;
            let archive = paths::binaries().join(url.rsplit('/').next().unwrap_or("php-archive"));
            download(url, &archive)?;
            let res = extract(&archive, &dir);
            let _ = fs::remove_file(&archive);
            res?;
            if !dir.join("bin").exists() { bail!("PHP archive has no bin/ folder"); }
            done.push("PHP binary".to_string());
        }
        fix_php_ini(&dir);
    }
    Ok(done)
}

/// pmmp's PHP archive loads opcache by file name only, which PHP looks up in the folder it was built in;
/// point it at the extension folder that was unpacked (pmmp's installer does the same).
fn fix_php_ini(dir: &Path) {
    let ini = dir.join("bin/php7/bin/php.ini");
    let Ok(text) = fs::read_to_string(&ini) else { return };
    let Some(ext) = fs::read_dir(dir.join("bin/php7/lib/php/extensions")).ok().and_then(|d| d.flatten().find(|e| e.path().is_dir())).map(|e| e.path()) else { return };
    let fixed: Vec<String> = text.lines().map(|l| match l.strip_prefix("zend_extension=") {
        Some(f) if !f.contains('/') => format!("zend_extension={}", paths::slashed(&ext) + f),
        _ => l.to_string(),
    }).collect();
    if fixed.join("\n") != text.trim_end_matches('\n') { let _ = fs::write(&ini, fixed.join("\n") + "\n"); }
}

/// Deletes the server software so the next server start installs it again.
pub fn clear() -> Vec<String> {
    let files = ["server", "proxy"].map(|k| paths::software().join(software_file(k)));
    files.into_iter().filter(|f| fs::remove_file(f).is_ok()).map(|f| f.display().to_string()).collect()
}

pub fn agent() -> Result<ureq::Agent> {
    let builder = ureq::AgentBuilder::new().timeout_connect(std::time::Duration::from_secs(10));
    #[cfg(windows)]
    let builder = builder.tls_connector(std::sync::Arc::new(native_tls::TlsConnector::new()?));
    Ok(builder.build())
}

pub fn download(url: &str, dest: &Path) -> Result<()> {
    let resp = agent()?.get(url).set("User-Agent", "RustCL").call().with_context(|| format!("download {url}"))?;
    let part = dest.with_extension("part");
    let mut file = fs::File::create(&part)?;
    std::io::copy(&mut resp.into_reader(), &mut file).with_context(|| format!("download {url}"))?;
    drop(file);
    fs::rename(&part, dest)?;
    Ok(())
}

pub fn post_json(url: &str, body: &serde_json::Value) -> Result<()> {
    agent()?.post(url).send_json(body)?;
    Ok(())
}

fn extract(archive: &Path, dir: &Path) -> Result<()> {
    let name = archive.to_string_lossy().to_lowercase();
    let file = fs::File::open(archive)?;
    if name.ends_with(".zip") {
        zip::ZipArchive::new(file)?.extract(dir)?;
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        tar::Archive::new(flate2::read::GzDecoder::new(file)).unpack(dir)?;
    } else {
        bail!("unsupported archive {}", archive.display());
    }
    Ok(())
}
