# RustCL 1.0.9

RustCL 1.0.9 lets you **pick the icons of the RustNav menu in the web panel**.

## Download

| File | System |
|---|---|
| `rustcl.exe` | Windows 10/11 (64-bit) |
| `rustcl-linux-x86_64` | Linux (64-bit) |

## Navigator icons

- **New Navigator page** with a button for every PocketMine template, like the menu players see.
- **Click a button to pick its icon** from all 4,926 textures of the game's vanilla resource pack, with previews,
  search and categories (Items, Blocks, Interface, Other). Texture paths of your own pack and `https://` links work too.
- **No restart.** Players see the new icon the next time they open the menu.
- **RustNav 1.0.3 is needed.** The page tells you when a template has an older RustNav and updates it with one click;
  restart that template's servers afterwards. The Hub + Survival starter kit installs 1.0.3.
- Pictures come from Mojang's bedrock-samples on GitHub the first time they are shown, and are then kept in
  `storage/textures/`.

## For the console and the API

- `template edit <name> icon <path|link|default>`, and `icon` in `PATCH /v1/templates/{name}`.
- `GET /v1/navigator`, `GET /v1/navigator/textures` and `POST /v1/navigator/{template}` (installs RustNav).

## Updating

Stop RustCL with `exit`, replace the file and start it again. Templates, settings and data stay as they are.
