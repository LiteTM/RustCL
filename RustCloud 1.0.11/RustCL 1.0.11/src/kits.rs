//! Starter kits: the templates, group and plugins of a ready network, set up with one command.
use crate::cloud::{Cloud, Template};
use std::fs;

const RUSTCORE: &[u8] = include_bytes!("../bundled/RustCore.phar");
pub const RUSTNAV: &[u8] = include_bytes!("../bundled/RustNav.phar");

pub struct Kit {
    pub id: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    pub group: &'static str,
    /// Template name, lobby, static, max servers, players per server, and the plugin it gets next to RustBridge.
    templates: &'static [(&'static str, bool, bool, i64, i64, Option<(&'static str, &'static [u8])>)],
}

pub const KITS: &[Kit] = &[
    Kit {
        id: "practice", title: "Practice network", group: "PracticeNetwork",
        about: "Practice lobby servers with RustCore: FFA, duels and cosmetics.",
        templates: &[("Practice", true, false, 3, 50, Some(("RustCore.phar", RUSTCORE)))],
    },
    Kit {
        id: "survival", title: "Hub + Survival", group: "SurvivalNetwork",
        about: "A Hub with the RustNav navigator compass, and a static Survival server that keeps its world. Survival runs no plugins but RustBridge.",
        templates: &[("Hub", true, false, 2, 50, Some(("RustNav.phar", RUSTNAV))), ("Survival", false, true, 1, 50, None)],
    },
];

pub fn find(id: &str) -> Option<&'static Kit> { KITS.iter().find(|k| k.id.eq_ignore_ascii_case(id)) }

impl Kit {
    pub fn template_names(&self) -> Vec<String> { self.templates.iter().map(|t| t.0.to_string()).collect() }

    /// Creates the kit's templates (keeping any that already exist untouched) and its group. Returns what it did.
    pub fn install(&self, c: &mut Cloud) -> Result<Vec<String>, String> {
        let mut out = vec![];
        for &(name, lobby, is_static, max, players, plugin) in self.templates {
            if c.templates.contains_key(name) { out.push(format!("Kept the existing template {name}.")); continue; }
            let t = Template {
                name: name.into(), lobby, is_static, max_server_count: max, max_player_count: players,
                min_server_count: 1, ..Template::default()
            };
            // The plugin goes in before the template exists, so its first server already loads it.
            if let Some((file, bytes)) = plugin {
                let dir = t.path().join("plugins");
                fs::create_dir_all(&dir).and_then(|_| fs::write(dir.join(file), bytes)).map_err(|e| format!("{name}: {e}"))?;
            }
            c.create_template(t)?;
            out.push(match plugin { Some((file, _)) => format!("Created the template {name} with {file}."), None => format!("Created the template {name}.") });
        }
        let names = self.template_names();
        if c.groups.contains_key(self.group) { c.group_templates(self.group, &names, true)?; } else { c.create_group(self.group, names)?; }
        out.push(format!("Starter kit '{}' is ready; group {}.", self.title, self.group));
        Ok(out)
    }
}
