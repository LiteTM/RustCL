//! HTTP API (v4 routes, `auth-key` header) plus the built-in web panel at `/`.
use crate::cloud::{lock, Pending, Shared, Template};
use crate::{console, files, navigator, paths};
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

type Res = Result<Json<Value>, (StatusCode, Json<Value>)>;
type Fail = (StatusCode, Json<Value>);

/// Largest plugin, pack or zipped world the web panel accepts.
const UPLOAD_LIMIT: usize = 1024 * 1024 * 1024;

fn err(code: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<Value>) { (code, Json(json!({ "error": msg.into() }))) }
fn not_found(what: &str) -> (StatusCode, Json<Value>) { err(StatusCode::NOT_FOUND, format!("{what} not found")) }
fn ok() -> Res { Ok(Json(json!({ "success": true }))) }
fn done(r: Result<(), String>) -> Res { r.map(|_| Json(json!({ "success": true }))).map_err(|e| err(StatusCode::BAD_REQUEST, e)) }
fn field<'a>(body: &'a Value, k: &str) -> &'a str { body[k].as_str().unwrap_or("") }
fn names(body: &Value) -> Vec<String> {
    match &body["templates"] {
        Value::Array(a) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        Value::String(s) => s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
        _ => vec![],
    }
}

pub fn router(shared: Shared) -> Router {
    let v1 = Router::new()
        .route("/stats", get(stats))
        .route("/console", get(console_lines).post(console_run))
        .route("/servers", get(servers))
        .route("/servers/start", post(server_start))
        .route("/servers/stopAll", post(server_stop_all))
        .route("/servers/{name}", get(server_info))
        .route("/servers/{name}/logs", get(server_logs))
        .route("/servers/{name}/stop", post(server_stop))
        .route("/servers/{name}/restart", post(server_restart))
        .route("/servers/{name}/save", post(server_save))
        .route("/servers/{name}/execute", post(server_execute))
        .route("/players", get(players))
        .route("/players/{name}", get(player_info))
        .route("/players/{name}/kick", post(player_kick))
        .route("/players/{name}/text", post(player_text))
        .route("/players/{name}/transfer", post(player_transfer))
        .route("/players/{name}/profile", get(player_profile))
        .route("/players/{name}/ban", post(player_ban).delete(player_unban))
        .route("/players/{name}/warnings", post(player_warn).delete(player_clear_warnings))
        .route("/players/{name}/command", post(player_command))
        .route("/bans", get(bans))
        .route("/templates", get(templates).post(template_create))
        .route("/templates/{name}", get(template_info).patch(template_edit).delete(template_remove))
        .route("/templates/{name}/files", get(template_files))
        .route("/templates/{name}/files/{dir}/{file}", put(template_upload).layer(DefaultBodyLimit::max(UPLOAD_LIMIT)).delete(template_delete_file))
        .route("/templates/{name}/settings", put(template_settings))
        .route("/templates/{name}/clone", post(template_clone))
        .route("/templates/{name}/data", get(data_list))
        .route("/templates/{name}/data/file", get(data_read).put(data_write).delete(data_delete))
        .route("/navigator", get(navigator_status).patch(navigator_edit))
        .route("/navigator/textures", get(|| async { navigator::TEXTURES }))
        .route("/navigator/{name}", post(navigator_install))
        .route("/kits", get(kit_list).post(kit_install))
        .route("/groups", get(groups).post(group_create))
        .route("/groups/{name}", get(group_info).delete(group_remove))
        .route("/groups/{name}/templates", post(group_add).delete(group_del))
        .route("/maintenance", get(maint_list).post(maint_add).delete(maint_del))
        .route("/managers", get(manager_list).post(manager_add).delete(manager_del))
        .route("/notifications", get(notif_list).post(notif_add).delete(notif_del))
        .route("/modules", get(modules).post(module_set))
        .layer(middleware::from_fn_with_state(shared.clone(), auth));
    Router::new()
        .route("/", get(|| async { Html(include_str!("panel.html")) }))
        .route("/textures/{*name}", get(texture))
        .route("/health", get(|| async { Json(json!({ "status": "ok" })) }))
        .nest("/v1", v1)
        .with_state(shared)
}

async fn auth(State(s): State<Shared>, headers: HeaderMap, req: Request, next: Next) -> Response {
    let key = lock(&s).cfg.http_server.auth_key.clone();
    if headers.get("auth-key").and_then(|v| v.to_str().ok()) == Some(key.as_str()) { next.run(req).await } else { StatusCode::FORBIDDEN.into_response() }
}

async fn stats(State(s): State<Shared>) -> Json<Value> { Json(lock(&s).stats_json()) }

async fn console_lines(State(s): State<Shared>, Query(q): Query<HashMap<String, u64>>) -> Json<Value> {
    let c = lock(&s);
    let since = q.get("since").copied().unwrap_or(0);
    let lines: Vec<&String> = c.log_lines.iter().filter(|(i, _)| *i > since).map(|(_, l)| l).collect();
    Json(json!({ "lines": lines, "next": c.log_seq }))
}

async fn console_run(State(s): State<Shared>, Json(b): Json<Value>) -> Json<Value> {
    let mut c = lock(&s);
    let line = field(&b, "command").to_string();
    c.info(format!("> {line}"));
    let out = console::run(&mut c, &line);
    for l in &out { c.info(l); }
    Json(json!({ "output": out }))
}

async fn servers(State(s): State<Shared>) -> Json<Value> {
    let c = lock(&s);
    Json(Value::Array(c.servers.values().map(|x| c.server_json(x)).collect()))
}

async fn server_info(State(s): State<Shared>, Path(name): Path<String>) -> Res {
    let c = lock(&s);
    let n = c.find_server(&name).ok_or(not_found("server"))?;
    Ok(Json(c.server_json(&c.servers[&n])))
}

async fn server_logs(State(s): State<Shared>, Path(name): Path<String>, Query(q): Query<HashMap<String, usize>>) -> Res {
    let path = {
        let c = lock(&s);
        let n = c.find_server(&name).ok_or(not_found("server"))?;
        c.servers[&n].log_path()
    };
    Ok(Json(json!({ "logs": files::tail(&path, q.get("lines").copied().unwrap_or(200)) })))
}

async fn server_start(State(s): State<Shared>, Json(b): Json<Value>) -> Res {
    let mut c = lock(&s);
    let t = field(&b, "template").to_string();
    if !c.templates.contains_key(&t) { return Err(not_found("template")); }
    let started = c.start_servers(&t, b["count"].as_u64().unwrap_or(1).max(1) as usize);
    if started.is_empty() { return Err(err(StatusCode::CONFLICT, "max servers reached or no free port")); }
    Ok(Json(json!({ "servers": started })))
}

async fn server_stop(State(s): State<Shared>, Path(name): Path<String>, body: Option<Json<Value>>) -> Res {
    let force = body.is_some_and(|Json(b)| b["force"].as_bool().unwrap_or(false));
    let stopped = lock(&s).stop(&name, force);
    if stopped.is_empty() { return Err(not_found("server")); }
    Ok(Json(json!({ "servers": stopped })))
}

async fn server_restart(State(s): State<Shared>, Path(name): Path<String>, body: Option<Json<Value>>) -> Res {
    let force = body.is_some_and(|Json(b)| b["force"].as_bool().unwrap_or(false));
    let names = lock(&s).restart(&name, force);
    if names.is_empty() { return Err(not_found("server")); }
    Ok(Json(json!({ "servers": names })))
}

async fn server_stop_all(State(s): State<Shared>, body: Option<Json<Value>>) -> Json<Value> {
    let force = body.is_some_and(|Json(b)| b["force"].as_bool().unwrap_or(false));
    Json(json!({ "servers": lock(&s).stop_all(force) }))
}

async fn server_save(State(s): State<Shared>, Path(name): Path<String>) -> Res {
    if lock(&s).save_server(&name, None) { ok() } else { Err(not_found("server")) }
}

async fn server_execute(State(s): State<Shared>, Path(name): Path<String>, Json(b): Json<Value>) -> Res {
    let (tx, rx) = tokio::sync::oneshot::channel();
    if !lock(&s).execute(&name, field(&b, "command"), Pending::Http(tx)) { return Err(err(StatusCode::NOT_FOUND, "server not found or not connected")); }
    match tokio::time::timeout(Duration::from_secs(6), rx).await {
        Ok(Ok(v)) if v.get("error").is_none() => Ok(Json(v)),
        _ => Err(err(StatusCode::GATEWAY_TIMEOUT, "Request timeout")),
    }
}

async fn players(State(s): State<Shared>) -> Json<Value> { Json(json!(lock(&s).players.values().collect::<Vec<_>>())) }

async fn player_info(State(s): State<Shared>, Path(name): Path<String>) -> Res {
    let c = lock(&s);
    let p = c.find_player(&name).ok_or(not_found("player"))?;
    Ok(Json(json!(c.players[&p])))
}

async fn player_kick(State(s): State<Shared>, Path(name): Path<String>, body: Option<Json<Value>>) -> Res {
    let c = lock(&s);
    let p = c.find_player(&name).ok_or(not_found("player"))?;
    let reason = body.map(|Json(b)| field(&b, "reason").to_string()).unwrap_or_default();
    c.kick(&p, &reason, "");
    ok()
}

async fn player_text(State(s): State<Shared>, Path(name): Path<String>, Json(b): Json<Value>) -> Res {
    let c = lock(&s);
    let p = c.find_player(&name).ok_or(not_found("player"))?;
    let kind = b["type"].as_str().unwrap_or("MESSAGE").to_uppercase();
    c.send_text(&p, field(&b, "text"), &kind);
    ok()
}

async fn player_transfer(State(s): State<Shared>, Path(name): Path<String>, Json(b): Json<Value>) -> Res {
    let c = lock(&s);
    let p = c.find_player(&name).ok_or(not_found("player"))?;
    let target = c.find_server(field(&b, "server")).ok_or(not_found("server"))?;
    c.transfer(&p, &target);
    ok()
}

async fn player_profile(State(s): State<Shared>, Path(name): Path<String>) -> Res {
    if !valid_player(&name) { return Err(err(StatusCode::BAD_REQUEST, "invalid player name")); }
    Ok(Json(lock(&s).player_profile(&name)))
}

/// Letters, digits, spaces and _ - . up to 32 characters, so junk never reaches the ban and warning lists.
fn valid_player(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty() && n.chars().count() <= 32 && n.chars().all(|c| c.is_alphanumeric() || c == ' ' || c == '_' || c == '-' || c == '.')
}

/// `{"reason": "...", "duration": "7d"}`; an empty or missing duration is permanent.
async fn player_ban(State(s): State<Shared>, Path(name): Path<String>, Json(b): Json<Value>) -> Res {
    if !valid_player(&name) { return Err(err(StatusCode::BAD_REQUEST, "invalid player name")); }
    let d = field(&b, "duration").trim();
    let secs = if d.is_empty() { None } else { crate::cloud::parse_duration(d).ok_or(err(StatusCode::BAD_REQUEST, "duration must look like 30m, 12h, 7d, 2w or perm"))? };
    let ban = lock(&s).ban(&name, field(&b, "reason").trim(), secs, "Web panel");
    Ok(Json(json!(ban)))
}

async fn player_unban(State(s): State<Shared>, Path(name): Path<String>) -> Res {
    if lock(&s).unban(&name) { ok() } else { Err(not_found("ban")) }
}

async fn player_warn(State(s): State<Shared>, Path(name): Path<String>, Json(b): Json<Value>) -> Res {
    if !valid_player(&name) { return Err(err(StatusCode::BAD_REQUEST, "invalid player name")); }
    let reason = field(&b, "reason").trim();
    if reason.is_empty() { return Err(err(StatusCode::BAD_REQUEST, "a warning needs a reason")); }
    Ok(Json(json!({ "warnings": lock(&s).warn_player(&name, reason, "Web panel") })))
}

async fn player_clear_warnings(State(s): State<Shared>, Path(name): Path<String>) -> Json<Value> {
    Json(json!({ "cleared": lock(&s).clear_warnings(&name) }))
}

/// Runs one of a few fixed commands on the server the player is on: `{"action": "gamemode", "value": "creative"}`.
async fn player_command(State(s): State<Shared>, Path(name): Path<String>, Json(b): Json<Value>) -> Res {
    let (server, player) = {
        let c = lock(&s);
        let p = c.find_player(&name).ok_or(not_found("online player"))?;
        let server = c.players[&p].current_server.clone().ok_or(err(StatusCode::CONFLICT, "the player is not on a server yet"))?;
        (server, p)
    };
    let quoted = format!("\"{}\"", player.replace('"', ""));
    let command = match (field(&b, "action"), field(&b, "value")) {
        ("gamemode", m @ ("survival" | "creative" | "adventure" | "spectator")) => format!("gamemode {m} {quoted}"),
        ("kill", _) => format!("kill {quoted}"),
        ("clear", _) => format!("clear {quoted}"),
        ("effects", _) => format!("effect {quoted} clear"),
        _ => return Err(err(StatusCode::BAD_REQUEST, "unknown action")),
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    if !lock(&s).execute(&server, &command, Pending::Http(tx)) { return Err(err(StatusCode::NOT_FOUND, "the player's server is not connected")); }
    lock(&s).info(format!("Web panel: ran '{command}' on {server}"));
    match tokio::time::timeout(Duration::from_secs(6), rx).await {
        Ok(Ok(v)) if v.get("error").is_none() => Ok(Json(v)),
        _ => Err(err(StatusCode::GATEWAY_TIMEOUT, "Request timeout")),
    }
}

async fn bans(State(s): State<Shared>) -> Json<Value> {
    let mut c = lock(&s);
    let names: Vec<String> = c.bans.keys().cloned().collect();
    for n in names { c.active_ban(&n); }
    Json(json!(c.bans.values().collect::<Vec<_>>()))
}

async fn template_clone(State(s): State<Shared>, Path(name): Path<String>, Json(b): Json<Value>) -> Res {
    done(lock(&s).clone_template(&name, field(&b, "name").trim()))
}

async fn templates(State(s): State<Shared>) -> Json<Value> {
    let c = lock(&s);
    Json(Value::Array(c.templates.values().map(|t| c.template_json(t)).collect()))
}

async fn template_info(State(s): State<Shared>, Path(name): Path<String>) -> Res {
    let c = lock(&s);
    let t = c.templates.get(&name).ok_or(not_found("template"))?;
    Ok(Json(c.template_json(t)))
}

async fn template_create(State(s): State<Shared>, Json(b): Json<Value>) -> Res {
    let mut t: Template = serde_json::from_value(b.clone()).map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    t.template_type = t.kind().to_string();
    if t.kind() == "proxy" && b.get("maxServerCount").is_none() { t.max_server_count = 1; t.start_new_percentage = 0.0; }
    done(lock(&s).create_template(t))
}

async fn template_edit(State(s): State<Shared>, Path(name): Path<String>, Json(b): Json<Value>) -> Res {
    let changes: Vec<(String, Value)> = b.as_object().map(|m| m.iter().filter(|(k, _)| Template::EDITABLE.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    done(lock(&s).edit_template(&name, &changes))
}

async fn template_remove(State(s): State<Shared>, Path(name): Path<String>) -> Res { done(lock(&s).remove_template(&name)) }

/// A template's folder and kind; file work happens after the cloud lock is released.
fn template_dir(s: &Shared, name: &str) -> Result<(std::path::PathBuf, String), Fail> {
    let c = lock(s);
    let t = c.templates.get(name).ok_or(not_found("template"))?;
    Ok((t.path(), t.kind().to_string()))
}

fn editable_entry(kind: &str, dir: &str, file: &str) -> Result<(), Fail> {
    if !files::editable_dirs(kind).contains(&dir) { return Err(err(StatusCode::BAD_REQUEST, format!("{dir} cannot be edited in a {kind} template"))); }
    if !files::safe_name(file) { return Err(err(StatusCode::BAD_REQUEST, "invalid file name")); }
    Ok(())
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Result<T, Fail> {
    tokio::task::spawn_blocking(f).await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_REQUEST, format!("{e:#}")))
}

async fn template_files(State(s): State<Shared>, Path(name): Path<String>) -> Res {
    let (path, kind) = template_dir(&s, &name)?;
    let file = files::config_file(&kind);
    let k = kind.clone();
    let spawn = { let c = lock(&s); c.templates.get(&name).filter(|_| kind == "server").map(|t| c.spawn_world(t)) };
    let spawn = spawn.map(|(world, shipped)| json!({ "name": world, "inTemplate": shipped }));
    blocking(move || {
        let dirs: serde_json::Map<String, Value> = files::editable_dirs(&k).iter().map(|d| (d.to_string(), json!(files::list_entries(&path.join(d))))).collect();
        // Without its own file the template uses the global one, so the editor starts from that.
        let (text, inherited) = match std::fs::read_to_string(path.join(file)) {
            Ok(t) => (t, false),
            Err(_) => (std::fs::read_to_string(paths::global(&k).join(file)).unwrap_or_default(), true),
        };
        Ok(json!({ "kind": k, "dirs": dirs, "spawnWorld": spawn, "settings": { "file": file, "text": text, "inherited": inherited } }))
    }).await.map(Json)
}

async fn template_upload(State(s): State<Shared>, Path((name, dir, file)): Path<(String, String, String)>, body: Bytes) -> Res {
    let (path, kind) = template_dir(&s, &name)?;
    editable_entry(&kind, &dir, &file)?;
    let target = path.join(&dir);
    let worlds = dir == "worlds";
    let added = blocking(move || files::add_entry(&target, worlds, &file, &body)).await?;
    let mut c = lock(&s);
    c.info(format!("Web panel: added {dir}/{added} to template {name}"));
    let spawn = if worlds { c.adopt_spawn_world(&name, true) } else { None };
    Ok(Json(json!({ "name": added, "spawnWorld": spawn })))
}

async fn template_delete_file(State(s): State<Shared>, Path((name, dir, file)): Path<(String, String, String)>) -> Res {
    let (path, kind) = template_dir(&s, &name)?;
    editable_entry(&kind, &dir, &file)?;
    let target = path.join(&dir).join(&file);
    if !blocking(move || files::remove_entry(&target)).await? { return Err(not_found("file")); }
    lock(&s).info(format!("Web panel: deleted {dir}/{file} from template {name}"));
    ok()
}

/// Saves the template's server.properties (config.yml for proxies). Empty text deletes it, so the global file applies.
async fn template_settings(State(s): State<Shared>, Path(name): Path<String>, text: String) -> Res {
    let (path, kind) = template_dir(&s, &name)?;
    let file = path.join(files::config_file(&kind));
    blocking(move || {
        if text.trim().is_empty() { let _ = std::fs::remove_file(&file); } else { std::fs::write(&file, text)?; }
        Ok(())
    }).await?;
    lock(&s).info(format!("Web panel: saved {} of template {name}", files::config_file(&kind)));
    ok()
}

/// The template's plugin data folder and the file `?path=Plugin/config.yml` in it.
fn data_file(s: &Shared, name: &str, q: &HashMap<String, String>) -> Result<(std::path::PathBuf, String), Fail> {
    let (path, kind) = template_dir(s, name)?;
    let rel = q.get("path").map(String::as_str).unwrap_or("");
    let file = files::data_path(&path.join(files::data_dir(&kind)), rel).ok_or(err(StatusCode::BAD_REQUEST, "invalid path; use Plugin/file.yml"))?;
    Ok((file, rel.to_string()))
}

async fn data_list(State(s): State<Shared>, Path(name): Path<String>) -> Res {
    let (path, kind) = template_dir(&s, &name)?;
    let dir = files::data_dir(&kind);
    blocking(move || Ok(json!({ "dir": dir, "files": files::list_data(&path.join(dir)) }))).await.map(Json)
}

async fn data_read(State(s): State<Shared>, Path(name): Path<String>, Query(q): Query<HashMap<String, String>>) -> Res {
    let (file, _) = data_file(&s, &name, &q)?;
    blocking(move || files::read_data(&file)).await.map(|text| Json(json!({ "text": text })))
}

async fn data_write(State(s): State<Shared>, Path(name): Path<String>, Query(q): Query<HashMap<String, String>>, text: String) -> Res {
    let (file, rel) = data_file(&s, &name, &q)?;
    if text.len() as u64 > files::DATA_FILE_MAX { return Err(err(StatusCode::BAD_REQUEST, "the file is larger than 1 MB")); }
    blocking(move || files::write_data(&file, &text)).await?;
    lock(&s).info(format!("Web panel: saved plugin data {rel} of template {name}"));
    ok()
}

async fn data_delete(State(s): State<Shared>, Path(name): Path<String>, Query(q): Query<HashMap<String, String>>) -> Res {
    let (file, rel) = data_file(&s, &name, &q)?;
    if !blocking(move || files::remove_entry(&file)).await? { return Err(not_found("file")); }
    lock(&s).info(format!("Web panel: deleted plugin data {rel} of template {name}"));
    ok()
}

async fn navigator_status(State(s): State<Shared>) -> Res {
    let menu = lock(&s).menu.clone();
    let only = move |keys: [&str; 2]| json!(menu.iter().filter(|(k, _)| keys.contains(&k.as_str())).collect::<std::collections::BTreeMap<_, _>>());
    let mut list: Vec<(bool, String, std::path::PathBuf)> = lock(&s).templates.values().filter(|t| t.kind() == "server").map(|t| (!t.lobby, t.name.clone(), t.path())).collect();
    list.sort();
    blocking(move || {
        let mut status = navigator::status(&list.into_iter().map(|(_, n, p)| (n, p)).collect::<Vec<_>>());
        status["icons"] = only(crate::cloud::MENU_BUTTONS);
        status["titles"] = only(crate::cloud::MENU_TITLES);
        Ok(status)
    }).await.map(Json)
}

/// Sets what belongs to the whole menu, any of: `{"server": "<icon>", "back": "<icon>", "title": "<text>", "modeTitle": "<text>"}`.
async fn navigator_edit(State(s): State<Shared>, Json(b): Json<Value>) -> Res {
    let mut c = lock(&s);
    for (key, value) in b.as_object().into_iter().flatten() {
        c.set_menu(key, value.as_str().unwrap_or("")).map_err(|e| err(StatusCode::BAD_REQUEST, e))?;
    }
    ok()
}

/// Adds or updates RustNav in a template.
async fn navigator_install(State(s): State<Shared>, Path(name): Path<String>) -> Res {
    let (path, kind) = template_dir(&s, &name)?;
    if kind != "server" { return Err(err(StatusCode::BAD_REQUEST, "RustNav only runs on PocketMine templates")); }
    blocking(move || navigator::install(&path)).await?;
    lock(&s).info(format!("Web panel: installed RustNav in template {name}"));
    ok()
}

/// A game texture for the icon picker. An <img> cannot send the auth-key, so this route has none; it only answers for
/// the pictures of the game that are in the list.
async fn texture(Path(name): Path<String>) -> Response {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(12);
    let _slot = SLOTS.acquire().await;
    let name = name.strip_suffix(".png").unwrap_or(&name).to_string();
    match blocking(move || navigator::texture(&name)).await {
        Ok(Some(png)) => ([("content-type", "image/png"), ("cache-control", "public, max-age=604800")], png).into_response(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(_) => StatusCode::BAD_GATEWAY.into_response(),
    }
}

async fn kit_list() -> Json<Value> {
    Json(Value::Array(crate::kits::KITS.iter().map(|k| json!({ "id": k.id, "title": k.title, "about": k.about, "group": k.group, "templates": k.template_names() })).collect()))
}

async fn kit_install(State(s): State<Shared>, Json(b): Json<Value>) -> Res {
    let kit = crate::kits::find(field(&b, "kit")).ok_or(not_found("starter kit"))?;
    let mut c = lock(&s);
    let out = kit.install(&mut c).map_err(|e| err(StatusCode::BAD_REQUEST, e))?;
    for l in &out { c.info(l); }
    Ok(Json(json!({ "output": out })))
}

async fn groups(State(s): State<Shared>) -> Json<Value> { Json(json!(lock(&s).groups.values().collect::<Vec<_>>())) }

async fn group_info(State(s): State<Shared>, Path(name): Path<String>) -> Res {
    lock(&s).groups.get(&name).map(|g| Json(json!(g))).ok_or(not_found("group"))
}

async fn group_create(State(s): State<Shared>, Json(b): Json<Value>) -> Res { done(lock(&s).create_group(field(&b, "name"), names(&b))) }
async fn group_remove(State(s): State<Shared>, Path(name): Path<String>) -> Res { done(lock(&s).remove_group(&name)) }
async fn group_add(State(s): State<Shared>, Path(name): Path<String>, Json(b): Json<Value>) -> Res { done(lock(&s).group_templates(&name, &names(&b), true)) }
async fn group_del(State(s): State<Shared>, Path(name): Path<String>, Json(b): Json<Value>) -> Res { done(lock(&s).group_templates(&name, &names(&b), false)) }

async fn maint_list(State(s): State<Shared>) -> Json<Value> { Json(json!(lock(&s).maintenance)) }
async fn maint_add(State(s): State<Shared>, Json(b): Json<Value>) -> Res { lock(&s).set_maintenance(field(&b, "player"), true); ok() }
async fn maint_del(State(s): State<Shared>, Json(b): Json<Value>) -> Res { lock(&s).set_maintenance(field(&b, "player"), false); ok() }
async fn manager_list(State(s): State<Shared>) -> Json<Value> { Json(json!(lock(&s).managers)) }
async fn manager_add(State(s): State<Shared>, Json(b): Json<Value>) -> Res { lock(&s).set_manager(field(&b, "player"), true); ok() }
async fn manager_del(State(s): State<Shared>, Json(b): Json<Value>) -> Res { lock(&s).set_manager(field(&b, "player"), false); ok() }
async fn notif_list(State(s): State<Shared>) -> Json<Value> { Json(json!(lock(&s).notify_list)) }
async fn notif_add(State(s): State<Shared>, Json(b): Json<Value>) -> Res { lock(&s).set_notifications(field(&b, "player"), true); ok() }
async fn notif_del(State(s): State<Shared>, Json(b): Json<Value>) -> Res { lock(&s).set_notifications(field(&b, "player"), false); ok() }
async fn modules(State(s): State<Shared>) -> Json<Value> { Json(json!(lock(&s).modules)) }

async fn module_set(State(s): State<Shared>, Json(b): Json<Value>) -> Res {
    let mut c = lock(&s);
    let m = field(&b, "module").to_string();
    if !c.modules.contains_key(&m) { return Err(not_found("module")); }
    c.modules.insert(m, b["enabled"].as_bool().unwrap_or(false));
    c.save_lists();
    c.sync_lists();
    ok()
}
