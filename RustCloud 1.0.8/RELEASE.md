# RustCL 1.0.8

RustCL 1.0.8 has a **new web panel** and a real **restart** for servers.

## Download

| File | System |
|---|---|
| `rustcl.exe` | Windows 10/11 (64-bit) |
| `rustcl-linux-x86_64` | Linux (64-bit) |

## New web panel

- **Servers first.** The start page lists every server under its template, with status, CPU, memory and players.
- **A page for each server** with Restart, Stop, Kill and Save world, its live console, and graphs of CPU, memory and
  players. Arrow up brings back earlier commands.
- **A page for each template** with tabs: Settings, Plugins, Resource packs, Worlds, Config file and Plugin data.
- **Dark and light mode**: orange on black or orange on white. The button is at the top right.
- **Made for phones too**, with the menu at the bottom of the screen.
- Every page has its own address, so refresh, back and bookmarks work. The panel asks before unsaved changes are lost,
  and before a stop or restart that disconnects players.
- Behind a proxy, servers show that players join through the proxy instead of an address that would get them kicked.

## Restart

- `server restart <server|template|group|all> [force]` in the console and `POST /v1/servers/{name}/restart` in the API.
- A restarted server always comes back, also one that was started above the template's minimum.

## Also new

- `GET /v1/servers` gives each server's `kind` and `uptime`.

## Updating

Stop RustCL with `exit`, replace the file and start it again. Templates, settings and data stay as they are.
