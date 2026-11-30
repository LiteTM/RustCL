//! Downloads PocketMine/WaterdogPE, the PHP binary and the CloudBridge plugins the first time a template type starts.
use crate::paths;
use anyhow::{bail, Context, Result};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

const BRIDGE_SERVER: &str = "https://github.com/PocketCloudSystem/CloudBridge/releases/latest/download/CloudBridge.phar";
const BRIDGE_PROXY: &str = "https://github.com/PocketCloudSystem/CloudBridge-Proxy/releases/latest/download/CloudBridge.jar";

static LOCK: Mutex<()> = Mutex::new(());

pub fn software_file(kind: &str) -> &'static str { if kind == "proxy" { "Waterdog.jar" } else { "PocketMine-MP.phar" } }
pub fn bridge_file(kind: &str) -> std::path::PathBuf {
    paths::global(kind).join("plugins").join(if kind == "proxy" { "CloudBridge.jar" } else { "CloudBridge.phar" })
}

/// Makes sure everything a server of `kind` needs is on disk. Returns what was downloaded.
pub fn ensure(kind: &str, software_url: &str, php_url: Option<&str>) -> Result<Vec<String>> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut done = vec![];
    let sw = paths::software().join(software_file(kind));
    if !sw.exists() {
        download(software_url, &sw)?;
        done.push(software_file(kind).to_string());
    }
    let bridge = bridge_file(kind);
    if !bridge.exists() {
        fs::create_dir_all(bridge.parent().unwrap())?;
        download(if kind == "proxy" { BRIDGE_PROXY } else { BRIDGE_SERVER }, &bridge)?;
        done.push("CloudBridge".to_string());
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
    }
    if kind == "server" && !forms_library().exists() {
        install_github_zip(FORMS_URL, &forms_library())?;
        done.push("BetterForms library".to_string());
    }
    if cfg!(windows) && !patch_marker(kind).exists() {
        if kind == "server" { patch_bridge_for_windows(&bridge)? } else { patch_proxy_jar(&bridge)? }
        fs::write(patch_marker(kind), "")?;
        done.push("CloudBridge Windows patch".to_string());
    }
    Ok(done)
}

const FORMS_URL: &str = "https://github.com/PocketCloudSystem/BetterForms/archive/refs/heads/main.zip";

/// Form library the server bridge loads from the path the cloud syncs (v4 "bridge only" library).
pub fn forms_library() -> std::path::PathBuf { paths::libraries().join("BetterForms") }

/// Downloads a GitHub source zip and moves its single top folder to `dest`.
fn install_github_zip(url: &str, dest: &Path) -> Result<()> {
    let archive = dest.with_extension("zip");
    let tmp = dest.with_extension("extract");
    download(url, &archive)?;
    let _ = fs::remove_dir_all(&tmp);
    let res = extract(&archive, &tmp).and_then(|_| {
        let top = fs::read_dir(&tmp)?.flatten().find(|e| e.path().is_dir()).context("empty archive")?;
        fs::rename(top.path(), dest)?;
        Ok(())
    });
    let _ = fs::remove_file(&archive);
    let _ = fs::remove_dir_all(&tmp);
    res
}

fn patch_marker(kind: &str) -> std::path::PathBuf { paths::binaries().join(format!("bridge-{kind}-windows-patched")) }

/// Same /proc problem in the Java proxy bridge: swap in ProcessUtils compiled from
/// patches/ProcessUtils.java (CloudBridge-Proxy 4.0.2 source + a Runtime memory fallback).
fn patch_proxy_jar(jar: &Path) -> Result<()> {
    use std::io::Write;
    const CLASSES: [(&str, &[u8]); 3] = [
        ("de/pocketcloud/cloud/bridge/util/ProcessUtils.class", include_bytes!("../patches/ProcessUtils.class")),
        ("de/pocketcloud/cloud/bridge/util/ProcessUtils$ProcessStatus.class", include_bytes!("../patches/ProcessUtils$ProcessStatus.class")),
        ("de/pocketcloud/cloud/bridge/util/ProcessUtils$CpuSnapshot.class", include_bytes!("../patches/ProcessUtils$CpuSnapshot.class")),
    ];
    let tmp = jar.with_extension("patched");
    {
        let mut src = zip::ZipArchive::new(fs::File::open(jar)?)?;
        let mut out = zip::ZipWriter::new(fs::File::create(&tmp)?);
        for i in 0..src.len() {
            let f = src.by_index_raw(i)?;
            if CLASSES.iter().any(|(n, _)| *n == f.name()) { continue; }
            out.raw_copy_file(f)?;
        }
        for (name, bytes) in CLASSES {
            out.start_file(name, zip::write::SimpleFileOptions::default())?;
            out.write_all(bytes)?;
        }
        out.finish()?;
    }
    fs::rename(&tmp, jar)?;
    Ok(())
}

/// The official CloudBridge reads Linux-only /proc files for its KeepAlive and crashes on Windows.
/// Patch it with the downloaded PHP binary to fall back to PHP's own memory numbers.
fn patch_bridge_for_windows(bridge: &Path) -> Result<()> {
    let php = paths::binaries().join("server").join("bin").join("php").join("php.exe");
    let code = r#"$f = "phar://" . $argv[1] . "/src/util/ProcessUtils.php"; $c = file_get_contents($f);
$c = str_replace('if (!$handle) return null;', 'if (!$handle) return ["rss" => memory_get_usage(true), "rss_peak" => memory_get_peak_usage(true), "size" => 0, "threads" => 0];', $c, $n);
if ($n) file_put_contents($f, $c); echo $n;"#;
    let out = std::process::Command::new(&php)
        .args(["-n", "-d", "phar.readonly=0", "-r", code, &bridge.to_string_lossy().replace('\\', "/")])
        .output().with_context(|| format!("run {}", php.display()))?;
    if !out.status.success() { bail!("patching CloudBridge failed: {}", String::from_utf8_lossy(&out.stderr)); }
    Ok(())
}

/// Deletes downloaded software and bridges so the next server start fetches the latest versions.
pub fn clear() -> Vec<String> {
    for k in ["server", "proxy"] { let _ = fs::remove_file(patch_marker(k)); }
    let files = ["server", "proxy"].iter().flat_map(|k| [paths::software().join(software_file(k)), bridge_file(k)]);
    files.filter(|f| fs::remove_file(f).is_ok()).map(|f| f.display().to_string()).collect()
}

fn agent() -> Result<ureq::Agent> {
    let tls = native_tls::TlsConnector::new()?;
    Ok(ureq::AgentBuilder::new().tls_connector(Arc::new(tls)).build())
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
