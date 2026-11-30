<div align="center">

```
 ____            _    ____ _
|  _ \ _   _ ___| |_ / ___| |
| |_) | | | / __| __| |   | |
|  _ <| |_| \__ \ |_| |___| |___
|_| \_\\__,_|___/\__|\____|_____|
```

**Cloud system in Rust (WaterdogPE + PMMP)**

[![Rust](https://img.shields.io/badge/Rust-2021-ff8700?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-ff8700)](#build)
[![PocketMine-MP](https://img.shields.io/badge/PocketMine--MP-5-ff8700)](https://github.com/pmmp/PocketMine-MP)
[![WaterdogPE](https://img.shields.io/badge/WaterdogPE-proxy-ff8700)](https://github.com/WaterdogPE/WaterdogPE)
[![Protocol](https://img.shields.io/badge/CloudBridge-compatible-3fb950)](https://github.com/PocketCloudSystem/CloudBridge)
[![Version](https://img.shields.io/badge/version-1.0.0-555)](rustcl/Cargo.toml)

</div>

RustCL is a **complete rewrite of [PocketCloud](https://github.com/PocketCloudSystem/PocketCloud)** (the PHP v4
edition for PocketMine-MP) in Rust. It is one native binary with no PHP runtime for the cloud itself, and it runs
on Windows and Linux. It speaks the same network protocol as PocketCloud v4, so the official **CloudBridge**
plugins (PocketMine `.phar` and WaterdogPE `.jar`) work unchanged.

- **Terminal app** (`rustcl`): orange console, every v4 command
- **Web panel** at `http://127.0.0.1:8000`: dashboard, servers with live logs and console, templates, players, groups, maintenance list, modules
- **HTTP API** at `/v1/...` with the `auth-key` header (v4 routes)

## Build

```
cargo build --release
```

The binary is `target/release/rustcl` (`rustcl.exe` on Windows).

On Windows with the GNU toolchain you also need MinGW (`winget install BrechtSanders.WinLibs.POSIX.UCRT`) on PATH.
The MSVC toolchain with the Visual Studio Build Tools also works.

## Run

```
rustcl            # uses the current folder as the cloud folder
rustcl D:\cloud   # or pass a folder
```

The first start asks a few setup questions and prints the web panel key.

```
template create Proxy proxy
template create Lobby server lobby
```

RustCL downloads what a template needs the first time one of its servers starts:

- PocketMine-MP
- the PHP binary (pmmp builds; zip on Windows, tar.gz on Linux)
- WaterdogPE
- the CloudBridge plugins

WaterdogPE needs Java 17 or newer installed.

### Windows notes

PocketCloud v4 only supported Linux. Its CloudBridge plugins read Linux-only `/proc` files and shut the server down
on Windows. On Windows, RustCL patches the downloaded bridges once:

- the `.phar` with the downloaded PHP binary
- the `.jar` with the class in [`rustcl/patches/`](rustcl/patches/ProcessUtils.java)

Both then fall back to the runtime's own memory numbers.

Windows locks the files of a running world, so `server save` only replaces worlds it could copy completely. A
world that's in use keeps its previous template copy. Stop the server, or use a static template, to save it.

## What it does

- Starts the template's minimum number of servers, and starts one more when the newest server reaches `startNewPercentage` full.
- Restarts crashed and timed-out servers. It reads PocketMine crash dumps, writes a report to `storage/crashes/servers/`, and can post to a Discord webhook.
- Registers servers with WaterdogPE on its own. Players who join a sub-server directly are kicked while a proxy runs.
- Static templates keep their world folder. Other servers run in `tmp/<uuid>/` and are deleted when they stop, after the log is archived to `templates/<name>/cloud_log_archive/`.
- `server save` runs `save-all` and copies the worlds and player files back into the template.
- Server groups (`groups/<name>/` is copied into every server of their templates), the maintenance whitelist, per-player notifications, and the sign, NPC and hub-command modules.

## Files

| Path | What |
|---|---|
| `storage/config.json` | Cloud name, language, network port/encryption, web panel address/port/`auth-key` |
| `storage/server_settings.yml` | Start commands, timeouts, port ranges, download URLs (swap in an Axolotl phar here) |
| `storage/log_settings.yml` | Debug mode, Discord webhook, which player events are logged / shown in-game |
| `templates/templates.json` | Templates (v4 format) |
| `templates/global/server/`, `templates/global/proxy/` | Copied into every server first (default `server.properties` / `config.yml`, bridge plugin) |
| `storage/inGame/` | Language file sent to the bridge, maintenance list, notifications, modules |

## Moving from PocketCloud v4

Copy `templates/` (with `templates.json`), `groups/`, and `storage/inGame/*.json` into the RustCL folder. The
JSON provider files load as they are. MySQL storage is not supported.

## Not ported from v4

PHP cloud plugins and their API, the MySQL provider, the tmux/screen start methods (RustCL starts and watches
the processes itself on both systems), timings, bStats, and self-update.
