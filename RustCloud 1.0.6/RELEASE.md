# RustCL 1.0.6

RustCL 1.0.6 adds **starter kits**, ready networks set up in one step, and a **plugin data editor** in the web panel.

## Download

| File | Platform |
|---|---|
| `rustcl.exe` | Windows x64 |
| `rustcl-linux-x86_64` | Linux x64, any distribution (static binary) |

## What's new

- **Starter kits.** Set up the templates, server group and plugins of a network with one command, from the
  first-start questions, the web panel (Templates, **Starter kit**) or the console:
  - `kit practice`: **Practice network**: a `Practice` lobby template that loads **RustCore** (FFA, duels,
    cosmetics) by itself.
  - `kit survival`: **Hub + Survival**: a `Hub` lobby with the **RustNav** navigator compass, and a static
    `Survival` server that keeps its world and runs no plugins but RustBridge.

  RustCore and RustNav are built into RustCL. Templates that already exist are never changed.
- **Plugin data editor.** The web panel's template **Files** page now lists the plugins' config files
  (`templates/<name>/plugin_data/`, or `plugins/<Plugin>/` on a proxy) and edits, creates and deletes them.
- **Plugin configs land in the template.** When a server stops, the config files its plugins made are copied into
  its template if the template has no copy yet, so you can edit them in the template folder or the panel without
  copying them by hand. Your edits are never overwritten. Logs and RustBridge's own config stay out.
- **Static servers get template edits.** A static server now takes every plugin data file from its template that
  is newer than its own copy when it starts.

## Compatibility

Nothing changes for existing templates, plugins or the wire format. RustBridge stays at 1.2.

## Known limits

- Kits add no proxy: add one with `template create Proxy proxy` (WaterdogPE needs Java 17 or newer).
- RustCore's FFA arenas need their worlds in `templates/Practice/worlds/`; until then players stay in the practice
  lobby.
- On Linux, Axolotl's NetherNet transport is off because pmmp's PHP has no `ext-webrtc`. Players join over RakNet.

## Upgrading from 1.0.5

Start RustCL 1.0.5 and answer `yes` when it offers 1.0.6, or stop it with `exit` and replace the file.
