# RustCL 1.0.10

RustCL 1.0.10 fixes **worlds and servers that did not come back right after a restart**, and lets you pick the
**server and Back button icons** of the RustNav menu in the web panel.

## Download

| File | System |
|---|---|
| `rustcl.exe` | Windows 10/11 (64-bit) |
| `rustcl-linux-x86_64` | Linux (64-bit) |

## Fixed

- **Players spawned in a generated world instead of the one you uploaded.** The template's only world is now the
  spawn world. With several worlds, click **Spawn players here** on the template's **Worlds** tab.
- **Static servers lost their template's `server.properties` after the first start**, also `level-name`, so they came
  back in an empty world. They now use it on every start.
- **Worlds added to a template never reached its existing static servers.** They now get the worlds they don't have.
  Their own worlds are never overwritten.
- **Static servers could fail to start on a restart** while the old server was still closing in the same folder. The new
  one now waits for it.

## New

- **Server and Back button icons** on the Navigator page, with the same icon picker. No restart needed. RustNav 1.0.4 is
  needed; the page updates it with one click.
- Console: `navigator <server|back> <path|link|default>` and `template edit <name> spawnWorld <world>`.
- API: `PATCH /v1/navigator` with `server` and `back`, and `spawnWorld` in `PATCH /v1/templates/{name}`.

## Updating

Stop RustCL with `exit`, replace the file and start it again. Templates, settings and data stay as they are. If a
template has exactly one world and no `level-name` of its own, its players spawn in that world from now on; the console
says so. Choose **Spawn players in a generated world** on the Worlds tab to go back.
