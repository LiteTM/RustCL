mod cloud;
mod config;
mod console;
mod files;
mod http;
mod kits;
mod network;
mod paths;
mod protocol;
mod software;
mod update;

use cloud::{lock, Cloud};
use std::io::{BufRead, IsTerminal, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("[31mFatal: {e:#}[0m");
        // Started by double-click, the window would close before the error can be read.
        if std::io::stdin().is_terminal() {
            eprint!("
Press Enter to close.");
            let _ = std::io::stdin().lock().read_line(&mut String::new());
        }
        std::process::exit(1);
    }
}

/// Explains the usual cause of a failed bind: another RustCL already running in the background.
fn bind_error(addr: &str, key: &str, e: &dyn std::fmt::Display, in_use: bool) -> anyhow::Error {
    if in_use {
        anyhow::anyhow!("port {addr} is already in use. RustCL is probably already running (check your other windows and the taskbar); close it first, or change {key} in storage/config.json.")
    } else {
        anyhow::anyhow!("cannot listen on {addr}: {e}")
    }
}

fn addr_in_use(e: &anyhow::Error) -> bool {
    e.downcast_ref::<std::io::Error>().is_some_and(|io| io.kind() == std::io::ErrorKind::AddrInUse)
}

pub const BANNER: &str = r#"
 ____            _    ____ _
|  _ \ _   _ ___| |_ / ___| |
| |_) | | | / __| __| |   | |
|  _ <| |_| \__ \ |_| |___| |___
|_| \_\\__,_|___/\__|\____|_____|
"#;

async fn run() -> anyhow::Result<()> {
    println!("\x1b[38;5;208m{BANNER}\x1b[0m\x1b[90m  cloud for PocketMine-MP + WaterdogPE · v{}\x1b[0m\n", cloud::VERSION);
    let root = std::env::args().nth(1).map(std::path::PathBuf::from).unwrap_or(std::env::current_dir()?);
    paths::init(std::path::absolute(&root)?)?;
    let config_path = paths::storage().join("config.json");
    let first_run = !config_path.exists();
    let mut cfg: config::MainConfig = config::load(&config_path)?;
    let mut kit = None;
    if first_run && std::io::stdin().is_terminal() {
        kit = setup(&mut cfg);
        config::save(&config_path, &cfg)?;
    }
    if cfg.check_updates { tokio::task::block_in_place(|| update::check(std::io::stdin().is_terminal())); }
    let ss: config::ServerSettings = config::load(&paths::storage().join("server_settings.yml"))?;
    let logs: config::LogSettings = config::load(&paths::storage().join("log_settings.yml"))?;
    files::write_global_defaults(&paths::global)?;
    // Leftovers of a cloud that was killed; nothing can be running from tmp/ yet.
    for e in std::fs::read_dir(paths::tmp())?.flatten() { let _ = std::fs::remove_dir_all(e.path()); }

    let shared = Arc::new(Mutex::new(Cloud::new(cfg.clone(), ss, logs)));
    let net_addr = format!("{}:{}", cfg.network.address, cfg.network.port);
    network::listen(shared.clone(), net_addr.clone(), cfg.network.packet_size_limit).await
        .map_err(|e| bind_error(&net_addr, "network.port", &e, addr_in_use(&e)))?;
    lock(&shared).success(format!("RustCL {} started in {}", cloud::VERSION, paths::root().display()));
    lock(&shared).success(format!("Cloud network listening on {net_addr}"));
    if let Some(k) = kit {
        let mut c = lock(&shared);
        let out = k.install(&mut c).unwrap_or_else(|e| vec![e]);
        for l in out { c.info(l); }
    }

    if cfg.http_server.enabled {
        let addr = format!("{}:{}", cfg.http_server.address, cfg.http_server.port);
        let listener = tokio::net::TcpListener::bind(&addr).await.map_err(|e| bind_error(&addr, "httpServer.port", &e, e.kind() == std::io::ErrorKind::AddrInUse))?;
        let app = http::router(shared.clone());
        tokio::spawn(async move { let _ = axum::serve(listener, app).await; });
        lock(&shared).success(format!("Web panel + HTTP API on http://{addr} (auth-key in storage/config.json)"));
    }

    let console_shared = shared.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let mut c = lock(&console_shared);
            for out in console::run(&mut c, &line) { println!("\x1b[38;5;208m│\x1b[0m {out}"); }
        }
    });

    lock(&shared).info("Type 'help' for commands.");
    let mut ticker = tokio::time::interval(Duration::from_millis(50));
    let mut deadline = None;
    loop {
        tokio::select! {
            _ = ticker.tick() => {}
            _ = tokio::signal::ctrl_c() => { lock(&shared).shutdown_step(); }
        }
        let mut c = lock(&shared);
        c.on_tick(&shared);
        if c.shutdown {
            let started = *deadline.get_or_insert_with(std::time::Instant::now);
            if c.shutdown_step() || started.elapsed() > Duration::from_secs(12) {
                c.kill_all();
                c.success("Goodbye.");
                break;
            }
        }
    }
    // Let background folder cleanup (log archiving, temp folder deletion) finish.
    let waited = std::time::Instant::now();
    while cloud::CLEANUPS.load(std::sync::atomic::Ordering::SeqCst) > 0 && waited.elapsed() < Duration::from_secs(15) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok(())
}

/// First-run questions (Enter keeps the default), like v4's ConfigSetup.
fn setup(cfg: &mut config::MainConfig) -> Option<&'static kits::Kit> {
    let ask = |q: &str, def: &str| -> String {
        print!("\x1b[38;5;208m?\x1b[0m {q} \x1b[90m[{def}]\x1b[0m: ");
        let _ = std::io::stdout().flush();
        let mut s = String::new();
        let _ = std::io::stdin().read_line(&mut s);
        let s = s.trim();
        if s.is_empty() { def.to_string() } else { s.to_string() }
    };
    println!("Welcome to RustCL! First-time setup, press Enter to keep a default.");
    cfg.network.port = ask("Cloud network port", &cfg.network.port.to_string()).parse().unwrap_or(cfg.network.port);
    cfg.http_server.port = ask("Web panel / HTTP API port", &cfg.http_server.port.to_string()).parse().unwrap_or(cfg.http_server.port);
    let open = ask("Make the web panel reachable from other machines? (yes/no)", "no");
    if open.starts_with('y') { cfg.http_server.address = "0.0.0.0".into(); }
    println!("Web panel key: {}", cfg.http_server.auth_key);
    println!("Starter kits:");
    for k in kits::KITS { println!("  {:<10} {}: {}", k.id, k.title, k.about); }
    kits::find(&ask("Starter kit to set up (practice, survival or none)", "none"))
}
