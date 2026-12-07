# RustAPI 1.0.0

The first release of RustAPI, the virion that gives any PocketMine-MP 5 plugin the RustCL cloud.

## Download

| File | What |
|---|---|
| `virion.yml` + `src/` | The virion. Add it with Poggit (`libs:` in `.poggit.yml`) or copy `src/rustcl/api/` into your plugin under your own namespace. |

## What it does

All through `rustcl\api\RustCloud`, using the RustBridge that RustCL already runs on every server:

- **Servers and players**: every server, template and group with status and player counts, and every player on
  the network with the server and proxy they are on.
- **Actions**: move a player to a server, to the emptiest server of a template or to a lobby; kick or message
  (chat, popup, tip, title, action bar, toast) a player on any server.
- **Cloud control**: start, stop and save servers, and run console commands on another server and get the output.
- **Cross-server messages**: `publish()` JSON data on a channel to one server or all of them, and `subscribe()` to
  it. The cloud fills in the real sender.
- **Events**: server start, stop and status change; player join, quit and server switch; connect, disconnect and
  message. `RustCloud::registerEvents()` only registers them when RustBridge is there.
- **Safe without the cloud**: without RustBridge every call does nothing (empty lists, `false`, `null`), so the same
  plugin runs on any server.

## Requirements

- PocketMine-MP 5, PHP 8.2 or newer
- RustCL 1.0.5 or newer, with RustBridge 1.2 on the server (RustCL installs it by itself)
- In your `plugin.yml`: `softdepend: [RustBridge, RustBridgeLBF]`
