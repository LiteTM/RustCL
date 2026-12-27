# RustCL 1.0.11

RustCL 1.0.11 lets you change the **titles of the RustNav menu**, their name and their color, in the web panel.

## Download

| File | System |
|---|---|
| `rustcl.exe` | Windows 10/11 (64-bit) |
| `rustcl-linux-x86_64` | Linux (64-bit) |

## New

- **Menu titles** on the Navigator page: change the name and color of the main menu and of the server list in a game
  mode, with a live preview and all 28 colors of the game. `{mode}` stands for the name of the game mode. No restart
  needed. RustNav 1.0.5 is needed; the page updates it with one click.
- The titles are now "Template Selector" and "Server Selector" until you set your own.
- Console: `navigator <title|modeTitle> <text|default>`, for example `navigator title &cMy Network`.
- API: `title` and `modeTitle` in `PATCH /v1/navigator`.

## Updating

Stop RustCL with `exit`, replace the file and start it again. Templates, settings and data stay as they are.
