//! Startup check for a newer RustCL on GitHub releases; offers to download it and restarts into it.
use crate::cloud::VERSION;
use crate::software;
use anyhow::{Context, Result};
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

const RELEASES: &str = "https://api.github.com/repos/LiteTM/RustCL/releases/latest";

/// "v1.0.4", "1.0.4" or "1.0.4-beta" as numbers, for comparing versions.
fn numbers(v: &str) -> Vec<u32> {
    v.trim().trim_start_matches(['v', 'V']).split(['.', '-', '+']).map_while(|p| p.parse().ok()).collect()
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    let (l, c) = (numbers(latest), numbers(current));
    !l.is_empty() && l > c
}

/// The release file for this platform: the .exe on Windows, a file with "linux" in its name (or plain "rustcl") on Linux.
fn pick_asset(assets: &[Value]) -> Option<(String, String)> {
    assets.iter().filter_map(|a| Some((a["name"].as_str()?.to_string(), a["browser_download_url"].as_str()?.to_string()))).find(|(name, _)| {
        let n = name.to_lowercase();
        if cfg!(windows) { n.ends_with(".exe") } else { n == "rustcl" || (n.contains("linux") && !n.ends_with(".exe") && !n.ends_with(".zip")) }
    })
}

/// The previous exe is renamed instead of deleted while it runs; it goes on the next start.
fn old_exe(exe: &Path) -> PathBuf { exe.with_file_name(format!("{}.old", exe.file_name().unwrap_or_default().to_string_lossy())) }

/// Checks for an update. In a terminal it asks first; otherwise it only logs that one is out.
pub fn check(interactive: bool) {
    let Ok(exe) = std::env::current_exe() else { return };
    let _ = std::fs::remove_file(old_exe(&exe));
    let release = match latest() {
        Ok(r) => r,
        Err(e) => { println!("\x1b[90mUpdate check skipped: {e:#}\x1b[0m"); return; }
    };
    let tag = release["tag_name"].as_str().unwrap_or_default();
    if !is_newer(tag, VERSION) { return; }
    let page = release["html_url"].as_str().unwrap_or("https://github.com/LiteTM/RustCL/releases");
    let Some((asset, url)) = pick_asset(release["assets"].as_array().map(Vec::as_slice).unwrap_or_default()) else {
        println!("\x1b[33mRustCL {tag} is out (you have {VERSION}), but it has no download for this platform: {page}\x1b[0m");
        return;
    };
    if !interactive {
        println!("\x1b[33mRustCL {tag} is out (you have {VERSION}). Start RustCL in a terminal to update, or download it: {page}\x1b[0m");
        return;
    }
    print!("\x1b[38;5;208m?\x1b[0m RustCL {tag} is out (you have {VERSION}). Update now? \x1b[90m[yes]\x1b[0m: ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().read_line(&mut answer);
    if answer.trim().to_lowercase().starts_with('n') { return; }
    println!("Downloading {asset}...");
    match install(&exe, &url) {
        Ok(()) => {
            println!("\x1b[32mUpdated to {tag}. Restarting...\x1b[0m\n");
            // The new exe takes over this console with the same arguments.
            let code = std::process::Command::new(&exe).args(std::env::args_os().skip(1)).status().map(|s| s.code().unwrap_or(1)).unwrap_or(1);
            std::process::exit(code);
        }
        Err(e) => println!("\x1b[31mUpdate failed: {e:#}. Keeping {VERSION}.\x1b[0m"),
    }
}

fn latest() -> Result<Value> {
    let resp = software::agent()?.get(RELEASES)
        .set("User-Agent", "RustCL").set("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(8)).call().context("cannot reach GitHub")?;
    Ok(resp.into_json()?)
}

fn install(exe: &Path, url: &str) -> Result<()> {
    let new = exe.with_file_name(format!("{}.download", exe.file_name().unwrap_or_default().to_string_lossy()));
    software::download(url, &new)?;
    let size = std::fs::metadata(&new)?.len();
    anyhow::ensure!(size > 1_000_000, "the download is only {size} bytes");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755))?;
    }
    // Windows cannot overwrite a running exe, but it can rename it.
    let old = old_exe(exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).context("cannot move the current exe aside")?;
    if let Err(e) = std::fs::rename(&new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(e).context("cannot put the new exe in place");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("v1.0.5", "1.0.4"));
        assert!(is_newer("1.1.0", "1.0.10"));
        assert!(is_newer("1.0.10", "1.0.9"));
        assert!(!is_newer("v1.0.4", "1.0.4"));
        assert!(!is_newer("1.0.4-beta", "1.0.4"));
        assert!(!is_newer("1.0.3", "1.0.4"));
        assert!(!is_newer("latest", "1.0.4"));
    }

    #[test]
    fn picks_the_platform_file() {
        let assets = [json!({"name": "RELEASE.md", "browser_download_url": "a"}), json!({"name": "rustcl-linux-x86_64", "browser_download_url": "l"}), json!({"name": "rustcl.exe", "browser_download_url": "w"})];
        let (_, url) = pick_asset(&assets).unwrap();
        assert_eq!(url, if cfg!(windows) { "w" } else { "l" });
    }
}
