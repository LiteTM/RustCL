# RustCL 1.0.7

RustCL 1.0.7 adds **player management** in the web panel, **template cloning**, and a **security fix** for
networks without a proxy. Updating is recommended for everyone, and strongly recommended if you run without a proxy.

## Download

| File | Platform |
|---|---|
| `rustcl.exe` | Windows x64 |
| `rustcl-linux-x86_64` | Linux x64, any distribution (static binary) |

## Security fix

Up to 1.0.6, every PocketMine server started with `xbox-auth=off`. That is right behind a WaterdogPE proxy, which
checks Xbox logins itself, but on a network **without a proxy** anyone could join under any name, also a manager's,
and get OP.

- PocketMine servers now get `xbox-auth=on` when the network has no proxy template, and `off` when it has one.
- The old fixed `xbox-auth=off` in `templates/global/server/server.properties` is replaced on the first start of
  1.0.7. A template that sets `xbox-auth` in its own `server.properties` keeps its value.
- RustCL warns in the console when a server runs with `xbox-auth=off` and no proxy.

## What's new

- **PocketMine 5.53.0.** The bundled Axolotl-PM goes from 5.51.2 to 5.53.0, for Minecraft Bedrock 1.26.70
  (protocol 2259, was 1.26.60).
- **Player management.** Click a player on the web panel's **Players** page, or type any name into the new
  **Manage** box, also of someone offline. The player window can:
  - message, warn, transfer and kick
  - ban (30 minutes to 30 days, or permanent) and unban
  - make OP or remove OP on every server (the manager list)
  - set the gamemode, clear the inventory or effects, or kill, on the server the player is on
  - list warnings with who gave them and when, and clear them
- **Network bans.** A ban covers every server and works for offline players. A banned player who joins is kicked
  with the reason and the end date. The Players page lists all bans with an **Unban** button. Console:
  `player ban <player> [30m|12h|7d|perm] [reason]`, `player unban <player>`, `player bans`.
- **Warnings.** An online player sees a title and a chat message; warnings are kept for offline players too.
  Console: `player warn <player> <reason>`, `player warnings <player> [clear]`.
- **OP from the console.** `player op <player>` and `player deop <player>`, the same as `manager add|remove`.
- **Template cloning.** `template clone <from> <to>`, or the copy icon on a template in the web panel, copies the
  template's folder (plugins, worlds, packs, settings files, plugin data) and its settings into a new template.
  Log archives stay behind.
- **HTTP API.** New routes: `GET /v1/players/{name}/profile`, `POST|DELETE /v1/players/{name}/ban`,
  `POST|DELETE /v1/players/{name}/warnings`, `POST /v1/players/{name}/command`, `GET /v1/bans` and
  `POST /v1/templates/{name}/clone`.

## Compatibility

No changes for existing templates, plugins or the wire format. RustBridge stays at 1.2. Bans and warnings are new
files in `storage/inGame/` (`bans.json`, `warnings.json`).

## Known limits

- A banned player is kicked right after joining, so they see the server for a moment before the kick screen.
- Bans go by player name. Bedrock names are tied to Xbox accounts, so they hold as long as Xbox logins are checked
  (by the proxy, or by `xbox-auth=on` without one).
- Cloning a template with large worlds takes a moment, and the cloud waits until the copy is done.
- Kits add no proxy: add one with `template create Proxy proxy` (WaterdogPE needs Java 17 or newer).
- On Linux, Axolotl's NetherNet transport is off because pmmp's PHP has no `ext-webrtc`. Players join over RakNet.

## Upgrading from 1.0.6

Start RustCL 1.0.6 and answer `yes` when it offers 1.0.7, or stop it with `exit` and replace the file.

RustCL keeps a `PocketMine-MP.phar` that is already installed. To get PocketMine 5.53.0 on an existing cloud, run
`update` in the console, then restart the servers. (`update` also downloads WaterdogPE again on the next proxy start.)
