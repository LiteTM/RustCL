//! Console commands (v4 set). Used by stdin, the web panel and the desktop GUI.
use crate::cloud::{Cloud, Pending, Template, VERSION, MODULES};
use crate::software;
use serde_json::json;

const HELP: &[(&str, &str)] = &[
    ("help", "List all commands"),
    ("version", "Version information"),
    ("status", "Cloud performance (alias: monitor)"),
    ("list <servers|templates|groups|players>", "List things"),
    ("server start <template> [amount]", "Start servers"),
    ("server stop <server|template|group|all> [force]", "Stop servers"),
    ("server restart <server|template|group|all> [force]", "Stop servers and start new ones in their place"),
    ("server send <server> <command...>", "Run a command on a server"),
    ("server list | info <server> | save <server>", "Inspect / save into template"),
    ("server screen <server|off>", "Stream a server's log into this console"),
    ("template create <name> [server|proxy] [lobby]", "Create a template"),
    ("template edit <name> <key> <value>", "Edit a template setting"),
    ("template clone <from> <to>", "Copy a template's folder and settings"),
    ("template remove|info <name> | list", "Manage templates"),
    ("navigator [server|back] [icon]", "Icons of RustNav's server and Back buttons"),
    ("navigator [title|modeTitle] [text...]", "Titles of RustNav's menus, &6 for gold, {mode} for the game mode"),
    ("kit [practice|survival]", "Set up a starter network: templates, group and plugins"),
    ("group create <name> [t1,t2] | remove <name> | list", "Manage server groups"),
    ("group addt|removet <group> <t1,t2>", "Add/remove templates of a group"),
    ("player list | info <player> | kick <player> [reason]", "Manage players"),
    ("player text <player> <message|popup|tip|title|action_bar|toast_notification> <text...>", "Send text"),
    ("player transfer <player> <server>", "Move a player"),
    ("player ban <player> [30m|12h|7d|perm] [reason...]", "Ban from the whole network (also offline players)"),
    ("player unban <player> | bans", "Lift a ban / list bans"),
    ("player warn <player> <reason...>", "Warn a player"),
    ("player warnings <player> [clear]", "Show or clear a player's warnings"),
    ("player op|deop <player>", "OP on every server (same as manager add|remove)"),
    ("maintenance add|remove <player> | list", "Manage the maintenance whitelist"),
    ("manager add|remove <player> | list", "Managers are OP on every server each time they join"),
    ("module hub_command_module <true|false>", "Toggle /hub and /lobby (servers switch to RustBridgeLBF when off)"),
    ("update", "Re-download server software and bridges on next start"),
    ("debug", "Toggle debug logging"),
    ("clear", "Clear the console"),
    ("exit", "Stop all servers and the cloud"),
];

/// Runs one console line and returns its output.
pub fn run(c: &mut Cloud, line: &str) -> Vec<String> {
    let args: Vec<&str> = line.split_whitespace().collect();
    let Some(cmd) = args.first() else { return vec![] };
    let a = |i: usize| args.get(i).copied().unwrap_or("");
    let rest = |i: usize| args.get(i..).map(|r| r.join(" ")).unwrap_or_default();
    let list = |i: usize| a(i).split(',').filter(|s| !s.is_empty()).map(String::from).collect::<Vec<_>>();
    let res = |r: Result<(), String>| r.err().into_iter().collect::<Vec<_>>();
    match cmd.to_lowercase().as_str() {
        "help" | "?" => HELP.iter().map(|(u, d)| format!("{u:<60} {d}")).collect(),
        "version" => vec![format!("RustCL {VERSION} (PocketCloud v4 protocol)")],
        "status" | "monitor" => {
            let mut out = vec![format!("Uptime {}s | CPU {:.1}% | RAM {} / {} MB | {} servers, {} players",
                c.started.elapsed().as_secs(), c.cpu, c.mem.0 / 1_048_576, c.mem.1 / 1_048_576, c.servers.len(), c.players.len())];
            out.extend(c.servers.values().map(|s| format!("  {} [{}] TPS {:.1} | RAM {:.0} MB | CPU {:.1}%", s.name, s.status.name(), s.stats[0], s.stats[2], s.stats[5])));
            out
        }
        "list" => match a(1) {
            "templates" => c.templates.values().map(|t| format!("{} ({}) lobby={} min={} max={} auto={}", t.name, t.kind(), t.lobby, t.min_server_count, t.max_server_count, t.auto_start)).collect(),
            "groups" => c.groups.values().map(|g| format!("{}: {}", g.name, g.templates.join(", "))).collect(),
            "players" => player_list(c),
            _ => server_list(c),
        },
        "server" => match a(1) {
            "start" => {
                if !c.templates.contains_key(a(2)) { return vec![format!("Template '{}' not found", a(2))]; }
                let n = a(3).parse().unwrap_or(1).max(1);
                let started = c.start_servers(a(2), n);
                vec![if started.is_empty() { "No server started".into() } else { format!("Queued: {}", started.join(", ")) }]
            }
            "stop" => {
                let force = matches!(a(3), "true" | "force" | "yes");
                let stopped = if a(2) == "all" { c.stop_all(force) } else { c.stop(a(2), force) };
                vec![if stopped.is_empty() { format!("Nothing matches '{}'", a(2)) } else { format!("Stopping: {}", stopped.join(", ")) }]
            }
            "restart" => {
                if a(2).is_empty() { return vec!["Usage: server restart <server|template|group|all> [force]".into()]; }
                let names = c.restart(a(2), matches!(a(3), "true" | "force" | "yes"));
                vec![if names.is_empty() { format!("Nothing matches '{}'", a(2)) } else { format!("Restarting: {}", names.join(", ")) }]
            }
            "send" | "execute" => {
                let cmdline = rest(3);
                if cmdline.is_empty() { return vec!["Usage: server send <server> <command...>".into()]; }
                let ok = c.execute(a(2), &cmdline, Pending::Console(a(2).into()));
                vec![if ok { format!("Sent to {}", a(2)) } else { format!("Server '{}' is not connected", a(2)) }]
            }
            "info" => match c.find_server(a(2)).and_then(|n| c.servers.get(&n)) {
                Some(s) => serde_json::to_string_pretty(&c.server_json(s)).unwrap_or_default().lines().map(String::from).chain([format!("path: {}", s.path.display())]).collect(),
                None => vec![format!("Server '{}' not found", a(2))],
            },
            "save" => vec![if c.save_server(a(2), None) { format!("Saving {}...", a(2)) } else { format!("Server '{}' not found", a(2)) }],
            "screen" => {
                if a(2) == "off" || a(2).is_empty() { c.set_screen(None); return vec!["Screen closed".into()]; }
                match c.find_server(a(2)) {
                    Some(n) => { c.set_screen(Some(n.clone())); vec![format!("Streaming {n}'s log. Use 'server screen off' to stop.")] }
                    None => vec![format!("Server '{}' not found", a(2))],
                }
            }
            _ => server_list(c),
        },
        "navigator" => {
            if a(1).is_empty() || a(2).is_empty() {
                return crate::cloud::MENU_BUTTONS.iter().chain(&crate::cloud::MENU_TITLES).map(|k| format!("{k}: {}", c.menu.get(*k).map_or("default", String::as_str))).collect();
            }
            let title = crate::cloud::MENU_TITLES.iter().any(|t| t.eq_ignore_ascii_case(a(1)));
            let value = if title { crate::navigator::typed_colors(&rest(2)) } else { rest(2) };
            res(c.set_menu(a(1), &value))
        }
        "template" => match a(1) {
            "create" => {
                let kind = if a(3).eq_ignore_ascii_case("proxy") { "proxy" } else { "server" };
                let mut t = Template { name: a(2).into(), template_type: kind.into(), lobby: a(4) == "true" || a(4) == "lobby" || a(3) == "lobby", ..Template::default() };
                if kind == "proxy" { t.max_server_count = 1; t.start_new_percentage = 0.0; t.max_player_count = 100; }
                res(c.create_template(t))
            }
            "remove" | "delete" => res(c.remove_template(a(2))),
            "clone" | "copy" => {
                if a(3).is_empty() { return vec!["Usage: template clone <from> <to>".into()]; }
                res(c.clone_template(a(2), a(3)))
            }
            "edit" => {
                if a(4).is_empty() { return vec![format!("Usage: template edit <name> <key> <value>  keys: {}", Template::EDITABLE.join(", "))]; }
                res(c.edit_template(a(2), &[(a(3).to_string(), json!(a(4)))]))
            }
            "info" => match c.templates.get(a(2)) {
                Some(t) => serde_json::to_string_pretty(&c.template_json(t)).unwrap_or_default().lines().map(String::from).collect(),
                None => vec![format!("Template '{}' not found", a(2))],
            },
            _ => c.templates.values().map(|t| format!("{} ({})", t.name, t.kind())).collect(),
        },
        "kit" => match crate::kits::find(a(1)) {
            Some(k) => k.install(c).unwrap_or_else(|e| vec![e]),
            None => {
                let mut out = vec!["Usage: kit <name>  sets up a starter network:".to_string()];
                out.extend(crate::kits::KITS.iter().map(|k| format!("  {:<10} {}: {}", k.id, k.title, k.about)));
                out
            }
        },
        "group" => match a(1) {
            "create" => res(c.create_group(a(2), list(3))),
            "remove" | "delete" => res(c.remove_group(a(2))),
            "addt" => res(c.group_templates(a(2), &list(3), true)),
            "removet" => res(c.group_templates(a(2), &list(3), false)),
            _ => c.groups.values().map(|g| format!("{}: {}", g.name, g.templates.join(", "))).collect(),
        },
        "player" if matches!(a(1), "ban" | "unban" | "bans" | "warn" | "warnings" | "op" | "deop") => {
            if a(1) == "bans" {
                if c.bans.is_empty() { return vec!["Nobody is banned".into()]; }
                return c.bans.values().map(|b| format!("{}: {} ({})", b.name, if b.reason.is_empty() { "no reason" } else { &b.reason }, crate::cloud::ban_length(b))).collect();
            }
            if a(2).is_empty() { return vec![format!("Usage: player {} <player>", a(1))]; }
            match a(1) {
                "ban" => {
                    let (secs, reason) = match crate::cloud::parse_duration(a(3)) { Some(d) => (d, rest(4)), None => (None, rest(3)) };
                    let b = c.ban(a(2), &reason, secs, "Console");
                    vec![format!("Banned {}", b.name)]
                }
                "unban" => vec![if c.unban(a(2)) { format!("{} is no longer banned", a(2)) } else { format!("{} is not banned", a(2)) }],
                "warn" => {
                    if rest(3).is_empty() { return vec!["Usage: player warn <player> <reason...>".into()]; }
                    let n = c.warn_player(a(2), &rest(3), "Console");
                    vec![format!("Warned {} ({n} warning{})", a(2), if n == 1 { "" } else { "s" })]
                }
                "warnings" if a(3) == "clear" => vec![format!("Cleared {} warning(s) of {}", c.clear_warnings(a(2)), a(2))],
                "warnings" => match c.warnings.get(&a(2).to_lowercase()) {
                    Some(w) if !w.is_empty() => w.iter().enumerate().map(|(i, w)| format!("{}. {} (by {}, {})", i + 1, w.reason, w.by, chrono::DateTime::from_timestamp(w.at, 0).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default())).collect(),
                    _ => vec![format!("{} has no warnings", a(2))],
                },
                op => {
                    let on = op == "op";
                    vec![if c.set_manager(a(2), on) { format!("{} is {} OP on every server", a(2), if on { "now" } else { "no longer" }) } else { format!("Nothing changed for {}", a(2)) }]
                }
            }
        }
        "player" => {
            let p = c.find_player(a(2));
            let missing = || vec![format!("Player '{}' is not online", a(2))];
            match (a(1), p) {
                ("info", Some(p)) => serde_json::to_string_pretty(&c.players[&p]).unwrap_or_default().lines().map(String::from).collect(),
                ("kick", Some(p)) => { c.kick(&p, &rest(3), ""); vec![format!("Kicked {p}")] }
                ("text", Some(p)) => { c.send_text(&p, &rest(4), &a(3).to_uppercase()); vec![format!("Sent text to {p}")] }
                ("transfer", Some(p)) => match c.find_server(a(3)) {
                    Some(s) => { c.transfer(&p, &s); vec![format!("Transferring {p} to {s}")] }
                    None => vec![format!("Server '{}' not found", a(3))],
                },
                ("info" | "kick" | "text" | "transfer", None) => missing(),
                _ => player_list(c),
            }
        }
        "manager" | "managers" => match a(1) {
            "add" if !a(2).is_empty() => vec![if c.set_manager(a(2), true) { format!("{} is now a manager", a(2)) } else { format!("{} is already a manager", a(2)) }],
            "remove" if !a(2).is_empty() => vec![if c.set_manager(a(2), false) { format!("{} is no longer a manager", a(2)) } else { format!("{} is not a manager", a(2)) }],
            _ => vec![format!("Managers: {}", if c.managers.is_empty() { "none".to_string() } else { c.managers.iter().cloned().collect::<Vec<_>>().join(", ") })],
        },
        "maintenance" => match a(1) {
            "add" if !a(2).is_empty() => { c.set_maintenance(a(2), true); vec![format!("{} added to the maintenance list", a(2))] }
            "remove" if !a(2).is_empty() => { c.set_maintenance(a(2), false); vec![format!("{} removed from the maintenance list", a(2))] }
            _ => vec![format!("Maintenance list: {}", c.maintenance.iter().cloned().collect::<Vec<_>>().join(", "))],
        },
        "module" => {
            if !MODULES.contains(&a(1)) { return c.modules.iter().map(|(k, v)| format!("{k}: {v}")).collect(); }
            c.modules.insert(a(1).into(), a(2) == "true" || a(2) == "on");
            c.save_lists();
            c.sync_lists();
            vec![format!("{} = {}", a(1), c.modules[a(1)])]
        }
        "update" => {
            let removed = software::clear();
            vec![format!("Removed {} file(s); the latest versions download on the next server start.", removed.len())]
        }
        "debug" => {
            c.logs.debug_mode = !c.logs.debug_mode;
            let _ = crate::config::save(&crate::paths::storage().join("log_settings.yml"), &c.logs);
            vec![format!("Debug mode {}", if c.logs.debug_mode { "enabled" } else { "disabled" })]
        }
        "clear" => { print!("\x1B[2J\x1B[1;1H"); c.log_lines.clear(); vec![] }
        "exit" | "stop" | "shutdown" => { c.shutdown_step(); vec![] }
        other => vec![format!("Unknown command '{other}', type 'help'")],
    }
}

fn server_list(c: &Cloud) -> Vec<String> {
    if c.servers.is_empty() { return vec!["No servers running".into()]; }
    c.servers.values().map(|s| format!("{} [{}] port {} players {}/{}", s.name, s.status.name(), s.port, c.players_on(&s.name), s.max_players)).collect()
}

fn player_list(c: &Cloud) -> Vec<String> {
    if c.players.is_empty() { return vec!["No players online".into()]; }
    c.players.values().map(|p| format!("{} on {} via {}", p.name, p.current_server.as_deref().unwrap_or("-"), p.current_proxy.as_deref().unwrap_or("-"))).collect()
}
