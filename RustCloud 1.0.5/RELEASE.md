# RustCL 1.0.5

RustCL 1.0.5 adds the **RustBridge API**: any PocketMine-MP plugin can now use the cloud through a virion. It also
fixes servers crashing on Windows when they got a port Windows reserves.

## Download

| File | Platform |
|---|---|
| `rustcl.exe` | Windows x64 |
| `rustcl-linux-x86_64` | Linux x64, any distribution (static binary) |

## What's new

- **RustBridge API (RustBridge 1.2).** The [RustAPI](RustAPI/README.md) virion gives any
  PocketMine-MP 5 plugin the cloud, through the RustBridge that every server already runs:
  - lists of servers, templates, groups and every player on the network;
  - move players to a server, to the emptiest server of a template or to a lobby; kick or message them anywhere;
  - start, stop and save servers, and run console commands on other servers with their output;
  - **cross-server messages**: send JSON data on a channel to one server or to all of them;
  - events: server start, stop and status change; player join, quit and server switch; connect, disconnect and
    message.

  Without RustBridge (a server not started by RustCL) every call does nothing, so the same plugin runs anywhere.
- **Cross-server message relay.** The cloud passes `CustomMessagePacket` on between PocketMine servers. It checks
  the channel name, allows at most 64 KiB of data, and always fills in the real sender.
- **Commands from servers.** RustBridge can ask the cloud to run a command on another server and get its output back.
- Fixed (Windows): a server could crash on start with "Could not listen on 0.0.0.0:&lt;port&gt;". Windows reserves
  some TCP port ranges (for example for Hyper-V) while UDP on the same port still works, and RustCL only tested UDP.
  It now tests both before it gives a port to a server.

## Compatibility

The wire format and every existing packet are unchanged, so PocketCloud v4 templates and plugins keep working.
Plugins that use the API need RustCL 1.0.5 or newer; RustCL writes the new RustBridge into your templates by itself.

## Known limits

- On Linux, Axolotl's NetherNet transport is off because pmmp's PHP has no `ext-webrtc`. Players join over RakNet.
- WaterdogPE (the proxy) still needs Java 17 or newer installed.

## Upgrading from 1.0.4

Start RustCL 1.0.4 and answer `yes` when it offers 1.0.5, or stop it with `exit` and replace the file.
