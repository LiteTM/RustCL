# RustCL 1.0.1

RustCL now has its own bridge plugin, **RustBridge**, and ships Axolotl-PM, so it no longer uses CloudBridge.

## Download

| File | Platform |
|---|---|
| `rustcl.exe` | Windows x64 |

Linux users can build from source with `cargo build --release`.

## What's new

- **RustBridge** for PocketMine-MP (`.phar`) and WaterdogPE (`.jar`), built into the binary:
  - Keepalive with TPS, memory and CPU.
  - Shuts the server down when RustCL goes away.
  - Player tracking, kick/text/transfer, and console commands from the web panel.
  - Maintenance check on join.
  - On the proxy: the emptiest lobby gets new joins and fallbacks, plus `/hub`.
  - On PocketMine: `/cloud list|start|stop|save|notify`.
- **Axolotl-PM 5.51.2** (Minecraft 1.26.60) is bundled and used for every PocketMine template. Only PHP and WaterdogPE are
  downloaded.
- The CloudBridge Windows patches, the BetterForms download and the language files were removed.
- The sign and NPC modules were removed, and `hub_command_module` is the only module left.
- The `language` setting was removed.

## Upgrading from 1.0.0

Replace the exe. RustCL removes `CloudBridge.phar`/`CloudBridge.jar` from `templates/global/*/plugins/` on its own. If a
template's own `plugins/` folder contains CloudBridge, delete it there too.

## Quick start

1. Put `rustcl.exe` in an empty folder and run it.
2. Answer the setup questions. Press Enter to keep each default.
3. In the console, create your network:
   ```
   template create Proxy proxy
   template create Lobby server lobby
   module hub_command_module true
   ```
4. Connect to `127.0.0.1:19132`. Open the web panel at `http://127.0.0.1:8000` with the `auth-key` from `storage/config.json`.

WaterdogPE needs Java 17 or newer.
