//! Button icons and titles of the RustNav menu: the game's textures for the panel's icon picker, and which templates run RustNav.
//! A picked icon is the template's `icon`, so it reaches running servers with the normal template sync.
use crate::{files, kits, paths, software};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Every .png in `textures/` of the game's vanilla resource pack, without `textures/` and `.png`.
pub const TEXTURES: &str = include_str!("../bundled/textures.txt");
/// The release of Mojang's bedrock-samples the list was made from. RustCL ships only the names; a picture is
/// downloaded the first time the panel shows it and then kept in `storage/textures/`.
const SAMPLES: &str = "v1.26.70.3";
const TEXTURE_MAX: u64 = 8 * 1024 * 1024;

fn known(name: &str) -> bool {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| TEXTURES.lines().collect()).contains(name)
}

/// The picture of a texture from the list; None for any other name, so no other file or address can be asked for.
pub fn texture(name: &str) -> Result<Option<Vec<u8>>> {
    if !known(name) { return Ok(None); }
    let file = paths::storage().join("textures").join(SAMPLES).join(format!("{name}.png"));
    if let Ok(bytes) = fs::read(&file) { return Ok(Some(bytes)); }
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    let agent = match AGENT.get() { Some(a) => a, None => { let a = software::agent()?; AGENT.get_or_init(|| a) } };
    let url = format!("https://raw.githubusercontent.com/Mojang/bedrock-samples/{SAMPLES}/resource_pack/textures/{name}.png");
    let mut bytes = vec![];
    agent.get(&url).timeout(std::time::Duration::from_secs(20)).set("User-Agent", "RustCL").call().with_context(|| format!("download {url}"))?
        .into_reader().take(TEXTURE_MAX).read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.starts_with(b"\x89PNG"), "{url} is not a picture");
    // Two requests can load the same picture at once, so each writes its own part file.
    let part = file.with_extension(format!("{}.part", uuid::Uuid::new_v4().simple()));
    let _ = fs::create_dir_all(file.parent().unwrap_or(&file)).and_then(|_| fs::write(&part, &bytes)).and_then(|_| fs::rename(&part, &file));
    let _ = fs::remove_file(&part);
    Ok(Some(bytes))
}

/// An icon RustNav can show: a texture path, an http(s) link, or empty for RustNav's own config.
pub fn valid_icon(icon: &str) -> bool {
    if icon.is_empty() { return true; }
    if icon.len() > 300 || icon.chars().any(|c| c.is_whitespace() || c.is_control()) { return false; }
    if icon.starts_with("https://") || icon.starts_with("http://") { return icon.len() > 10; }
    icon.starts_with("textures/") && !icon.contains("..") && icon.chars().all(|c| c.is_ascii_alphanumeric() || "/_-.".contains(c))
}

/// Reads an icon somebody typed or picked; `default` means empty.
pub fn parse_icon(text: &str) -> std::result::Result<String, String> {
    let icon = text.trim();
    let icon = if icon.eq_ignore_ascii_case("default") { "" } else { icon };
    if !valid_icon(icon) { return Err("An icon must be a texture path like textures/items/diamond_sword, an https:// link, or default.".into()); }
    Ok(icon.to_string())
}

/// The longest title that fits the menu, in visible characters.
const TITLE_MAX: usize = 40;

/// Reads a menu title, which may hold § color codes; nothing or `default` means empty.
pub fn parse_title(text: &str) -> std::result::Result<String, String> {
    let title = text.trim();
    if title.is_empty() || title.eq_ignore_ascii_case("default") { return Ok(String::new()); }
    let (mut visible, mut chars) = (String::new(), title.chars());
    while let Some(c) = chars.next() { if c == '§' { chars.next(); } else { visible.push(c); } }
    if visible.trim().is_empty() { return Err("A title needs a name, not only a color.".into()); }
    if visible.chars().count() > TITLE_MAX || title.len() > 300 { return Err(format!("A title can have up to {TITLE_MAX} characters.")); }
    if title.chars().any(char::is_control) { return Err("A title must be one line of text.".into()); }
    Ok(title.to_string())
}

/// `&6` to `§6`, because a console can hardly type a §.
pub fn typed_colors(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let code = c == '&' && chars.peek().is_some_and(|n| n.is_ascii_digit() || ('a'..='v').contains(&n.to_ascii_lowercase()));
        out.push(if code { '§' } else { c });
    }
    out
}

/// RustNav's file in a template's plugins folder, whatever its exact name.
fn plugin_file(template: &Path) -> Option<PathBuf> {
    fs::read_dir(template.join("plugins")).ok()?.flatten().map(|e| e.path()).find(|p| {
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        p.is_file() && name.starts_with("rustnav") && name.ends_with(".phar")
    })
}

/// The version in the plugin.yml inside a RustNav.phar, which stores its files uncompressed.
fn plugin_version(phar: &[u8]) -> Option<String> {
    let main = b"main: rustcl\\nav\\RustNav";
    let at = phar.windows(main.len()).position(|w| w == main)?;
    let text = String::from_utf8_lossy(&phar[at..phar.len().min(at + 200)]).into_owned();
    text.lines().find_map(|l| l.strip_prefix("version:")).map(|v| v.trim().trim_matches(['"', '\'']).to_string())
}

/// RustNav in the given templates (name, folder) and the icons of the first one's config.yml, which apply where
/// nothing was picked in the panel.
pub fn status(templates: &[(String, PathBuf)]) -> Value {
    let with: Vec<(&String, &PathBuf, PathBuf)> = templates.iter().filter_map(|(n, p)| plugin_file(p).map(|f| (n, p, f))).collect();
    let installed: Vec<Value> = with.iter().map(|(n, _, f)| json!({ "template": n, "version": fs::read(f).ok().and_then(|b| plugin_version(&b)) })).collect();
    let config: serde_yaml::Value = with.first().and_then(|(_, p, _)| fs::read_to_string(p.join("plugin_data/RustNav/config.yml")).ok())
        .and_then(|t| serde_yaml::from_str(&t).ok()).unwrap_or_default();
    let modes: serde_json::Map<String, Value> = config["icons"]["modes"].as_mapping().into_iter().flatten()
        .filter_map(|(k, v)| Some((k.as_str()?.to_lowercase(), json!(v.as_str()?)))).collect();
    let icon = |key: &str, default: &str| config["icons"][key].as_str().unwrap_or(default).to_string();
    json!({
        "version": plugin_version(kits::RUSTNAV), "installed": installed,
        "config": {
            "mode": icon("mode", "textures/items/nether_star"), "modes": modes,
            "server": icon("server", "textures/items/blaze_powder"), "back": icon("back", "textures/items/arrow"),
            "title": "§6Template Selector", "modeTitle": "§6Server Selector",
        },
    })
}

/// Puts the bundled RustNav into a template, over the one it has.
pub fn install(template: &Path) -> Result<()> {
    let file = plugin_file(template).unwrap_or_else(|| template.join("plugins").join("RustNav.phar"));
    let name = file.file_name().unwrap_or_default().to_string_lossy().to_string();
    files::add_entry(&template.join("plugins"), false, &name, kits::RUSTNAV).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_checked() {
        for ok in ["", "textures/items/diamond_sword", "textures/blocks/deepslate/deepslate.png", "https://example.com/a.png?x=1"] { assert!(valid_icon(ok), "{ok}"); }
        for bad in ["diamond", "textures/../a", "textures/a b", "javascript:alert(1)", "https://", "textures/\"x", "/etc/passwd"] { assert!(!valid_icon(bad), "{bad}"); }
        assert!(TEXTURES.lines().all(|t| valid_icon(&format!("textures/{t}"))));
    }

    #[test]
    fn titles_are_checked() {
        for ok in ["§cMy Network", "Ünï §l§bcode", "§6{mode} servers", &"a".repeat(40)] { assert_eq!(parse_title(ok).unwrap(), ok); }
        for empty in ["", "  ", "Default"] { assert_eq!(parse_title(empty).unwrap(), ""); }
        for bad in ["§c", "§c §", "two\nlines", &"a".repeat(41)] { assert!(parse_title(bad).is_err(), "{bad}"); }
        assert_eq!(typed_colors("&cRock & Roll &"), "§cRock & Roll &");
    }

    #[test]
    fn only_listed_textures_can_be_asked_for() {
        assert!(known("items/diamond_sword") && known("blocks/diamond_block"));
        for bad in ["", "items", "../../config", "items/../items/arrow", "items/arrow.png"] { assert!(texture(bad).unwrap().is_none(), "{bad}"); }
    }

    #[test]
    fn installs_and_reads_rustnav() {
        let dir = std::env::temp_dir().join(format!("rustcl-nav-{}", uuid::Uuid::new_v4().simple()));
        let list = vec![("Lobby".to_string(), dir.clone())];
        fs::create_dir_all(dir.join("plugins")).unwrap();
        assert!(status(&list)["installed"].as_array().unwrap().is_empty());
        // An older file under another name is replaced, not doubled.
        fs::write(dir.join("plugins/RustNav-old.phar"), "name: RustNav\r\nmain: rustcl\\nav\\RustNav\r\nversion: 1.0.1\r\n").unwrap();
        assert_eq!(status(&list)["installed"][0]["version"], "1.0.1");
        install(&dir).unwrap();
        fs::create_dir_all(dir.join("plugin_data/RustNav")).unwrap();
        fs::write(dir.join("plugin_data/RustNav/config.yml"), "icons:\n  mode: textures/items/apple\n  back: \"\"\n  modes:\n    PVP: textures/items/bow\n").unwrap();
        let s = status(&list);
        assert_eq!(s["installed"], json!([{ "template": "Lobby", "version": s["version"] }]));
        assert!(s["version"].is_string());
        assert_eq!(fs::read_dir(dir.join("plugins")).unwrap().count(), 1);
        assert_eq!(s["config"], json!({ "mode": "textures/items/apple", "modes": { "pvp": "textures/items/bow" }, "server": "textures/items/blaze_powder", "back": "", "title": "§6Template Selector", "modeTitle": "§6Server Selector" }));
        let _ = fs::remove_dir_all(dir);
    }
}
