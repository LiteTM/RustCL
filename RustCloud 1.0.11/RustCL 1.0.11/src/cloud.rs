//! Cloud state: templates, servers, players, groups, lists. One mutex, ticked 20x per second.
use crate::config::{self, LogSettings, MainConfig, ServerSettings};
use crate::files::{self, PrepareJob};
use crate::protocol::{bo, fl, int, packet, s, with_id};
use crate::{paths, protocol, software};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc::UnboundedSender, oneshot};

pub type Shared = Arc<Mutex<Cloud>>;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MODULES: [&str; 1] = ["hub_command_module"];
/// Buttons of the RustNav menu that belong to no template.
pub const MENU_BUTTONS: [&str; 2] = ["server", "back"];
/// Titles of the RustNav menu: the list of game modes, and the list of servers in one, where `{mode}` is its name.
pub const MENU_TITLES: [&str; 2] = ["title", "modeTitle"];

/// Server folders still being archived/deleted in the background; shutdown waits for these.
pub static CLEANUPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Folders of stopped servers whose process may still be closing. A folder is listed once per stopped server in it.
fn closing() -> MutexGuard<'static, Vec<PathBuf>> {
    static CLOSING: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
    CLOSING.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn lock(shared: &Shared) -> MutexGuard<'_, Cloud> { shared.lock().unwrap_or_else(|e| e.into_inner()) }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status { Pending, Starting, Online, Full, InGame, Stopping, Offline }

impl Status {
    const ALL: [Status; 7] = [Status::Pending, Status::Starting, Status::Online, Status::Full, Status::InGame, Status::Stopping, Status::Offline];
    pub fn name(self) -> &'static str {
        match self {
            Status::Pending => "PENDING", Status::Starting => "STARTING", Status::Online => "ONLINE", Status::Full => "FULL",
            Status::InGame => "IN_GAME", Status::Stopping => "STOPPING", Status::Offline => "OFFLINE",
        }
    }
    pub fn parse(s: &str) -> Option<Status> { Self::ALL.into_iter().find(|x| x.name() == s) }
    pub fn online(self) -> bool { matches!(self, Status::Online | Status::Full | Status::InGame) }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Template {
    pub name: String,
    pub lobby: bool,
    pub maintenance: bool,
    #[serde(rename = "static")]
    pub is_static: bool,
    pub always_copy_to_static_servers: bool,
    pub max_player_count: i64,
    pub min_server_count: i64,
    pub max_server_count: i64,
    pub start_new_percentage: f64,
    pub auto_start: bool,
    pub template_type: String,
    /// Icon of the template's button in the RustNav menu; empty for the one in RustNav's config.yml.
    pub icon: String,
    /// World players spawn in; empty until one is picked or the template's only world is taken.
    pub spawn_world: String,
}

impl Default for Template {
    fn default() -> Self {
        Template {
            name: String::new(), lobby: false, maintenance: false, is_static: false, always_copy_to_static_servers: false,
            max_player_count: 20, min_server_count: 1, max_server_count: 2, start_new_percentage: 100.0, auto_start: true,
            template_type: "server".into(), icon: String::new(), spawn_world: String::new(),
        }
    }
}

impl Template {
    pub fn kind(&self) -> &str { if self.template_type.eq_ignore_ascii_case("proxy") { "proxy" } else { "server" } }
    pub fn path(&self) -> PathBuf { paths::templates().join(&self.name) }
    pub const EDITABLE: [&'static str; 11] = ["lobby", "maintenance", "static", "alwaysCopyToStaticServers", "maxPlayerCount", "minServerCount", "maxServerCount", "startNewPercentage", "autoStart", "icon", "spawnWorld"];

    /// Sets one editable key from text (console) or JSON (HTTP). Numbers are clamped to >= 0 like v4.
    pub fn set(&mut self, key: &str, value: &Value) -> Result<(), String> {
        let key = Self::EDITABLE.iter().find(|k| k.eq_ignore_ascii_case(key)).ok_or(format!("unknown key '{key}', use one of: {}", Self::EDITABLE.join(", ")))?;
        let as_bool = || value.as_bool().or_else(|| value.as_str().and_then(|s| s.parse().ok())).ok_or(format!("{key} expects true | false"));
        let as_num = || value.as_f64().or_else(|| value.as_str().and_then(|s| s.parse().ok())).map(|n| n.max(0.0)).ok_or(format!("{key} expects a number"));
        match *key {
            "lobby" => self.lobby = as_bool()?,
            "maintenance" => self.maintenance = as_bool()?,
            "static" => self.is_static = as_bool()?,
            "alwaysCopyToStaticServers" => self.always_copy_to_static_servers = as_bool()?,
            "autoStart" => self.auto_start = as_bool()?,
            "icon" => {
                self.icon = crate::navigator::parse_icon(value.as_str().unwrap_or(""))?;
            }
            "spawnWorld" => {
                let world = value.as_str().unwrap_or("").trim();
                if !world.is_empty() && !files::safe_name(world) { return Err("spawnWorld expects the name of a world folder".into()); }
                self.spawn_world = world.to_string();
            }
            "maxPlayerCount" => self.max_player_count = as_num()? as i64,
            "minServerCount" => self.min_server_count = as_num()? as i64,
            "maxServerCount" => self.max_server_count = as_num()? as i64,
            _ => self.start_new_percentage = as_num()?,
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Group {
    pub name: String,
    pub templates: Vec<String>,
}

/// A network ban, kept in `storage/inGame/bans.json` under the lowercase name.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Ban {
    pub name: String,
    pub reason: String,
    pub by: String,
    pub at: i64,
    /// Unix time the ban ends; none means permanent.
    pub until: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Warning {
    pub reason: String,
    pub by: String,
    pub at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Player {
    pub name: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub xbox_user_id: String,
    #[serde(default)]
    pub unique_id: String,
    #[serde(default)]
    pub current_server: Option<String>,
    #[serde(default)]
    pub current_proxy: Option<String>,
}

pub struct Server {
    pub id: u32,
    pub uuid: String,
    pub name: String,
    pub template: String,
    pub kind: String,
    pub port: u16,
    pub max_players: i64,
    pub pid: Option<u32>,
    pub status: Status,
    pub conn: Option<u64>,
    pub path: PathBuf,
    pub start_time: Option<Instant>,
    pub stop_time: Option<Instant>,
    pub last_check: Option<Instant>,
    /// tps, avgTps, memoryUsage, memoryPeak, memoryLimit, cpuUsage (sent by the bridge)
    pub stats: [f64; 6],
    pub child: Option<tokio::process::Child>,
}

impl Server {
    pub fn write(&self) -> Value {
        json!({
            "name": self.name, "uuid": self.uuid, "id": self.id, "template": self.template, "serverStatus": self.status.name(),
            "port": self.port, "maxPlayers": self.max_players, "processId": self.pid,
            "tps": self.stats[0], "avgTps": self.stats[1], "memoryUsage": self.stats[2], "memoryPeak": self.stats[3],
            "memoryLimit": self.stats[4], "cpuUsage": self.stats[5],
        })
    }
    pub fn log_path(&self) -> PathBuf { self.path.join(files::log_file(&self.kind)) }
}

pub enum Pending {
    Console(String),
    Http(oneshot::Sender<Value>),
    Save { server: String, reply: Option<(u64, String)> },
    /// A command a bridge asked to run on another server: the result goes back to that bridge's request.
    Bridge { conn: u64, rid: String },
}

/// Longest channel name and largest JSON data of a CustomMessagePacket.
pub const CUSTOM_CHANNEL_MAX: usize = 64;
pub const CUSTOM_DATA_MAX: usize = 64 * 1024;

/// Checks a CustomMessagePacket `[channel, from, target, data]` from server `from` and builds the packet to relay.
/// Returns the target server (None = every other PocketMine server). The sender name is always the real one.
pub fn custom_message(from: &str, f: &[Value]) -> Result<(Option<String>, Vec<Value>), &'static str> {
    let channel = s(f, 0);
    if channel.is_empty() || channel.len() > CUSTOM_CHANNEL_MAX || !channel.chars().all(|c| c.is_ascii_alphanumeric() || "_-.:".contains(c)) {
        return Err("bad channel");
    }
    let data = f.get(3).cloned().unwrap_or(Value::Null);
    if !(data.is_array() || data.is_object()) {
        return Err("data is not a JSON array");
    }
    if serde_json::to_vec(&data).map_or(true, |b| b.len() > CUSTOM_DATA_MAX) {
        return Err("data too large");
    }
    let target = Some(s(f, 2)).filter(|t| !t.is_empty());
    Ok((target.clone(), packet("CustomMessagePacket", vec![channel.into(), from.into(), target.map_or(Value::Null, Value::from), data])))
}

struct Conn {
    tx: UnboundedSender<Vec<u8>>,
    server: Option<String>,
    peer: String,
}

pub struct Cloud {
    pub cfg: MainConfig,
    pub ss: ServerSettings,
    pub logs: LogSettings,
    pub auth_key: String,
    pub templates: BTreeMap<String, Template>,
    pub groups: BTreeMap<String, Group>,
    pub servers: BTreeMap<String, Server>,
    pub players: BTreeMap<String, Player>,
    pub maintenance: BTreeSet<String>,
    /// Players who are made OP on every PocketMine server each time they join.
    pub managers: BTreeSet<String>,
    pub notify_list: BTreeSet<String>,
    pub bans: BTreeMap<String, Ban>,
    pub warnings: BTreeMap<String, Vec<Warning>>,
    pub modules: BTreeMap<String, bool>,
    /// Template signs from the sign module: {template, world, x, y, z, target}. Kept here because servers run in tmp/.
    pub signs: Vec<Value>,
    /// What was set for the RustNav menu, by the names in MENU_BUTTONS (icons) and MENU_TITLES.
    pub menu: BTreeMap<String, String>,
    conns: HashMap<u64, Conn>,
    next_conn: u64,
    pending: HashMap<String, (Instant, Pending)>,
    queue: VecDeque<String>,
    next_start_tick: u64,
    latest: HashMap<String, String>,
    /// Servers that were asked to restart and are still stopping.
    restarting: BTreeSet<String>,
    /// Templates that get one new server for each restarted one that is gone.
    restarts: VecDeque<String>,
    last_stop: Instant,
    pub tick: u64,
    pub started: Instant,
    pub log_lines: VecDeque<(u64, String)>,
    pub log_seq: u64,
    pub shutdown: bool,
    screen: Option<(String, u64)>,
    sys: sysinfo::System,
    pub cpu: f32,
    pub mem: (u64, u64),
}

fn load_json<T: DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}
fn save_json<T: Serialize>(path: &Path, v: &T) {
    let _ = std::fs::write(path, serde_json::to_string_pretty(v).unwrap_or_default());
}
pub fn ban_length(b: &Ban) -> String {
    match b.until {
        None => "permanently".into(),
        Some(u) => format!("until {}", chrono::DateTime::from_timestamp(u, 0).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()),
    }
}

pub fn ban_message(b: &Ban) -> String {
    let reason = if b.reason.is_empty() { "No reason given" } else { b.reason.as_str() };
    format!("§cYou are banned from this network.\n§7Reason: §f{reason}\n§7Ban: §f{}", ban_length(b))
}

/// `30m`, `12h`, `7d`, `2w` in seconds; `perm` or `permanent` is `Some(None)`. Anything else is `None`.
pub fn parse_duration(s: &str) -> Option<Option<i64>> {
    if matches!(s.to_lowercase().as_str(), "perm" | "permanent" | "forever") { return Some(None); }
    let (num, unit) = s.split_at(s.char_indices().last()?.0);
    let n: i64 = num.parse().ok().filter(|n| *n > 0)?;
    let mul = match unit.to_ascii_lowercase().as_str() { "m" => 60, "h" => 3600, "d" => 86400, "w" => 604800, _ => return None };
    Some(Some(n * mul))
}

fn flag_set(path: &Path) -> BTreeSet<String> {
    load_json::<BTreeMap<String, bool>>(path).into_iter().filter(|(_, on)| *on).map(|(k, _)| k).collect()
}
fn save_flag_set(path: &Path, set: &BTreeSet<String>) {
    save_json(path, &set.iter().map(|k| (k.clone(), true)).collect::<BTreeMap<_, _>>());
}
pub fn strip_colors(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '§' { chars.next(); } else { out.push(c); }
    }
    out
}

impl Cloud {
    pub fn new(cfg: MainConfig, ss: ServerSettings, logs: LogSettings) -> Cloud {
        let mut modules: BTreeMap<String, bool> = load_json(&paths::in_game().join("modules.json"));
        modules.retain(|k, _| MODULES.contains(&k.as_str()));
        for m in MODULES { modules.entry(m.to_string()).or_insert(false); }
        save_json(&paths::in_game().join("modules.json"), &modules);
        let mut templates: BTreeMap<String, Template> = load_json(&paths::templates().join("templates.json"));
        for (k, t) in templates.iter_mut() { t.name = k.clone(); files::make_template_dirs(&t.path(), t.kind()); }
        let c = Cloud {
            auth_key: config::random_key(48),
            templates,
            groups: load_json(&paths::groups().join("groups.json")),
            servers: BTreeMap::new(),
            players: BTreeMap::new(),
            maintenance: flag_set(&paths::in_game().join("maintenanceList.json")),
            managers: flag_set(&paths::in_game().join("managers.json")),
            notify_list: flag_set(&paths::in_game().join("notifications.json")),
            bans: load_json(&paths::in_game().join("bans.json")),
            warnings: load_json(&paths::in_game().join("warnings.json")),
            modules,
            signs: load_json(&paths::in_game().join("signs.json")),
            menu: load_json(&paths::in_game().join("navigator.json")),
            conns: HashMap::new(),
            next_conn: 1,
            pending: HashMap::new(),
            queue: VecDeque::new(),
            next_start_tick: 0,
            latest: HashMap::new(),
            restarting: BTreeSet::new(),
            restarts: VecDeque::new(),
            last_stop: Instant::now(),
            tick: 0,
            started: Instant::now(),
            log_lines: VecDeque::new(),
            log_seq: 0,
            shutdown: false,
            screen: None,
            sys: sysinfo::System::new(),
            cpu: 0.0,
            mem: (0, 0),
            cfg, ss, logs,
        };
        let names: Vec<String> = c.templates.keys().cloned().collect();
        for n in names { let _ = std::fs::create_dir_all(paths::templates().join(n)); }
        c
    }


    pub fn log(&mut self, level: &str, msg: impl AsRef<str>) {
        if level == "DEBUG" && !self.logs.debug_mode { return; }
        let (time, text) = (chrono::Local::now().format("%H:%M:%S"), strip_colors(msg.as_ref()));
        let line = format!("[{time}] [{level}] {text}");
        let color = match level { "WARN" => "33", "ERROR" => "31", "SUCCESS" => "32", "DEBUG" => "90", _ => "38;5;208" };
        println!("\x1b[90m{time}\x1b[0m \x1b[{color}m{level:<7}\x1b[0m {text}");
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(paths::log_file()) { let _ = writeln!(f, "{line}"); }
        self.log_seq += 1;
        self.log_lines.push_back((self.log_seq, line));
        if self.log_lines.len() > 2000 { self.log_lines.pop_front(); }
    }
    pub fn info(&mut self, m: impl AsRef<str>) { self.log("INFO", m) }
    pub fn warn(&mut self, m: impl AsRef<str>) { self.log("WARN", m) }
    pub fn success(&mut self, m: impl AsRef<str>) { self.log("SUCCESS", m) }
    pub fn debug(&mut self, m: impl AsRef<str>) { self.log("DEBUG", m) }


    pub fn save_templates(&self) { save_json(&paths::templates().join("templates.json"), &self.templates) }
    pub fn save_groups(&self) { save_json(&paths::groups().join("groups.json"), &self.groups) }
    pub fn save_lists(&self) {
        save_flag_set(&paths::in_game().join("maintenanceList.json"), &self.maintenance);
        save_flag_set(&paths::in_game().join("managers.json"), &self.managers);
        save_flag_set(&paths::in_game().join("notifications.json"), &self.notify_list);
        save_json(&paths::in_game().join("modules.json"), &self.modules);
    }

    /// Adds (`add`) or removes the sign at a location, then saves and sends the list to every server.
    fn update_sign(&mut self, sign: Value, add: bool) {
        let at = |v: &Value| ["template", "world", "x", "y", "z"].map(|k| v[k].to_string());
        let key = at(&sign);
        self.signs.retain(|s| at(s) != key);
        if add { self.signs.push(sign); }
        save_json(&paths::in_game().join("signs.json"), &self.signs);
        self.broadcast(packet("SignSyncPacket", vec![json!(self.signs)]));
    }


    pub fn add_conn(&mut self, tx: UnboundedSender<Vec<u8>>, peer: String) -> u64 {
        let id = self.next_conn;
        self.next_conn += 1;
        self.debug(format!("New TCP connection from {peer}"));
        self.conns.insert(id, Conn { tx, server: None, peer });
        id
    }

    pub fn drop_conn(&mut self, id: u64) {
        if let Some(c) = self.conns.remove(&id) {
            self.debug(format!("TCP client {} disconnected", c.peer));
            if let Some(name) = c.server {
                if self.servers.get(&name).is_some_and(|s| s.conn == Some(id)) { self.handle_disconnect(&name); }
            }
        }
    }

    fn encode(&self, fields: Vec<Value>) -> Option<Vec<u8>> {
        protocol::encode(fields, &self.auth_key, self.cfg.network.encryption).ok()
    }

    fn send_conn(&self, conn: u64, fields: Vec<Value>) -> bool {
        match (self.conns.get(&conn), self.encode(fields)) {
            (Some(c), Some(bytes)) => c.tx.send(bytes).is_ok(),
            _ => false,
        }
    }

    pub fn send(&self, server: &str, fields: Vec<Value>) -> bool {
        self.servers.get(server).and_then(|s| s.conn).is_some_and(|c| self.send_conn(c, fields))
    }

    fn broadcast_where(&self, fields: Vec<Value>, filter: impl Fn(&Server) -> bool) {
        let Some(bytes) = self.encode(fields) else { return };
        for s in self.servers.values().filter(|s| filter(s)) {
            if let Some(c) = s.conn.and_then(|c| self.conns.get(&c)) { let _ = c.tx.send(bytes.clone()); }
        }
    }
    pub fn broadcast(&self, fields: Vec<Value>) { self.broadcast_where(fields, |_| true) }

    fn proxies_online(&self) -> bool { self.servers.values().any(|s| s.kind == "proxy" && s.conn.is_some()) }
    fn proxies_running(&self) -> bool { self.servers.values().any(|s| s.kind == "proxy") }

    fn sync_server(&self, name: &str, removal: bool) {
        if let Some(s) = self.servers.get(name) { self.broadcast(packet("ServerSyncPacket", vec![s.write(), removal.into()])); }
    }
    fn sync_template(&self, t: &Template, removal: bool) {
        self.broadcast(packet("TemplateSyncPacket", vec![self.bridge_template(t), removal.into()]));
    }
    /// A template as RustBridge gets it. The settings of the whole RustNav menu travel along, so any bridge passes them on.
    fn bridge_template(&self, t: &Template) -> Value {
        let mut v = json!(t);
        v["navigator"] = json!(self.menu);
        v
    }
    fn sync_player(&self, p: &Player, removal: bool) {
        self.broadcast(packet("PlayerSyncPacket", vec![json!(p), removal.into()]));
    }
    fn sync_group(&self, g: &Group, removal: bool) {
        self.broadcast(packet("ServerGroupSyncPacket", vec![json!(g), removal.into()]));
    }
    pub fn sync_lists(&self) {
        self.broadcast(packet("MaintenanceListSyncPacket", vec![json!(self.maintenance)]));
        self.broadcast(packet("ManagerListSyncPacket", vec![json!(self.managers)]));
        self.broadcast(packet("NotificationListSyncPacket", vec![json!(self.notify_list)]));
        self.broadcast(packet("ModuleSyncPacket", vec![json!(self.modules)]));
    }

    /// Everything a freshly verified server needs.
    fn initial_sync(&self, name: &str) {
        let Some(me) = self.servers.get(name) else { return };
        let mut packets = vec![
            packet("ModuleSyncPacket", vec![json!(self.modules)]),
            packet("SignSyncPacket", vec![json!(self.signs)]),
            packet("MaintenanceListSyncPacket", vec![json!(self.maintenance)]),
            packet("ManagerListSyncPacket", vec![json!(self.managers)]),
            packet("NotificationListSyncPacket", vec![json!(self.notify_list)]),
            packet("BulkSyncPacket", vec![
                Value::Array(self.servers.values().map(Server::write).collect()),
                Value::Array(self.templates.values().map(|t| self.bridge_template(t)).collect()),
                Value::Array(self.players.values().map(|p| json!(p)).collect()),
                Value::Array(self.groups.values().map(|g| json!(g)).collect()),
            ]),
        ];
        if me.kind == "proxy" {
            for s in self.servers.values().filter(|s| s.kind == "server") {
                packets.push(packet("ProxyRegisterServerPacket", vec![s.name.clone().into(), s.port.into()]));
            }
        }
        for p in packets { self.send(name, p); }
    }


    pub fn on_packet(&mut self, conn: u64, body: &[u8]) {
        let (name, f) = match protocol::decode(body, &self.auth_key, self.cfg.network.encryption) {
            Ok(x) => x,
            Err(e) => {
                let peer = self.conns.get(&conn).map(|c| c.peer.clone()).unwrap_or_default();
                return self.warn(format!("Failed to decode packet from {peer}: {e}"));
            }
        };
        let me = self.conns.get(&conn).and_then(|c| c.server.clone());
        match name.as_str() {
            "ServerHandshakeRequestPacket" => self.handshake(conn, &s(&f, 0), int(&f, 1), int(&f, 2), &s(&f, 3)),
            "KeepAlivePacket" => if let Some(srv) = me.and_then(|n| self.servers.get_mut(&n)) {
                srv.last_check = Some(Instant::now());
                for (i, v) in srv.stats.iter_mut().enumerate() { *v = fl(&f, i); }
            },
            "DisconnectPacket" => if let Some(n) = me { self.handle_disconnect(&n) },
            "CloudNotificationPacket" => self.bridge_notification(&s(&f, 0), f.get(1).cloned().unwrap_or(Value::Null)),
            "PlayerConnectPacket" => if let (Some(n), Some(p)) = (me, f.first().and_then(|v| serde_json::from_value::<Player>(v.clone()).ok())) {
                self.player_connect(&n, p)
            },
            "PlayerDisconnectPacket" => self.player_disconnect(me.as_deref(), &s(&f, 0)),
            "PlayerSwitchServerPacket" => self.player_switch(&s(&f, 0), &s(&f, 1)),
            "PlayerKickPacket" => { self.kick(&s(&f, 0), &s(&f, 1), &s(&f, 2)); }
            "PlayerTextPacket" => { self.send_text(&s(&f, 0), &s(&f, 1), &s(&f, 2)); }
            // Through the player's proxy, or without one to the server they are on, which transfers them itself.
            "PlayerTransferPacket" => { self.transfer(&s(&f, 0), &s(&f, 1)); }
            "CloudConsoleMessagePacket" => self.info(format!("[{}] {}: {}", me.unwrap_or_default(), s(&f, 0), s(&f, 1))),
            "SignAddPacket" => if me.is_some() { self.update_sign(f.first().cloned().unwrap_or(Value::Null), true) },
            "SignRemovePacket" => if me.is_some() { self.update_sign(f.first().cloned().unwrap_or(Value::Null), false) },
            "ModuleUpdatePacket" => if MODULES.contains(&s(&f, 0).as_str()) {
                self.modules.insert(s(&f, 0), bo(&f, 1));
                self.info(format!("{} turned {} the module {}.", s(&f, 2), if bo(&f, 1) { "on" } else { "off" }, s(&f, 0)));
                self.save_lists();
                self.sync_lists();
            },
            "PlayerUpdateNotificationStatePacket" => {
                let p = s(&f, 0);
                if bo(&f, 1) { self.notify_list.insert(p); } else { self.notify_list.remove(&p); }
                self.save_lists();
                self.sync_lists();
            }
            "ServerChangeStatusPacket" => if me.is_some() {
                let (id, st) = (s(&f, 0), Status::parse(&s(&f, 1)));
                if let (Some(n), Some(st)) = (self.find_server(&id), st) { self.set_status(&n, st); }
            },
            "ServerStartRequestPacket" => {
                let reason = match self.templates.get(&s(&f, 0)).cloned() {
                    None => "TEMPLATE_EXISTENCE",
                    Some(t) if !self.has_capacity(&t) => "MAX_SERVERS",
                    Some(t) => { self.start_servers(&t.name, int(&f, 1).max(1) as usize); "NONE" }
                };
                self.send_conn(conn, with_id("ServerStartResponsePacket", vec![reason.into()], &s(&f, 2)));
            }
            "ServerStopRequestPacket" => {
                let reason = if self.stop(&s(&f, 0), bo(&f, 1)).is_empty() { "SERVER_EXISTENCE" } else { "NONE" };
                self.send_conn(conn, with_id("ServerStopResponsePacket", vec![reason.into()], &s(&f, 2)));
            }
            "ServerSaveRequestPacket" => {
                let target = s(&f, 0);
                if self.find_server(&target).is_none() {
                    self.send_conn(conn, with_id("ServerSaveResponsePacket", vec!["SERVER_EXISTENCE".into()], &s(&f, 1)));
                } else {
                    self.save_server(&target, Some((conn, s(&f, 1))));
                }
            }
            "CommandExecuteResponsePacket" => { let r = f.first().cloned().unwrap_or(Value::Null); self.command_result(r) }
            // From a bridge: [server, command, requestId]; answered with CommandExecuteResponsePacket [result, requestId].
            "CommandExecuteRequestPacket" => if me.is_some() {
                let rid = s(&f, 2);
                if !self.execute(&s(&f, 0), &s(&f, 1), Pending::Bridge { conn, rid: rid.clone() }) {
                    self.send_conn(conn, with_id("CommandExecuteResponsePacket", vec![Value::Null], &rid));
                }
            },
            "CustomMessagePacket" => if let Some(from) = me {
                match custom_message(&from, &f) {
                    Ok((Some(target), p)) => if self.servers.get(&target).is_some_and(|x| x.kind == "server") { self.send(&target, p); },
                    Ok((None, p)) => self.broadcast_where(p, |x| x.kind == "server" && x.name != from),
                    Err(e) => self.warn(format!("Dropped a CustomMessagePacket from {from}: {e}")),
                }
            },
            other => self.debug(format!("Ignoring unknown packet {other}")),
        }
    }

    fn handshake(&mut self, conn: u64, name: &str, pid: i64, max_players: i64, rid: &str) {
        let ok = self.servers.get(name).is_some_and(|s| s.conn.is_none() && !matches!(s.status, Status::Stopping | Status::Offline));
        if !ok {
            let peer = self.conns.get(&conn).map(|c| c.peer.clone()).unwrap_or_default();
            self.warn(format!("Denied server handshake request from {name} ({peer})"));
            self.send_conn(conn, with_id("ServerHandshakeResponsePacket", vec!["DENIED".into()], rid));
            return;
        }
        let srv = self.servers.get_mut(name).unwrap();
        srv.conn = Some(conn);
        srv.max_players = max_players;
        if pid > 0 { srv.pid = Some(pid as u32); }
        srv.last_check = Some(Instant::now());
        let took = srv.start_time.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0);
        let (kind, port) = (srv.kind.clone(), srv.port);
        if let Some(c) = self.conns.get_mut(&conn) { c.server = Some(name.to_string()); }
        self.success(format!("The server {name} has connected to the cloud. (Took {took:.3}s)"));
        if kind == "server" {
            self.broadcast_where(packet("ProxyRegisterServerPacket", vec![name.into(), port.into()]), |s| s.kind == "proxy");
        }
        self.initial_sync(name);
        self.send_conn(conn, with_id("ServerHandshakeResponsePacket", vec!["VERIFIED".into()], rid));
        self.set_status(name, Status::Online);
    }

    fn bridge_notification(&mut self, kind: &str, args: Value) {
        if self.logs.can_log(kind) && matches!(kind, "PLAYER_JOIN_FAILED" | "PLAYER_KICKED") {
            let reason = args["reason"].as_str().unwrap_or("").lines().next().unwrap_or("").chars().take(100).collect::<String>();
            let reason = if reason.is_empty() { "No reason applied.".to_string() } else { reason };
            let (p, srv) = (args["player"].as_str().unwrap_or("?").to_string(), args["server"].as_str().unwrap_or("?").to_string());
            if kind == "PLAYER_KICKED" { self.info(format!("The player {p} has been kicked from {srv}: {reason}")) }
            else { self.info(format!("The player {p} tried to join via {srv}, but got kicked: {reason}")) }
        }
        self.notify(kind, args, None);
    }

    /// In-game notification (to proxies when any run, like v4) plus the optional Discord webhook.
    pub fn notify(&self, kind: &str, args: Value, crash: Option<&Value>) {
        if !self.logs.can_notify(kind) { return; }
        if self.logs.can_webhook(kind) {
            let url = self.logs.discord_webhook.url.clone();
            let body = webhook_message(&self.cfg.cloud_name, kind, &args, crash);
            std::thread::spawn(move || { let _ = software::post_json(&url, &body); });
        }
        let text = notification_text(kind, &args);
        let p = packet("CloudNotificationPacket", vec![kind.into(), args, text.into()]);
        if self.proxies_online() { self.broadcast_where(p, |s| s.kind == "proxy") } else { self.broadcast(p) }
    }


    fn player_connect(&mut self, server: &str, mut p: Player) {
        if self.players.contains_key(&p.name) { return; }
        if let Some(b) = self.active_ban(&p.name) {
            self.send(server, packet("PlayerKickPacket", vec![p.name.clone().into(), ban_message(&b).into(), "".into()]));
            self.info(format!("Banned player {} tried to join via {server}.", p.name));
            return;
        }
        let Some(kind) = self.servers.get(server).map(|s| s.kind.clone()) else { return };
        if kind == "server" { p.current_server = Some(server.into()) } else { p.current_proxy = Some(server.into()) }
        if self.proxies_running() && p.current_proxy.is_none() {
            self.send(server, packet("PlayerKickPacket", vec![p.name.clone().into(), "Joined via sub-server instead of a proxy.".into(), "Please do not join via sub-servers.".into()]));
            return;
        }
        if self.logs.can_log("PLAYER_JOINED") { self.info(format!("Player {} has connected via {server}.", p.name)); }
        self.sync_player(&p, false);
        self.notify("PLAYER_JOINED", json!({"player": p.name, "server": server}), None);
        self.players.insert(p.name.clone(), p);
    }

    fn player_disconnect(&mut self, from: Option<&str>, name: &str) {
        let Some(p) = self.players.get(name) else { return };
        let from_proxy = from.and_then(|n| self.servers.get(n)).is_some_and(|s| s.kind == "proxy");
        if p.current_proxy.is_none() || from_proxy { self.remove_player(name); }
    }

    fn remove_player(&mut self, name: &str) {
        let Some(mut p) = self.players.remove(name) else { return };
        let at = p.current_server.clone().or(p.current_proxy.clone()).unwrap_or_default();
        if self.logs.can_log("PLAYER_LEFT") { self.info(format!("Player {name} disconnected from {at}.")); }
        self.notify("PLAYER_LEFT", json!({"player": name, "server": at}), None);
        p.current_server = None;
        p.current_proxy = None;
        self.sync_player(&p, true);
    }

    fn player_switch(&mut self, name: &str, target: &str) {
        if !self.servers.contains_key(target) { return; }
        let Some(old) = self.players.get(name).map(|p| p.current_server.clone()) else { return };
        if self.logs.can_log("PLAYER_SWITCHED_SERVER") {
            match &old {
                None => self.info(format!("Player {name} performed an initial connect on {target}.")),
                Some(o) => self.info(format!("Player {name} performed a server switch from {o} to {target}.")),
            }
        }
        self.notify("PLAYER_SWITCHED_SERVER", json!({"player": name, "old_server": old.unwrap_or("None".into()), "new_server": target}), None);
        let p = self.players.get_mut(name).unwrap();
        p.current_server = Some(target.into());
        let p = p.clone();
        self.sync_player(&p, false);
    }

    pub fn find_player(&self, name: &str) -> Option<String> {
        if self.players.contains_key(name) { return Some(name.into()); }
        self.players.values().find(|p| p.xbox_user_id == name || p.unique_id == name || p.name.eq_ignore_ascii_case(name)).map(|p| p.name.clone())
    }

    pub fn kick(&self, player: &str, reason: &str, screen: &str) -> bool {
        let Some(srv) = self.players.get(player).and_then(|p| p.current_server.clone()) else { return false };
        self.send(&srv, packet("PlayerKickPacket", vec![player.into(), reason.into(), screen.into()]))
    }

    pub fn send_text(&self, player: &str, text: &str, kind: &str) -> bool {
        let Some(p) = self.players.get(player) else { return false };
        let Some(to) = p.current_proxy.clone().or(p.current_server.clone()) else { return false };
        self.send(&to, packet("PlayerTextPacket", vec![player.into(), text.into(), kind.into()]))
    }

    pub fn transfer(&self, player: &str, target: &str) -> bool {
        let Some(p) = self.players.get(player) else { return false };
        let Some(to) = p.current_proxy.clone().or(p.current_server.clone()) else { return false };
        self.send(&to, packet("PlayerTransferPacket", vec![player.into(), target.into()]))
    }

    pub fn players_on(&self, server: &str) -> usize {
        self.players.values().filter(|p| p.current_server.as_deref() == Some(server) || p.current_proxy.as_deref() == Some(server)).count()
    }


    pub fn find_server(&self, name: &str) -> Option<String> {
        if self.servers.contains_key(name) { return Some(name.into()); }
        self.servers.values().find(|s| s.uuid == name || s.name.eq_ignore_ascii_case(name)).map(|s| s.name.clone())
    }

    /// Servers matched by server name, template name, group name or template type (v4 getAll semantics).
    pub fn servers_matching(&self, what: &str) -> Vec<String> {
        if let Some(n) = self.find_server(what) { return vec![n]; }
        let in_group = |t: &str| self.groups.get(what).is_some_and(|g| g.templates.iter().any(|x| x == t));
        self.servers.values().filter(|s| s.template == what || s.kind == what || in_group(&s.template)).map(|s| s.name.clone()).collect()
    }

    fn set_status(&mut self, name: &str, st: Status) {
        if let Some(s) = self.servers.get_mut(name) { s.status = st; }
        self.sync_server(name, false);
    }

    pub fn has_capacity(&self, t: &Template) -> bool {
        (self.servers.values().filter(|s| s.template == t.name).count() as i64) < t.max_server_count
    }

    /// True when `p` and `p + 1` (the IPv6 port) are free for a new server.
    fn port_usable(&self, p: u16) -> bool {
        let used = |p: u16| self.servers.values().any(|s| s.port == p || s.port + 1 == p);
        p < u16::MAX && !used(p) && !used(p + 1) && port_free(p) && port_free(p + 1) && !bedrock_answers(p)
    }

    /// Without a proxy template, players join PocketMine servers directly, so those must check Xbox logins.
    fn has_proxy_template(&self) -> bool { self.templates.values().any(|x| x.kind() == "proxy") }

    /// The port players join on: 19132 for a lobby without a proxy, the first port of a fixed proxy range.
    fn main_port(&self, t: &Template) -> Option<u16> {
        if t.lobby && t.kind() == "server" && !self.has_proxy_template() { return Some(19132); }
        let r = self.ss.server_port_ranges.get(t.kind());
        (t.kind() == "proxy" && !r.random).then_some(r.start)
    }

    /// A server just stopped and its process may still hold the main port; wait for it instead of moving to another port.
    fn waiting_for_main_port(&self, t: &Template) -> bool {
        self.last_stop.elapsed() < Duration::from_secs(15)
            && self.main_port(t).is_some_and(|p| !self.servers.values().any(|s| s.port == p) && !self.port_usable(p))
    }

    fn free_port(&self, t: &Template) -> Option<u16> {
        // Without a proxy, a lobby server takes the default Bedrock port so players can join on 19132.
        if let Some(p) = self.main_port(t).filter(|_| t.kind() == "server") {
            if self.port_usable(p) { return Some(p); }
        }
        let r = self.ss.server_port_ranges.get(t.kind());
        let span = r.end.saturating_sub(r.start).max(1) as u64;
        (0..30u64).find_map(|i| {
            let p = if r.random { r.start + (uuid::Uuid::new_v4().as_u128() as u64 % span) as u16 } else { r.start.saturating_add(i as u16) };
            self.port_usable(p).then_some(p)
        })
    }

    /// Queues `count` new servers of a template. Returns their names.
    pub fn start_servers(&mut self, template: &str, count: usize) -> Vec<String> {
        let Some(t) = self.templates.get(template).cloned() else { return vec![] };
        let mut started = vec![];
        for _ in 0..count {
            if !self.has_capacity(&t) {
                self.warn(format!("Failed to start any more servers of {} due to the max amount of servers already being reached.", t.name));
                break;
            }
            let id = (1..=t.max_server_count as u32).find(|i| !self.servers.contains_key(&format!("{}-{i}", t.name))).unwrap_or(0);
            let Some(port) = self.free_port(&t) else {
                self.warn(format!("Failed to start any more servers of {}: No available ports found.", t.name));
                break;
            };
            let name = format!("{}-{id}", t.name);
            let uuid = uuid::Uuid::new_v4().to_string();
            let path = if t.is_static { paths::static_servers().join(&name) } else { paths::tmp().join(&uuid) };
            self.servers.insert(name.clone(), Server {
                id, uuid, name: name.clone(), template: t.name.clone(), kind: t.kind().into(), port, max_players: t.max_player_count,
                pid: None, status: Status::Pending, conn: None, path, start_time: None, stop_time: None, last_check: None,
                stats: [-1.0; 6], child: None,
            });
            self.latest.insert(t.name.clone(), name.clone());
            self.queue.push_back(name.clone());
            started.push(name);
        }
        started
    }

    /// The folders a template's servers get worlds and settings from, lowest priority first.
    fn world_sources(&self, t: &Template) -> Vec<PathBuf> {
        let group = self.groups.values().find(|g| g.templates.contains(&t.name)).map(|g| paths::groups().join(&g.name));
        std::iter::once(paths::global("server")).chain(group).chain([t.path()]).collect()
    }

    /// The `level-name` a template's servers would use without a picked spawn world.
    fn level_name(&self, t: &Template) -> String {
        self.world_sources(t).iter().rev().find_map(|p| std::fs::read_to_string(p.join("server.properties")).ok())
            .and_then(|text| files::level_name(&text)).unwrap_or_else(|| "world".into())
    }

    /// The world players of a template spawn in, and whether the template has it (otherwise PocketMine generates it).
    pub fn spawn_world(&self, t: &Template) -> (String, bool) {
        let worlds: Vec<String> = self.world_sources(t).iter().flat_map(|p| files::world_names(&p.join("worlds"))).collect();
        let world = if t.spawn_world == "world" || worlds.contains(&t.spawn_world) { t.spawn_world.clone() } else { self.level_name(t) };
        let shipped = worlds.contains(&world);
        (world, shipped)
    }

    /// Takes a template's only world as its spawn world, so players don't land in a generated one next to it. Keeps
    /// what was picked and a `level-name` set by hand. `uploaded`: the world was just added in the panel. Otherwise
    /// static servers that already play in their own `world` stay there.
    pub fn adopt_spawn_world(&mut self, name: &str, uploaded: bool) -> Option<String> {
        let t = self.templates.get(name).filter(|t| t.kind() == "server")?.clone();
        let mut worlds: Vec<String> = self.world_sources(&t).iter().flat_map(|p| files::world_names(&p.join("worlds"))).collect();
        worlds.sort();
        worlds.dedup();
        let gone = !t.is_static && t.spawn_world != "world" && !worlds.contains(&t.spawn_world);
        if !(t.spawn_world.is_empty() || gone) || worlds.len() != 1 || self.level_name(&t) != "world" { return None; }
        let world = worlds.remove(0);
        if world == "world" { return None; }
        let own = |i: i64| files::is_world(&paths::static_servers().join(format!("{name}-{i}")).join("worlds/world"));
        if t.is_static && !uploaded && (1..=t.max_server_count).any(own) { return None; }
        self.templates.get_mut(name)?.spawn_world = world.clone();
        self.save_templates();
        self.info(format!("Players of {name} now spawn in {world}, the template's only world."));
        Some(world)
    }

    fn prepare_job(&self, name: &str) -> Option<(PrepareJob, String, Option<String>)> {
        let s = self.servers.get(name)?;
        let t = self.templates.get(&s.template)?;
        let net = &self.cfg.network;
        let enc = if s.kind == "proxy" { net.encryption.to_string() } else { (if net.encryption { "on" } else { "off" }).to_string() };
        let vars: Vec<(String, String)> = [
            ("%uuid%", s.uuid.clone()), ("%name%", s.name.clone()), ("%server_portv6%", (s.port + 1).to_string()),
            ("%server_port%", s.port.to_string()), ("%max_players%", t.max_player_count.to_string()), ("%template%", t.name.clone()),
            ("%address%", net.address.clone()), ("%port%", net.port.to_string()), ("%encryption%", enc),
            ("%timeout%", self.ss.server_timeouts.get(&s.kind).to_string()), ("%auth_key%", self.auth_key.clone()),
            ("%server_ip%", (if self.proxies_running() { "127.0.0.1" } else { "0.0.0.0" }).into()),
            ("%packet_size_limit%", net.packet_size_limit.to_string()),
            ("%xbox_auth%", (if self.has_proxy_template() { "off" } else { "on" }).into()),
        ].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let group = self.groups.values().find(|g| g.templates.contains(&t.name)).map(|g| paths::groups().join(&g.name));
        let job = PrepareJob {
            kind: s.kind.clone(), server_path: s.path.clone(), global_path: paths::global(&s.kind), template_path: t.path(),
            group_path: group, is_static: t.is_static, copy_sources: !t.is_static || t.always_copy_to_static_servers || !s.path.exists(), vars,
            pack_sources: if s.kind == "proxy" {
                std::iter::once(paths::global("server").join("resource_packs"))
                    .chain(self.templates.values().filter(|x| x.kind() == "server").map(|x| x.path().join("resource_packs"))).collect()
            } else { vec![] },
            spawn_world: t.spawn_world.clone(),
        };
        let php = if s.kind == "server" { self.ss.binaries.get("server").cloned() } else { None };
        Some((job, self.ss.software.get(&s.kind).clone(), php))
    }

    /// Prepares the folder off the lock (downloads + copying), then spawns the process.
    fn launch(&mut self, name: String, shared: &Shared) {
        if let Some(t) = self.servers.get(&name).map(|s| s.template.clone()) { self.adopt_spawn_world(&t, false); }
        let Some((job, sw_url, php)) = self.prepare_job(&name) else { return };
        let hub = self.modules.get("hub_command_module").copied().unwrap_or(false);
        let direct = job.kind == "server" && !self.has_proxy_template();
        let server_path = job.server_path.clone();
        let shared = shared.clone();
        tokio::spawn(async move {
            let kind = job.kind.clone();
            let res = tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<String>> {
                let got = software::ensure(&kind, &sw_url, php.as_deref(), hub)?;
                job.run()?;
                Ok(got)
            }).await.map_err(anyhow::Error::from).and_then(|r| r);
            let mut c = lock(&shared);
            match res {
                Ok(got) => {
                    if !got.is_empty() { c.success(format!("Installed {}", got.join(", "))); }
                    if direct && files::xbox_auth_off(&server_path) {
                        c.warn(format!("{name} has xbox-auth=off and there is no proxy: anyone can join under any name, also a manager's. Remove that line from the template's server.properties."));
                    }
                    c.spawn_process(&name);
                }
                Err(e) => {
                    c.warn(format!("Failed to prepare server {name}: {e:#}"));
                    c.cleanup(&name);
                }
            }
        });
    }

    fn spawn_process(&mut self, name: &str) {
        let Some(s) = self.servers.get(name) else { return };
        if s.status != Status::Pending { return self.cleanup(name); }
        let bin = paths::slashed(&software::binary_dir(&s.kind));
        let sw = paths::slashed(&paths::software());
        let line = self.ss.start_commands.get(&s.kind).clone();
        // Placeholders are replaced per token so paths with spaces stay one argument.
        let mut parts = line.split_whitespace().map(|t| t.replace("%BINARY_PATH%", &bin).replace("%SOFTWARE_PATH%", &sw));
        let Some(program) = parts.next() else { return };
        let mut cmd = tokio::process::Command::new(program);
        cmd.args(parts).current_dir(&s.path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        self.set_status(name, Status::Starting);
        self.info(format!("Starting {name}... (port {})", self.servers[name].port));
        self.notify("SERVER_STARTING", json!({"server": name}), None);
        match cmd.spawn() {
            Ok(child) => {
                let s = self.servers.get_mut(name).unwrap();
                s.pid = child.id();
                s.child = Some(child);
                s.start_time = Some(Instant::now());
            }
            Err(e) => {
                self.warn(format!("Failed to start server {name}, could not create the process: {e}"));
                self.failed_start(name, true);
            }
        }
    }

    pub fn stop(&mut self, what: &str, force: bool) -> Vec<String> {
        let names = self.servers_matching(what);
        for n in &names { self.restarting.remove(n); self.stop_server(n, force); }
        names
    }

    /// Stops servers and starts one new server of the same template for each, also when the template has no auto start.
    pub fn restart(&mut self, what: &str, force: bool) -> Vec<String> {
        let names = if what == "all" { self.servers.keys().cloned().collect() } else { self.servers_matching(what) };
        for n in &names {
            self.restarting.insert(n.clone());
            self.stop_server(n, force);
        }
        names
    }

    /// Starts the servers that replace restarted ones, once their port is free again.
    fn finish_restarts(&mut self) {
        if self.last_stop.elapsed() < Duration::from_millis(500) { return; }
        for name in std::mem::take(&mut self.restarts) {
            let Some(t) = self.templates.get(&name).cloned() else { continue };
            if self.waiting_for_main_port(&t) { self.restarts.push_back(name); }
            else if self.has_capacity(&t) { self.start_servers(&name, 1); }
        }
    }

    pub fn stop_all(&mut self, force: bool) -> Vec<String> {
        self.restarting.clear();
        self.restarts.clear();
        let names: Vec<String> = self.servers.keys().cloned().collect();
        for n in &names { self.stop_server(n, force); }
        names
    }

    fn stop_server(&mut self, name: &str, force: bool) {
        let Some(s) = self.servers.get(name) else { return };
        if s.status == Status::Stopping && !force { return; }
        let force = force || s.conn.is_none();
        self.info(format!("Stopping {name}...{}", if force { " (forcefully!)" } else { "" }));
        self.notify("SERVER_STOPPING", json!({"server": name}), None);
        if let Some(s) = self.servers.get_mut(name) { s.stop_time = Some(Instant::now()); }
        self.set_status(name, Status::Stopping);
        if force {
            self.kill(name);
            self.check_crash(name);
            self.cleanup(name);
        } else {
            self.send(name, packet("DisconnectPacket", vec!["SERVER_SHUTDOWN".into()]));
        }
    }

    fn kill(&mut self, name: &str) {
        if let Some(c) = self.servers.get_mut(name).and_then(|s| s.child.as_mut()) { let _ = c.start_kill(); }
    }

    fn check_crash(&mut self, name: &str) -> bool {
        let Some(path) = self.servers.get(name).map(|s| s.path.clone()) else { return false };
        let Some(crash) = files::read_crash(&path) else { return false };
        self.warn(format!("The server {name} crashed, writing crash file..."));
        let e = &crash["error"];
        self.log("ERROR", format!("[{name}] Unhandled {}: {} was thrown in {} at line {}", e["type"].as_str().unwrap_or("?"), e["message"].as_str().unwrap_or("Unknown error"), e["file"].as_str().unwrap_or("?"), e["line"]));
        for t in crash["trace"].as_array().cloned().unwrap_or_default() { self.log("ERROR", t.as_str().unwrap_or("")); }
        let file = paths::server_crashes().join(format!("{name}_{}.log", chrono::Local::now().format("%Y-%m-%d_%H-%M-%S")));
        let _ = std::fs::write(file, files::crash_report(&crash));
        self.notify("SERVER_CRASHED", json!({"server": name}), Some(&crash));
        true
    }

    fn failed_start(&mut self, name: &str, process_failure: bool) {
        if self.servers.get(name).is_none_or(|s| s.status != Status::Starting) { return; }
        if process_failure {
            self.notify("SERVER_START_FAILED", json!({"server": name, "reason": "Failed to create process"}), None);
        } else {
            self.kill(name);
            if !self.check_crash(name) { self.warn(format!("Failed to start the server {name}, deleting data...")); }
            self.notify("SERVER_START_FAILED", json!({"server": name}), None);
        }
        self.cleanup(name);
    }

    fn timeout(&mut self, name: &str, stopping: bool) {
        self.kill(name);
        if !self.check_crash(name) {
            if stopping { self.warn(format!("Failed to stop the server {name}, deleting data & killing process...")) }
            else { self.warn(format!("The server {name} timed out, deleting data...")) }
        }
        self.notify(if stopping { "SERVER_STOP_TIMED_OUT" } else { "SERVER_TIMED_OUT" }, json!({"server": name}), None);
        self.cleanup(name);
    }

    fn handle_disconnect(&mut self, name: &str) {
        if !self.servers.contains_key(name) { return; }
        if self.check_crash(name) { self.kill(name); } else { self.success(format!("The server {name} has disconnected from the cloud.")); }
        self.cleanup(name);
    }

    /// Removes a server and everything that points at it, then deletes its folder in the background.
    fn cleanup(&mut self, name: &str) {
        let Some(mut s) = self.servers.remove(name) else { return };
        s.status = Status::Offline;
        if self.restarting.remove(name) { self.restarts.push_back(s.template.clone()); }
        self.last_stop = Instant::now();
        if let Some(c) = s.conn.and_then(|c| self.conns.get_mut(&c)) { c.server = None; }
        self.broadcast(packet("ServerSyncPacket", vec![s.write(), true.into()]));
        if s.kind == "server" {
            self.broadcast_where(packet("ProxyUnregisterServerPacket", vec![name.into()]), |x| x.kind == "proxy");
        }
        // A crashed server never sends PlayerDisconnect, so drop players that only lived there.
        let gone: Vec<String> = self.players.values()
            .filter(|p| p.current_proxy.as_deref() == Some(name) || (p.current_proxy.is_none() && p.current_server.as_deref() == Some(name)))
            .map(|p| p.name.clone()).collect();
        for p in gone { self.remove_player(&p); }
        self.queue.retain(|q| q != name);
        let child = s.child.take();
        // A removed template gets no log archive (that would recreate its folder), but the server folder still goes.
        let tpl = self.templates.get(&s.template).map(|t| (t.path(), t.is_static));
        let is_static = tpl.as_ref().is_some_and(|t| t.1);
        let tpath = tpl.map(|t| t.0);
        let auto_save = s.kind == "server" && std::fs::read_to_string(s.path.join("server.properties")).is_ok_and(|p| p.lines().any(|l| l.trim() == "auto-save=on"));
        let (path, kind) = (s.path, s.kind);
        CLEANUPS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        closing().push(path.clone());
        tokio::spawn(async move {
            let folder = path.clone();
            // The folder is locked until the process exits (Windows), so wait for it; kill after 10 s.
            if let Some(mut c) = child {
                if tokio::time::timeout(Duration::from_secs(10), c.wait()).await.is_err() { let _ = c.kill().await; }
            }
            let _ = tokio::task::spawn_blocking(move || {
                if let Some(tpath) = &tpath {
                    if auto_save { let _ = files::save_to_template(&path, &kind, tpath); }
                    files::seed_plugin_data(&path, &kind, tpath);
                    files::archive_log(&path, &kind, tpath);
                }
                if !is_static {
                    // Handles can linger briefly after exit on Windows.
                    for _ in 0..10 {
                        if std::fs::remove_dir_all(&path).is_ok() || !path.exists() { break; }
                        std::thread::sleep(Duration::from_millis(300));
                    }
                }
            }).await;
            let mut open = closing();
            if let Some(i) = open.iter().position(|p| *p == folder) { open.swap_remove(i); }
            drop(open);
            CLEANUPS.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        });
    }

    /// Runs a command on a server through the bridge; the answer goes to `pending`.
    pub fn execute(&mut self, server: &str, command: &str, on_done: Pending) -> bool {
        let Some(name) = self.find_server(server) else { return false };
        let id = format!("command-{}", uuid::Uuid::new_v4().simple());
        let rid = uuid::Uuid::new_v4().simple().to_string();
        if !self.send(&name, with_id("CommandExecuteRequestPacket", vec![command.into(), id.clone().into()], &rid)) { return false; }
        self.pending.insert(id, (Instant::now(), on_done));
        true
    }

    fn command_result(&mut self, result: Value) {
        let Some((_, p)) = result["id"].as_str().and_then(|id| self.pending.remove(id)) else { return };
        self.finish_pending(p, Some(result));
    }

    fn finish_pending(&mut self, p: Pending, result: Option<Value>) {
        match p {
            Pending::Console(server) => match &result {
                Some(r) => {
                    let lines: Vec<String> = r["messages"].as_array().map(|m| m.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
                    self.info(format!("[{server}] {}", r["command_line"].as_str().unwrap_or("")));
                    for l in lines { self.info(format!("[{server}] {l}")); }
                }
                None => self.warn(format!("[{server}] command timed out")),
            },
            Pending::Http(tx) => { let _ = tx.send(result.unwrap_or(json!({"error": "Request timeout"}))); }
            Pending::Bridge { conn, rid } => { self.send_conn(conn, with_id("CommandExecuteResponsePacket", vec![result.unwrap_or(Value::Null)], &rid)); }
            Pending::Save { server, reply } => {
                let ok = result.is_some();
                if ok {
                    let info = self.servers.get(&server).and_then(|s| Some((s.path.clone(), s.kind.clone(), self.templates.get(&s.template)?.path())));
                    if let Some((p, k, t)) = info {
                        match files::save_to_template(&p, &k, &t) {
                            Ok(s) if s.is_empty() => self.success(format!("Saved {server} into its template.")),
                            Ok(s) => self.warn(format!("Saved {server} into its template, but kept the old copy of {} (files in use; stop the server to save them).", s.join(", "))),
                            Err(e) => self.warn(format!("Failed to save {server}: {e}")),
                        }
                    }
                } else {
                    self.warn(format!("Failed to save {server}: request timeout"));
                }
                if let Some((conn, rid)) = reply {
                    self.send_conn(conn, with_id("ServerSaveResponsePacket", vec![(if ok { "NONE" } else { "REQUEST_TIMEOUT" }).into()], &rid));
                }
            }
        }
    }

    /// `save-all` on the server, then copy its savable files into the template.
    pub fn save_server(&mut self, server: &str, reply: Option<(u64, String)>) -> bool {
        let Some(name) = self.find_server(server) else { return false };
        let save_cmd = if self.servers[&name].kind == "proxy" { None } else { Some("save-all") };
        let p = Pending::Save { server: name.clone(), reply };
        match save_cmd {
            Some(c) => {
                if !self.execute(&name, c, p) { self.warn(format!("{name} is not connected yet")); return false; }
                true
            }
            None => { self.finish_pending(p, Some(json!({}))); true }
        }
    }


    fn check_new_template(&self, name: &str) -> Result<(), String> {
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
            return Err("template names may only contain letters, digits, _ and .".into());
        }
        if self.templates.contains_key(name) { return Err(format!("template {name} already exists")); }
        Ok(())
    }

    pub fn create_template(&mut self, t: Template) -> Result<(), String> {
        self.check_new_template(&t.name)?;
        std::fs::create_dir_all(t.path()).map_err(|e| e.to_string())?;
        files::make_template_dirs(&t.path(), t.kind());
        self.success(format!("Successfully created the template {}.", t.name));
        self.sync_template(&t, false);
        self.templates.insert(t.name.clone(), t);
        self.save_templates();
        Ok(())
    }

    /// Copies a template's folder and settings to a new template. Log archives stay behind.
    pub fn clone_template(&mut self, from: &str, to: &str) -> Result<(), String> {
        let src = self.templates.get(from).cloned().ok_or(format!("template {from} not found"))?;
        self.check_new_template(to)?;
        let t = Template { name: to.into(), ..src.clone() };
        if t.path().exists() { return Err(format!("the folder templates/{to} already exists; remove it first")); }
        if let Err(e) = files::copy_dir(&src.path(), &t.path(), &["cloud_log_archive"]) {
            let _ = std::fs::remove_dir_all(t.path());
            return Err(format!("could not copy templates/{from}: {e}"));
        }
        self.create_template(t)?;
        self.success(format!("Cloned the template {from} into {to}."));
        Ok(())
    }

    pub fn remove_template(&mut self, name: &str) -> Result<(), String> {
        let t = self.templates.get(name).cloned().ok_or(format!("template {name} not found"))?;
        self.stop(name, true);
        self.templates.remove(name);
        for g in self.groups.values_mut() { g.templates.retain(|x| x != name); }
        let _ = std::fs::remove_dir_all(t.path());
        self.save_templates();
        self.save_groups();
        self.sync_template(&t, true);
        self.success(format!("Successfully removed the template {name}."));
        Ok(())
    }

    pub fn edit_template(&mut self, name: &str, changes: &[(String, Value)]) -> Result<(), String> {
        let mut t = self.templates.get(name).cloned().ok_or(format!("template {name} not found"))?;
        for (k, v) in changes { t.set(k, v)?; }
        self.templates.insert(name.into(), t.clone());
        self.save_templates();
        self.sync_template(&t, false);
        self.success(format!("Successfully edited the template {name}."));
        if t.maintenance {
            let kick: Vec<String> = self.players.values()
                .filter(|p| !self.maintenance.contains(&p.name))
                .filter(|p| [&p.current_server, &p.current_proxy].iter().any(|s| s.as_deref().and_then(|n| self.servers.get(n)).is_some_and(|s| s.template == name)))
                .map(|p| p.name.clone()).collect();
            for p in kick { self.kick(&p, "§cThis server is in maintenance.", ""); }
        }
        Ok(())
    }

    /// Sets the icon of RustNav's server buttons ("server") or Back button ("back"), or one of its titles; empty or
    /// `default` for RustNav's own.
    pub fn set_menu(&mut self, key: &str, value: &str) -> Result<(), String> {
        let is = |k: &&&str| k.eq_ignore_ascii_case(key);
        let (key, value, what) = if let Some(k) = MENU_BUTTONS.iter().find(is) { (*k, crate::navigator::parse_icon(value)?, " icon") }
            else if let Some(k) = MENU_TITLES.iter().find(is) { (*k, crate::navigator::parse_title(value)?, "") }
            else { return Err(format!("unknown setting '{key}', use one of: {}", [MENU_BUTTONS, MENU_TITLES].concat().join(", "))); };
        if value.is_empty() { self.menu.remove(key); } else { self.menu.insert(key.into(), value); }
        save_json(&paths::in_game().join("navigator.json"), &self.menu);
        for t in self.templates.values() { self.sync_template(t, false); }
        self.success(format!("Successfully changed the navigator's {key}{what}."));
        Ok(())
    }

    pub fn create_group(&mut self, name: &str, templates: Vec<String>) -> Result<(), String> {
        if self.groups.contains_key(name) { return Err(format!("group {name} already exists")); }
        let g = Group { name: name.into(), templates: templates.into_iter().filter(|t| self.templates.contains_key(t)).collect() };
        let _ = std::fs::create_dir_all(paths::groups().join(name));
        self.sync_group(&g, false);
        self.groups.insert(name.into(), g);
        self.save_groups();
        self.success(format!("Successfully created the server group {name}."));
        Ok(())
    }

    pub fn remove_group(&mut self, name: &str) -> Result<(), String> {
        let g = self.groups.remove(name).ok_or(format!("group {name} not found"))?;
        let _ = std::fs::remove_dir_all(paths::groups().join(name));
        self.save_groups();
        self.sync_group(&g, true);
        self.success(format!("Successfully removed the server group {name}."));
        Ok(())
    }

    pub fn group_templates(&mut self, name: &str, templates: &[String], add: bool) -> Result<(), String> {
        let known: Vec<String> = templates.iter().filter(|t| self.templates.contains_key(*t)).cloned().collect();
        let g = self.groups.get_mut(name).ok_or(format!("group {name} not found"))?;
        for t in known {
            if add && !g.templates.contains(&t) { g.templates.push(t) } else if !add { g.templates.retain(|x| *x != t) }
        }
        let g = g.clone();
        self.save_groups();
        self.sync_group(&g, false);
        self.success(format!("Successfully edited the server group {name}."));
        Ok(())
    }

    pub fn set_maintenance(&mut self, player: &str, on: bool) {
        if on { self.maintenance.insert(player.into()); } else { self.maintenance.remove(player); }
        self.save_lists();
        self.sync_lists();
    }

    /// Adds or removes a manager. Names match without case, like Minecraft names do.
    pub fn set_manager(&mut self, player: &str, on: bool) -> bool {
        let existing = self.managers.iter().find(|m| m.eq_ignore_ascii_case(player)).cloned();
        let changed = match (on, existing) {
            (true, None) => self.managers.insert(player.into()),
            (false, Some(m)) => self.managers.remove(&m),
            _ => false,
        };
        if changed {
            self.info(format!("{player} is {} a manager.", if on { "now" } else { "no longer" }));
            self.save_lists();
            self.sync_lists();
        }
        changed
    }

    /// The player's ban, if any. An ended ban is removed here.
    pub fn active_ban(&mut self, player: &str) -> Option<Ban> {
        let key = player.to_lowercase();
        if self.bans.get(&key).is_some_and(|b| b.until.is_some_and(|u| u <= chrono::Utc::now().timestamp())) {
            self.bans.remove(&key);
            self.save_bans();
        }
        self.bans.get(&key).cloned()
    }

    /// Bans a player from the whole network, also when offline, and kicks them if online.
    pub fn ban(&mut self, player: &str, reason: &str, secs: Option<i64>, by: &str) -> Ban {
        let name = self.find_player(player).unwrap_or_else(|| player.to_string());
        let now = chrono::Utc::now().timestamp();
        let b = Ban { name: name.clone(), reason: reason.into(), by: by.into(), at: now, until: secs.map(|s| now + s) };
        self.bans.insert(name.to_lowercase(), b.clone());
        self.save_bans();
        self.info(format!("{by} banned {name} {}: {}", ban_length(&b), if reason.is_empty() { "no reason" } else { reason }));
        if self.players.contains_key(&name) { self.kick(&name, &ban_message(&b), ""); }
        b
    }

    pub fn unban(&mut self, player: &str) -> bool {
        let removed = self.bans.remove(&player.to_lowercase()).is_some();
        if removed { self.save_bans(); self.info(format!("{player} is no longer banned.")); }
        removed
    }

    /// Adds a warning and shows it to the player if online. Returns how many warnings they have.
    pub fn warn_player(&mut self, player: &str, reason: &str, by: &str) -> usize {
        let name = self.find_player(player).unwrap_or_else(|| player.to_string());
        let list = self.warnings.entry(name.to_lowercase()).or_default();
        list.push(Warning { reason: reason.into(), by: by.into(), at: chrono::Utc::now().timestamp() });
        let count = list.len();
        save_json(&paths::in_game().join("warnings.json"), &self.warnings);
        self.info(format!("{by} warned {name} ({count}): {reason}"));
        if self.players.contains_key(&name) {
            self.send_text(&name, "§cYou have been warned", "TITLE");
            self.send_text(&name, &format!("§c§lWarning {count}§r§7: §f{reason}"), "MESSAGE");
        }
        count
    }

    pub fn clear_warnings(&mut self, player: &str) -> usize {
        let n = self.warnings.remove(&player.to_lowercase()).map(|w| w.len()).unwrap_or(0);
        if n > 0 { save_json(&paths::in_game().join("warnings.json"), &self.warnings); }
        n
    }

    fn save_bans(&self) { save_json(&paths::in_game().join("bans.json"), &self.bans) }

    /// Everything the web panel shows about a player, online or not.
    pub fn player_profile(&mut self, player: &str) -> Value {
        let online = self.find_player(player);
        let mut name = online.clone().unwrap_or_else(|| player.to_string());
        let ban = self.active_ban(&name);
        if online.is_none() { if let Some(b) = &ban { name = b.name.clone(); } }
        json!({
            "name": name,
            "online": online.is_some(),
            "player": online.as_ref().and_then(|p| self.players.get(p)),
            "manager": self.managers.iter().any(|m| m.eq_ignore_ascii_case(&name)),
            "maintenance": self.maintenance.iter().any(|m| m.eq_ignore_ascii_case(&name)),
            "ban": ban,
            "warnings": self.warnings.get(&name.to_lowercase()).cloned().unwrap_or_default(),
        })
    }

    pub fn set_notifications(&mut self, player: &str, on: bool) {
        if on { self.notify_list.insert(player.into()); } else { self.notify_list.remove(player); }
        self.save_lists();
        self.sync_lists();
    }

    pub fn set_screen(&mut self, server: Option<String>) {
        self.screen = server.map(|s| {
            let len = self.servers.get(&s).and_then(|x| std::fs::metadata(x.log_path()).ok()).map(|m| m.len()).unwrap_or(0);
            (s, len)
        });
    }


    pub fn on_tick(&mut self, shared: &Shared) {
        self.tick += 1;
        let names: Vec<String> = self.servers.keys().cloned().collect();
        for n in names { self.tick_server(&n); }

        if !self.queue.is_empty() && self.tick >= self.next_start_tick {
            // A static server keeps its folder, so it waits until the process it replaces has closed its files there.
            let ready = self.queue.iter().position(|n| self.servers.get(n).is_none_or(|s| !closing().contains(&s.path)));
            if let Some(n) = ready.and_then(|i| self.queue.remove(i)) {
                self.launch(n, shared);
                self.next_start_tick = self.tick + 10;
            }
        }

        // Restarts go first, so autoscale counts their servers and does not start them twice.
        if !self.shutdown { self.finish_restarts(); self.autoscale(); }

        if self.tick % 30 == 0 {
            let p = packet("KeepAlivePacket", vec![20.0.into(), 20.0.into(), json!(self.mem.0), json!(self.mem.0), json!(self.mem.1), json!(self.cpu)]);
            self.broadcast(p);
        }

        let expired: Vec<String> = self.pending.iter().filter(|(_, (t, _))| t.elapsed() > Duration::from_secs(5)).map(|(k, _)| k.clone()).collect();
        for id in expired { if let Some((_, p)) = self.pending.remove(&id) { self.finish_pending(p, None); } }

        if self.tick % 10 == 0 { self.tail_screen(); }
        if self.tick % 40 == 0 {
            self.sys.refresh_cpu_usage();
            self.sys.refresh_memory();
            self.cpu = self.sys.global_cpu_usage();
            self.mem = (self.sys.used_memory(), self.sys.total_memory());
        }
    }

    fn tick_server(&mut self, name: &str) {
        let Some(s) = self.servers.get_mut(name) else { return };
        let exited = s.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(Some(_))));
        let timeout = Duration::from_secs(*self.ss.server_timeouts.get(&s.kind));
        let (status, start, stop, last) = (s.status, s.start_time, s.stop_time, s.last_check);
        match status {
            Status::Starting if exited || start.is_some_and(|t| t.elapsed() > timeout) => self.failed_start(name, false),
            st if st.online() && exited => self.handle_disconnect(name),
            st if st.online() && last.or(start).is_some_and(|t| t.elapsed() > timeout) => self.timeout(name, false),
            Status::Stopping if exited => self.handle_disconnect(name),
            Status::Stopping if stop.is_some_and(|t| t.elapsed() >= Duration::from_secs(10)) => self.timeout(name, true),
            _ => {}
        }
    }

    /// v4 TemplateManager::tick: keep min servers running, start one more at the player threshold.
    fn autoscale(&mut self) {
        let templates: Vec<Template> = self.templates.values().cloned().collect();
        for t in templates {
            let running = self.servers.values().filter(|s| s.template == t.name).count() as i64;
            if t.auto_start && running < t.min_server_count.min(t.max_server_count) && self.last_stop.elapsed() >= Duration::from_millis(500) && !self.waiting_for_main_port(&t) {
                self.start_servers(&t.name, (t.min_server_count - running) as usize);
            }
            if t.start_new_percentage <= 0.0 { continue; }
            let Some(latest) = self.latest.get(&t.name).and_then(|n| self.servers.get(n)) else { continue };
            if latest.max_players <= 0 || !latest.status.online() { continue; }
            let pct = 100.0 * self.players_on(&latest.name) as f64 / latest.max_players as f64;
            if pct >= t.start_new_percentage && self.has_capacity(&t) { self.start_servers(&t.name, 1); }
        }
    }

    fn tail_screen(&mut self) {
        let Some((name, offset)) = self.screen.clone() else { return };
        let Some(path) = self.servers.get(&name).map(Server::log_path) else {
            self.screen = None;
            return self.info(format!("Screen closed: {name} is offline."));
        };
        let Ok(bytes) = std::fs::read(&path) else { return };
        let start = (offset as usize).min(bytes.len());
        let new = String::from_utf8_lossy(&bytes[start..]).into_owned();
        self.screen = Some((name.clone(), bytes.len() as u64));
        for line in new.lines().filter(|l| !l.trim().is_empty()) { self.info(format!("[{name}] {line}")); }
    }

    /// Graceful shutdown step: ask every server to stop; returns true once none are left.
    pub fn shutdown_step(&mut self) -> bool {
        if !self.shutdown {
            self.shutdown = true;
            self.queue.clear();
            self.info("Shutting down, stopping all servers...");
            let names: Vec<String> = self.servers.keys().cloned().collect();
            for n in names {
                let connected = self.servers[&n].conn.is_some();
                if connected { self.send(&n, packet("DisconnectPacket", vec!["CLOUD_SHUTDOWN".into()])); }
                self.stop_server(&n, !connected);
            }
        }
        self.servers.is_empty()
    }

    pub fn kill_all(&mut self) {
        let names: Vec<String> = self.servers.keys().cloned().collect();
        for n in names { self.kill(&n); self.cleanup(&n); }
    }

    pub fn server_json(&self, s: &Server) -> Value {
        let mut v = s.write();
        v["players"] = json!(self.players_on(&s.name));
        v["kind"] = json!(s.kind);
        v["uptime"] = json!(s.start_time.map(|t| t.elapsed().as_secs()));
        v
    }

    pub fn template_json(&self, t: &Template) -> Value {
        let mut v = json!(t);
        let servers: Vec<&Server> = self.servers.values().filter(|s| s.template == t.name).collect();
        v["servers"] = json!(servers.len());
        v["players"] = json!(servers.iter().map(|s| self.players_on(&s.name)).sum::<usize>());
        v
    }

    pub fn stats_json(&self) -> Value {
        json!({
            "version": VERSION, "cloudName": self.cfg.cloud_name, "uptime": self.started.elapsed().as_secs(),
            "servers": self.servers.len(), "templates": self.templates.len(), "groups": self.groups.len(), "players": self.players.len(),
            "cpuUsage": self.cpu, "memoryUsed": self.mem.0, "memoryTotal": self.mem.1,
        })
    }
}

/// The port can be opened for both UDP (RakNet) and TCP (Axolotl's NetherNet). TCP matters on Windows, which
/// reserves TCP-only port ranges (e.g. for Hyper-V) where a UDP bind still works but the server fails to start.
fn port_free(p: u16) -> bool {
    std::net::UdpSocket::bind(("0.0.0.0", p)).is_ok() && std::net::TcpListener::bind(("0.0.0.0", p)).is_ok()
}

/// True when a Bedrock server answers a ping on `port`. An extra check next to the bind test: a second socket can sometimes bind a UDP port a
/// server opened with SO_REUSEADDR, so ask the port directly.
fn bedrock_answers(port: u16) -> bool {
    const MAGIC: [u8; 16] = [0x00, 0xff, 0xff, 0x00, 0xfe, 0xfe, 0xfe, 0xfe, 0xfd, 0xfd, 0xfd, 0xfd, 0x12, 0x34, 0x56, 0x78];
    let Ok(sock) = std::net::UdpSocket::bind(("127.0.0.1", 0)) else { return false };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(200)));
    let mut ping = vec![0x01];
    ping.extend_from_slice(&0u64.to_be_bytes());
    ping.extend_from_slice(&MAGIC);
    ping.extend_from_slice(&0u64.to_be_bytes());
    sock.send_to(&ping, ("127.0.0.1", port)).is_ok() && sock.recv(&mut [0u8; 512]).is_ok()
}

/// In-game text the bridges show to players on the notification list.
fn notification_text(kind: &str, args: &Value) -> String {
    let a = |k: &str| args[k].as_str().unwrap_or("?").to_string();
    match kind {
        "SERVER_STARTING" => format!("§7{} §eis starting...", a("server")),
        "SERVER_STOPPING" => format!("§7{} §eis stopping...", a("server")),
        "SERVER_CRASHED" => format!("§7{} §ccrashed.", a("server")),
        "SERVER_START_FAILED" => format!("§7{} §cfailed to start.", a("server")),
        "SERVER_TIMED_OUT" => format!("§7{} §ctimed out.", a("server")),
        "SERVER_STOP_TIMED_OUT" => format!("§7{} §cdid not stop in time and was killed.", a("server")),
        "PLAYER_JOINED" => format!("§7{} §ajoined §7via {}.", a("player"), a("server")),
        "PLAYER_LEFT" => format!("§7{} §cleft §7from {}.", a("player"), a("server")),
        "PLAYER_SWITCHED_SERVER" => format!("§7{} §emoved §7from {} to {}.", a("player"), a("old_server"), a("new_server")),
        "PLAYER_JOIN_FAILED" => format!("§7{} §ccould not join {}: §7{}", a("player"), a("server"), a("reason")),
        "PLAYER_KICKED" => format!("§7{} §cwas kicked from {}: §7{}", a("player"), a("server"), a("reason")),
        other => other.to_string(),
    }
}

fn webhook_message(cloud: &str, kind: &str, args: &Value, crash: Option<&Value>) -> Value {
    let a = |k: &str| args[k].as_str().unwrap_or("?").to_string();
    let reason = || { let r = a("reason"); if r.is_empty() || r == "?" { "No reason applied.".to_string() } else { r } };
    let (title, desc, mut fields) = match kind {
        "SERVER_CRASHED" => ("Server Crash Report", "The cloud detected a crash on the following server:", vec![("Affected Server", a("server"))]),
        "SERVER_START_FAILED" => ("Server Start Failed", "The server failed to start.", vec![("Affected Server", a("server"))]),
        "SERVER_STOP_TIMED_OUT" => ("Server Timeout", "The server exceeded the time to stop, killed the process.", vec![("Affected Server", a("server"))]),
        "SERVER_TIMED_OUT" => ("Server Timeout", "The server did not respond to the cloud ping, killed the process.", vec![("Affected Server", a("server"))]),
        "PLAYER_JOIN_FAILED" => ("Player Join Failed", "The player tried to join but has been kicked during his login/join.", vec![("Affected Player", a("player")), ("Initial Server", a("server")), ("Reason", reason())]),
        _ => ("Player Kicked", "The player has been kicked.", vec![("Affected Player", a("player")), ("Server", a("server")), ("Reason", reason())]),
    };
    if let Some(c) = crash {
        let e = &c["error"];
        fields.push(("Error", format!("{}: {}", e["type"].as_str().unwrap_or("?"), e["message"].as_str().unwrap_or("?"))));
        fields.push(("File", format!("{} (L: {})", e["file"].as_str().unwrap_or("?"), e["line"])));
    }
    let fields: Vec<Value> = fields.into_iter().map(|(n, v)| json!({"name": format!("**{n}**"), "value": format!("> {}", v.chars().take(1000).collect::<String>())})).collect();
    json!({
        "username": format!("RustCL Notifications | {cloud}"),
        "embeds": [{ "title": format!("Notification | {title}"), "description": format!("`{desc}`"), "color": 0xFF0000, "fields": fields, "footer": {"text": format!("Notification Type: {kind}")} }]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ban_durations() {
        assert_eq!(parse_duration("30m"), Some(Some(1800)));
        assert_eq!(parse_duration("7d"), Some(Some(604800)));
        assert_eq!(parse_duration("perm"), Some(None));
        assert_eq!(parse_duration("0d"), None);
        assert_eq!(parse_duration("hacking"), None);
        assert_eq!(parse_duration(""), None);
        assert_eq!(parse_duration("5é"), None);
    }

    #[test]
    fn template_json_matches_v4_keys() {
        let t: Template = serde_json::from_str(r#"{"name":"Lobby","lobby":true,"templateType":"server","static":true,"maxServerCount":3}"#).unwrap();
        assert!(t.lobby && t.is_static && t.auto_start);
        assert_eq!(t.max_server_count, 3);
        let v = json!(t);
        for k in ["name", "lobby", "maintenance", "static", "alwaysCopyToStaticServers", "maxPlayerCount", "minServerCount", "maxServerCount", "startNewPercentage", "autoStart", "templateType"] {
            assert!(v.get(k).is_some(), "missing {k}");
        }
    }

    #[test]
    fn template_set_validates() {
        let mut t = Template::default();
        t.set("icon", &json!("textures/items/bow")).unwrap();
        assert!(t.set("icon", &json!("bow")).is_err());
        assert_eq!(t.icon, "textures/items/bow");
        t.set("icon", &json!("default")).unwrap();
        assert_eq!(t.icon, "");
        t.set("maxservercount", &json!("5")).unwrap();
        t.set("lobby", &json!("true")).unwrap();
        t.set("startNewPercentage", &json!(-3)).unwrap();
        assert_eq!((t.max_server_count, t.lobby, t.start_new_percentage), (5, true, 0.0));
        assert!(t.set("lobby", &json!("maybe")).is_err());
        assert!(t.set("nope", &json!(1)).is_err());
    }

    #[test]
    fn custom_message_routed_and_checked() {
        // to one server; the sender name in the payload is replaced by the real sender
        let (target, p) = custom_message("Lobby-1", &[json!("duels:queue"), json!("fake"), json!("Lobby-2"), json!({"a": 1})]).unwrap();
        assert_eq!(target.as_deref(), Some("Lobby-2"));
        assert_eq!((p[0].clone(), p[2].clone(), p[3].clone(), p[4].clone(), p[5].clone()),
            (json!("CustomMessagePacket"), json!("duels:queue"), json!("Lobby-1"), json!("Lobby-2"), json!({"a": 1})));
        // to everyone
        let (target, p) = custom_message("Lobby-1", &[json!("chat"), json!(""), json!(""), json!([1, 2])]).unwrap();
        assert!(target.is_none() && p[4].is_null());
        // rejected
        assert_eq!(custom_message("L", &[json!("bad channel!"), json!(""), json!(""), json!([])]).unwrap_err(), "bad channel");
        assert_eq!(custom_message("L", &[json!(""), json!(""), json!(""), json!([])]).unwrap_err(), "bad channel");
        assert_eq!(custom_message("L", &[json!("x".repeat(65)), json!(""), json!(""), json!([])]).unwrap_err(), "bad channel");
        assert_eq!(custom_message("L", &[json!("c"), json!(""), json!(""), json!("text")]).unwrap_err(), "data is not a JSON array");
        assert_eq!(custom_message("L", &[json!("c"), json!(""), json!(""), json!(["x".repeat(CUSTOM_DATA_MAX)])]).unwrap_err(), "data too large");
    }

    #[test]
    fn colors_stripped() {
        assert_eq!(strip_colors("§aHello §r§bWorld"), "Hello World");
    }
}

#[cfg(test)]
mod port_tests {
    #[test]
    fn port_taken_on_tcp_only_is_not_free() {
        let tcp = std::net::TcpListener::bind(("0.0.0.0", 0)).unwrap();
        let port = tcp.local_addr().unwrap().port();
        assert!(std::net::UdpSocket::bind(("0.0.0.0", port)).is_ok(), "UDP alone would call it free");
        assert!(!super::port_free(port));
        drop(tcp);
        assert!(super::port_free(port));
    }

    #[test]
    fn bedrock_answers_detects_a_listening_server() {
        let server = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let port = server.local_addr().unwrap().port();
        let echo = std::thread::spawn(move || {
            let mut buf = [0u8; 64];
            let (_, from) = server.recv_from(&mut buf).unwrap();
            server.send_to(b"pong", from).unwrap();
        });
        assert!(super::bedrock_answers(port));
        echo.join().unwrap();
        let closed = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        assert!(!super::bedrock_answers(closed));
    }
}
