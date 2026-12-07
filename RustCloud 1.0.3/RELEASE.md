# RustCL 1.0.3

RustCL now ships **RustBridge 1.1**, with an in-game control panel, server signs, `/hub` on PocketMine servers and
player transfers without a proxy.

## Download

| File | Platform |
|---|---|
| `rustcl.exe` | Windows x64 |

Linux users can build from source with `cargo build --release`.

## What's new

- **`/cloud` control panel.** Forms for servers, templates, players and modules, with filters and pages. Staff can
  see server details, save or stop servers, start servers of a template, and send a message to the cloud console.
- **Player controls.** Transfer yourself or another player between servers, see player details, kick players, or
  send them a message, popup, tip, title, action bar or toast.
- **More commands.** `/cloud list [servers|templates|modules|players|groups]`, `/cloud stop <target> [force]`, and
  `/cloudnotify` for server start/stop/crash and player join/leave/failed join/kick/switch notifications.
- **`/hub` and `/lobby`** on PocketMine servers send players to the emptiest lobby server.
- **RustBridgeLBF.** While `hub_command_module` is off, RustCL installs RustBridgeLBF, the same plugin without
  `/hub` and `/lobby`. Switching the module swaps the file on the next server start.
- **Server signs**, always on. Write `[RustCloud]` and a template name on a sign. It shows a free server of
  that template with its players under an orange `[RustCloud]`, in glowing text on both sides, and sends players
  there on a click. RustCL stores the signs in `storage/inGame/signs.json`; every server of the template shows them,
  and a server whose world lacks the sign (a second server, or a restart without saving) places it again.
- **Managers.** Add players in the web panel or with `manager add|remove <player>`; they are made OP on every
  server each time they join, and lose OP when removed.
- **Plugins and resource packs per template.** Each template gets `plugins/` and `resource_packs/` folders. Drop a
  plugin or pack in and that template's servers load it on their next start; delete it and it is gone, also on static
  servers. Packs are added to `resource_packs.yml` for you (`force_resources` stays off unless your template's own
  `resource_packs.yml` turns it on).
- **Transfers without a proxy.** Players are moved to `transfer-address` (new `server.properties` key, default
  `127.0.0.1`) and the target server's port.
- Modules can be switched from in-game; the RustCL console logs who changed them.
- Fixed: the reply to `/cloud save` threw an error on the server instead of naming the server.
- Before using a port, RustCL now also pings it and skips it when a Bedrock server answers.

## Upgrading from 1.0.2

Stop RustCL with `exit` and replace the exe. Servers pick up RustBridge 1.1 when they start. If players join from
other machines and you have no proxy, set `transfer-address` in `templates/global/server/server.properties` to the
address they connect to.

## Quick start

1. Put `rustcl.exe` in an empty folder and run it.
2. Answer the setup questions. Press Enter to keep each default.
3. In the console, create a lobby and turn on `/hub`:
   ```
   template create Lobby server lobby
   module hub_command_module true
   ```
   For a network with a proxy, also run `template create Proxy proxy`.
4. Connect to `127.0.0.1:19132` and type `/cloud` as an op. Open the web panel at `http://127.0.0.1:8000` with the
   `auth-key` from `storage/config.json`.

WaterdogPE (the proxy) needs Java 17 or newer.
