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
[![Bridge](https://img.shields.io/badge/RustBridge-built--in-3fb950)](bridge/)
[![Version](https://img.shields.io/badge/version-1.0.3-555)](rustcl/Cargo.toml)

</div>

RustCL is a **complete rewrite of [PocketCloud](https://github.com/PocketCloudSystem/PocketCloud)** (the PHP v4
edition for PocketMine-MP) in Rust. It is one native binary with no PHP runtime for the cloud itself, and it runs
on Windows and Linux. Servers connect to it through **RustBridge**, its own plugin for PocketMine-MP (`.phar`) and
WaterdogPE (`.jar`). Both ship inside the binary together with Axolotl-PM and, on Windows, PHP 8.4, so a PocketMine
server needs no download.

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

The first time a template's server starts, RustCL installs what it needs:

- PocketMine: the bundled Axolotl-PM phar (set `software.server` in `server_settings.yml` to a URL to use another one)
- the PHP binary: on Windows the bundled PHP 8.4.28 (with ext-webrtc for Axolotl's NetherNet), unpacked to
  `storage/binaries/php-<version>/`; on Linux the pmmp build, downloaded
- WaterdogPE, downloaded
- RustBridge, written to `templates/global/<server|proxy>/plugins/`. PocketMine servers get `RustBridge.phar` while
  `hub_command_module` is on and `RustBridgeLBF.phar` (no `/hub`) while it is off

WaterdogPE needs Java 17 or newer installed.

### RustBridge

| | PocketMine (`RustBridge.phar` 1.1) | WaterdogPE (`RustBridge.jar`) |
|---|---|---|
| Connects, keepalive with TPS/memory/CPU, shuts the server down if RustCL goes away | yes | yes |
| Player join/leave/switch, kick, text, console commands from the panel | yes | yes |
| Maintenance check on join | yes | yes |
| Registers servers, sends joins and fallbacks to the emptiest lobby | | yes |
| `/hub` and `/lobby` to the emptiest lobby | yes (not in RustBridgeLBF) | yes |
| `/cloud` control panel forms, `/cloud list/start/stop/save`, `/cloudnotify` | yes | |
| `[RustCloud]` server signs (always on) | yes | |
| Moves players between servers without a proxy (`transfer-address`) | yes | |
| Sets FULL, `setInGame()` / `transfer()` / `lobbyServer()` API | yes | |

Source is in [`bridge/`](bridge/); `bridge/build.sh <Waterdog.jar> [php]` rebuilds all three into `rustcl/bundled/`.

### Windows notes

Windows locks the files of a running world, so `server save` only replaces worlds it could copy completely. A
world that's in use keeps its previous template copy. Stop the server, or use a static template, to save it.

## What it does

- Starts the template's minimum number of servers, and starts one more when the newest server reaches `startNewPercentage` full.
- Restarts crashed and timed-out servers. It reads PocketMine crash dumps, writes a report to `storage/crashes/servers/`, and can post to a Discord webhook.
- Registers servers with WaterdogPE on its own. Players who join a sub-server directly are kicked while a proxy runs.
- Static templates keep their world folder. Other servers run in `tmp/<uuid>/` and are deleted when they stop, after the log is archived to `templates/<name>/cloud_log_archive/`.
- `server save` runs `save-all` and copies the worlds and player files back into the template.
- Server groups (`groups/<name>/` is copied into every server of their templates), the maintenance whitelist, per-player notifications, the `/hub` module and `[RustCloud]` server signs (always on, stored in `storage/inGame/signs.json`).

## Managers

Managers are made OP on every PocketMine server each time they join, also on a template in maintenance. Add and
remove them in the web panel (Groups page, **Managers**) or in the console:

```
manager add Steve
manager remove Steve
manager list
```

Names match without case. Removing a manager takes their OP away on the servers that are running. The list is
saved in `storage/inGame/managers.json`.

## Plugins and resource packs per template

Every template has its own `plugins/` folder (PocketMine and proxy) and `resource_packs/` folder (PocketMine).
RustCL creates them with the template. Before each server starts, its `plugins/` and `resource_packs/` are rebuilt
from `templates/global/<server|proxy>/`, the server group, then the template, so:

- Drop a `.phar` into `templates/Lobby/plugins/` and every Lobby server loads it on its next start. Delete it and it
  is gone on the next start, also on static servers.
- Drop a pack into `templates/Lobby/resource_packs/` and RustCL lists it in that server's
  `resource_packs/resource_packs.yml`. To force players to download the packs, or to set their order, put your own
  `resource_packs.yml` in the template's `resource_packs/` with `force_resources: true`; packs it lists keep that
  order and new packs are added after them.
- Files in `templates/global/server/plugins/` (RustBridge) and `resource_packs/` go to every server.

## Files

| Path | What |
|---|---|
| `storage/config.json` | Cloud name, network port/encryption, web panel address/port/`auth-key` |
| `storage/server_settings.yml` | Start commands, timeouts, port ranges, download URLs (swap in an Axolotl phar here) |
| `storage/log_settings.yml` | Debug mode, Discord webhook, which player events are logged / shown in-game |
| `templates/templates.json` | Templates (v4 format) |
| `templates/<name>/plugins/` | Plugins for that template's servers only |
| `templates/<name>/resource_packs/` | Resource packs (`.zip`, `.mcpack` or a folder) for that template's PocketMine servers |
| `templates/global/server/`, `templates/global/proxy/` | Copied into every server first (default `server.properties` / `config.yml`, RustBridge) |
| `storage/inGame/` | Maintenance list, managers, notifications, modules, signs |

## Moving from PocketCloud v4

Copy `templates/` (with `templates.json`), `groups/`, and `storage/inGame/*.json` into the RustCL folder. The
JSON provider files load as they are. Remove CloudBridge from your templates' `plugins/` folders: RustBridge
replaces it. MySQL storage is not supported.

## Not ported from v4

PHP cloud plugins and their API, the CloudBridge plugins (replaced by RustBridge) with their NPC module and
translations, the MySQL provider, the tmux/screen start methods (RustCL starts and watches the
processes itself on both systems), timings, bStats, and self-update.
