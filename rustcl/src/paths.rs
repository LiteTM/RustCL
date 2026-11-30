//! Folder layout, same as PocketCloud v4 so existing templates can be dropped in.
use std::path::PathBuf;
use std::sync::OnceLock;

static ROOT: OnceLock<PathBuf> = OnceLock::new();

pub fn init(root: PathBuf) -> std::io::Result<()> {
    let _ = ROOT.set(root);
    for dir in [storage(), software(), binaries(), libraries(), in_game(), server_crashes(), static_servers(), tmp(), templates(), global("server"), global("proxy"), groups()] {
        std::fs::create_dir_all(dir)?;
    }
    Ok(())
}

pub fn root() -> PathBuf { ROOT.get().expect("paths::init not called").clone() }
pub fn storage() -> PathBuf { root().join("storage") }
pub fn software() -> PathBuf { storage().join("software") }
pub fn binaries() -> PathBuf { storage().join("binaries") }
pub fn libraries() -> PathBuf { storage().join("libraries") }
pub fn in_game() -> PathBuf { storage().join("inGame") }
pub fn server_crashes() -> PathBuf { storage().join("crashes").join("servers") }
pub fn static_servers() -> PathBuf { storage().join("staticServers") }
pub fn tmp() -> PathBuf { root().join("tmp") }
pub fn templates() -> PathBuf { root().join("templates") }
pub fn global(kind: &str) -> PathBuf { templates().join("global").join(kind) }
pub fn groups() -> PathBuf { root().join("groups") }
pub fn log_file() -> PathBuf { storage().join("cloud.log") }

/// Path as a string with forward slashes plus a trailing one (PHP and Java accept this on Windows too).
pub fn slashed(p: &std::path::Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    if s.ends_with('/') { s } else { s + "/" }
}
