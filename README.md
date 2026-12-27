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
[![Bridge](https://img.shields.io/badge/RustBridge-built--in-3fb950)](RustCloud%201.0.11/bridge/)
[![Version](https://img.shields.io/badge/version-1.0.11-555)](RustCloud%201.0.11/RustCL%201.0.11/Cargo.toml)

</div>

RustCL is a **cloud system for Minecraft Bedrock networks**, built in Rust. One native binary starts, watches and
scales your PocketMine-MP servers and WaterdogPE proxy on Windows and Linux, with no PHP runtime for the cloud
itself. Servers connect to it through **RustBridge**, its own plugin for PocketMine-MP (`.phar`) and WaterdogPE
(`.jar`). Both ship inside the binary together with Axolotl-PM and, on Windows, PHP 8.4, so a PocketMine server
needs no download.

- **Terminal app** (`rustcl`): orange console, every v4 command
- **Web panel** at `http://127.0.0.1:8000`: dashboard, servers with live logs and console, templates with a file and plugin data editor and cloning, an icon picker for the RustNav menu, starter kits, player management (ban, warn, OP, kick and more), groups, maintenance list, managers, modules
- **HTTP API** at `/v1/...` with the `auth-key` header (v4 routes)

## Build

Run this in the folder of the newest version, `RustCloud 1.0.11`:

```
cargo build --release
```

The binary is `target/release/rustcl` (`rustcl.exe` on Windows).

For Linux servers, build a static binary that runs on any x86_64 distribution (no glibc or OpenSSL version to
match). Linux uses rustls for HTTPS; `CC_...=gcc` lets the `ring` crypto crate build without a musl compiler:

```
rustup target add x86_64-unknown-linux-musl
CC_x86_64_unknown_linux_musl=gcc cargo build --release --target x86_64-unknown-linux-musl
```

The binary is `target/x86_64-unknown-linux-musl/release/rustcl`.

On Windows with the GNU toolchain you also need MinGW (`winget install BrechtSanders.WinLibs.POSIX.UCRT`) on PATH.
The MSVC toolchain with the Visual Studio Build Tools also works.

## Run

```
rustcl            # uses the current folder as the cloud folder
rustcl D:\cloud   # or pass a folder
```

The first start asks a few setup questions, prints the web panel key and offers a starter kit (see below).

On a Linux VPS, copy `rustcl-linux-x86_64` to the server, `chmod +x` it and run it inside `screen` or `tmux` so it
keeps running after you log out. To reach the web panel from your PC, answer `yes` to the web panel question (or set
`httpServer.address` to `0.0.0.0`) and open the port. Linux servers use pmmp's PHP 8.4 build, which has no
`ext-webrtc`, so Axolotl's NetherNet transport is off there; players join over RakNet as usual.

```
template create Proxy proxy
template create Lobby server lobby
template clone Lobby Lobby2
```

`template clone <from> <to>` copies a template's folder (plugins, worlds, packs, settings files, plugin data) and its
settings into a new template, also from the web panel (the copy icon on a template). Log archives are not copied.

Without a proxy, PocketMine servers check Xbox logins (`xbox-auth=on`), so nobody can join under someone else's
name. With a proxy they don't need to, because WaterdogPE checks logins (`online_mode: true`). A template that sets
`xbox-auth` in its own `server.properties` keeps its value; RustCL warns when one turns it off without a proxy.

### Starter kits

A starter kit sets up the templates, server group and plugins of a ready network in one step. Pick one in the
first-start questions, in the web panel (Templates page, **Starter kit**) or in the console:

| Kit | Command | Templates | Plugins |
|---|---|---|---|
| Practice network | `kit practice` | `Practice` (lobby, up to 3 servers), group `PracticeNetwork` | [RustCore](https://github.com/LiteTM/RustCore): FFA, duels, cosmetics |
| Hub + Survival | `kit survival` | `Hub` (lobby, up to 2 servers) and `Survival` (static, keeps its world), group `SurvivalNetwork` | RustNav navigator compass on `Hub`; `Survival` runs only RustBridge |

Templates that already exist are kept as they are, so running a kit twice changes nothing. Kits don't add a
proxy; add one with `template create Proxy proxy` (needs Java 17). RustCore's FFA arenas need their worlds in
`templates/Practice/worlds/` (see its README).

The first time a template's server starts, RustCL installs what it needs:

- PocketMine: the bundled Axolotl-PM phar (set `software.server` in `server_settings.yml` to a URL to use another one)
- the PHP binary: on Windows the bundled PHP 8.4.28 (with ext-webrtc for Axolotl's NetherNet), unpacked to
  `storage/binaries/php-<version>/`; on Linux the pmmp build, downloaded
- WaterdogPE, downloaded
- RustBridge, written to `templates/global/<server|proxy>/plugins/`. PocketMine servers get `RustBridge.phar` while
  `hub_command_module` is on and `RustBridgeLBF.phar` (no `/hub`) while it is off

WaterdogPE needs Java 17 or newer installed.

### RustBridge

| | PocketMine (`RustBridge.phar` 1.2) | WaterdogPE (`RustBridge.jar`) |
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
| Plugin API (servers, players, actions, cloud control, cross-server messages, events) through the [RustAPI virion](https://github.com/LiteTM/RustAPI) | yes | |

Source is in [`bridge/`](RustCloud%201.0.11/bridge/); `bridge/build.sh <Waterdog.jar> [php]` rebuilds all three into `rustcl/bundled/`.

### Windows notes

Windows locks the files of a running world, so `server save` only replaces worlds it could copy completely. A
world that's in use keeps its previous template copy. Stop the server, or use a static template, to save it.

## What it does

- Has a web panel with a page per server (restart, stop, kill, live console, graphs) and per template, in dark and light mode.
- Restarts servers with `server restart <server|template|group|all>`.
- Starts the template's minimum number of servers, and starts one more when the newest server reaches `startNewPercentage` full.
- Restarts crashed and timed-out servers. It reads PocketMine crash dumps, writes a report to `storage/crashes/servers/`, and can post to a Discord webhook.
- Registers servers with WaterdogPE on its own. Players who join a sub-server directly are kicked while a proxy runs.
- Static templates keep their world folder. Other servers run in `tmp/<uuid>/` and are deleted when they stop, after the log is archived to `templates/<name>/cloud_log_archive/`.
- `server save` runs `save-all` and copies the worlds and player files back into the template.
- Server groups (`groups/<name>/` is copied into every server of their templates), the maintenance whitelist, per-player notifications, the `/hub` module and `[RustCloud]` server signs (always on, stored in `storage/inGame/signs.json`).

## Managers

Managers are made OP on every PocketMine server each time they join, also on a template in maintenance. Add and
remove them in the web panel (Network page, **Managers**, or **Make OP** in a player's window) or in the console:

```
manager add Steve
manager remove Steve
manager list
```

Names match without case. Removing a manager takes their OP away on the servers that are running. The list is
saved in `storage/inGame/managers.json`.

## Player management

Open **Players** in the web panel and click a player, or type any name (also of someone offline) into the
**Manage** box. The player window has:

| Group | Actions |
|---|---|
| Talk | Message (chat, popup, tip, title, action bar, toast), Warn |
| Move | Transfer to another server, Kick |
| Punish and rights | Ban or Unban, Make OP or Remove OP |
| On their server | Gamemode survival / creative / adventure / spectator, Clear inventory, Clear effects, Kill |
| Warnings | Every warning with who gave it and when, Clear warnings |

- **Bans** cover the whole network and work for offline players. Pick a length (30 minutes up to 30 days) or
  permanent. A banned player who joins is kicked with the reason and the end date; an online player is kicked at
  once. The Players page lists every ban with an **Unban** button.
- **Warnings** show a title and a chat message to an online player and are kept for offline ones.
- **OP** is network-wide: it makes the player a manager (see above), so they get OP on every server each time they
  join.
- The "On their server" actions run on the server the player is on, so they need the player online.

The same from the console:

```
player ban Steve 7d hacking      # 30m, 12h, 7d, 2w or perm; no length means permanent
player unban Steve
player bans
player warn Steve spamming chat
player warnings Steve [clear]
player op Steve                  # same as manager add
player deop Steve
```

Bans are saved in `storage/inGame/bans.json` and warnings in `storage/inGame/warnings.json`.

## Plugins, resource packs and worlds per template

Every template has its own `plugins/` folder (PocketMine and proxy) and `resource_packs/` folder (PocketMine).
RustCL creates them with the template. Before each server starts, its `plugins/` and `resource_packs/` are rebuilt
from `templates/global/<server|proxy>/`, the server group, then the template, so:

- Drop a `.phar` into `templates/Lobby/plugins/` and every Lobby server loads it on its next start. Delete it and it
  is gone on the next start, also on static servers.
- Drop a pack (`.zip`, `.mcpack` or a pack folder) into `templates/Lobby/resource_packs/`. Each template's
  `resource_packs/` has a `resource_packs.yml` like PocketMine-MP's: RustCL adds new packs to `resource_stack` on the
  next start, and you can reorder them or set `force_resources: true` so players must accept them.
- **With a WaterdogPE proxy**, players get packs from the proxy when they connect, never from the server behind it.
  So RustCL also copies the packs of every PocketMine template (and `templates/global/server/resource_packs/`) into
  the proxy's `packs/` folder, and turns on `force_server_packs` when any template has `force_resources: true`.
  Restart the proxy after adding a pack. Players get the packs of all templates, because Bedrock can't change packs
  when moving between servers.
- Files in `templates/global/server/plugins/` (RustBridge) and `resource_packs/` go to every server.

PocketMine templates also get a `worlds/` folder. Copy a world folder (the one with `level.dat`) into
`templates/Lobby/worlds/` and RustBridge loads it on every Lobby server when it starts. Worlds start from the template
copy each time, so save changes back with `server save <server>` or `/cloud save`. Static servers keep their own worlds
and get the template's worlds they don't have yet.

Players spawn in the template's only world. With several worlds, pick one with **Spawn players here** on the
template's **Worlds** tab or `template edit <name> spawnWorld <world>`; `world` is a generated world. A pick wins over
`level-name` in the template's `server.properties`. A static server that already plays in its own generated world stays
there until you pick or upload one. Players who were on a static server before come back where they left.

## Template editor

Open a template in the web panel. Its tabs are the editor:

- **Plugins**, **Resource packs** and **Worlds**: upload with **Upload** (several files at once) and delete with the
  bin icon. A world is uploaded as a `.zip` of its folder (the one with `level.dat`); RustCL unpacks it into
  `worlds/`, replacing a world with the same name. Proxy templates only have **Plugins**.
- **server.properties** (`config.yml` for proxies): edit and **Save**. A template without its own file shows the
  global one; saving gives the template its own copy. **Use global** deletes the copy again.
- **Plugin data**: the plugins' config files in `templates/<name>/plugin_data/` (`plugins/<Plugin>/` for proxies).
  Click a file to edit it, **New file** to add one, the bin icon to delete one. Files over 1 MB are listed but are
  edited in the folder itself.

When a server stops, RustCL copies the config files its plugins made (the files directly in each plugin's folder,
up to 1 MB, not logs or RustBridge's own) into its template, unless the template already has them. So after a
plugin's first start its `config.yml` is waiting in `templates/<name>/plugin_data/<Plugin>/`: edit it there or in
the panel. RustCL never overwrites files you edited. Static servers keep their own folder, but get every template
plugin data file that is newer than theirs when they start.

Changes apply when a server of the template starts next. Uploads can be up to 1 GB.

## Navigator icons and titles

**Navigator** in the web panel shows the buttons of the [RustNav](https://github.com/LiteTM/RustNav) menu, one per
PocketMine template. Click a button and pick its icon from the game's own textures: search by name, or browse Items,
Blocks, Interface and Other. A texture path of your resource pack or an `https://` link works too. Players see the new
icon the next time they open the menu, without a restart. **Use default** goes back to the icon in RustNav's
`config.yml`.

RustNav 1.0.5 or newer is needed (1.0.4 shows no titles, 1.0.3 shows picked icons on game modes only). When a template has an older one, the page offers the update; servers use it after a
restart. In the console: `template edit <name> icon <path|link|default>`.

Under **Inside a game mode** you set the icon of the server buttons and of the Back button, the same for every game
mode. In the console: `navigator <server|back> <path|link|default>`. They are kept in `storage/inGame/navigator.json`.

Under **Titles** you set the name and color of the menu's two titles: the main menu, and the list of servers in a game
mode, where `{mode}` stands for its name. They start as "Template Selector" and "Server Selector". For several colors in one title, type the game's codes into the name, such as
`Rust§fCL`. In the console: `navigator <title|modeTitle> <text|default>`, with `&6` for `§6`.

RustCL holds only the names of the textures. Each picture is downloaded from
[Mojang's bedrock-samples](https://github.com/Mojang/bedrock-samples) the first time the panel shows it and kept in
`storage/textures/`, so the computer that runs RustCL needs internet for pictures it has not shown yet.

## Updates

On startup RustCL checks the latest release on [GitHub](https://github.com/LiteTM/RustCL/releases). When it is newer,
RustCL asks `Update now?`; on yes it downloads the file for your system (`rustcl.exe` on Windows, the file with `linux`
in its name on Linux), swaps it in and restarts into the new version with the same folder. Without a terminal (as a
service) it only logs that an update is out. Set `checkUpdates` to `false` in `storage/config.json` to turn the check
off.

## Files

| Path | What |
|---|---|
| `storage/config.json` | Cloud name, update check, network port/encryption, web panel address/port/`auth-key` |
| `storage/server_settings.yml` | Start commands, timeouts, port ranges, download URLs (swap in an Axolotl phar here) |
| `storage/log_settings.yml` | Debug mode, Discord webhook, which player events are logged / shown in-game |
| `templates/templates.json` | Templates (v4 format) |
| `templates/<name>/plugins/` | Plugins for that template's servers only |
| `templates/<name>/worlds/` | Worlds for that template's PocketMine servers, loaded on start |
| `templates/<name>/resource_packs/` | Resource packs (`.zip`, `.mcpack` or a folder) for that template's PocketMine servers |
| `templates/global/server/`, `templates/global/proxy/` | Copied into every server first (default `server.properties` / `config.yml`, RustBridge) |
| `storage/textures/` | Game textures the icon picker has shown; safe to delete |
| `storage/inGame/` | Maintenance list, managers, bans, warnings, notifications, modules, signs |

## Moving from PocketCloud v4

Copy `templates/` (with `templates.json`), `groups/`, and `storage/inGame/*.json` into the RustCL folder. The
JSON provider files load as they are. Remove CloudBridge from your templates' `plugins/` folders: RustBridge
replaces it. MySQL storage is not supported.

## Not ported from v4

PHP cloud plugins and their API, the CloudBridge plugins (replaced by RustBridge) with their NPC module and
translations, the MySQL provider, the tmux/screen start methods (RustCL starts and watches the
processes itself on both systems), timings and bStats.
