# RustCL 1.0.4

RustCL 1.0.4 adds a **template editor** to the web panel, **updates itself** from GitHub releases, and now ships a
**Linux build** for VPS hosting.

## Download

| File | Platform |
|---|---|
| `rustcl.exe` | Windows x64 |
| `rustcl-linux-x86_64` | Linux x64, any distribution (static binary) |

## What's new

- **Template editor in the web panel.** Each template card has a **Files** button. Upload or delete plugins,
  resource packs and worlds, and edit the template's `server.properties` (`config.yml` for proxies) in the browser.
  Worlds are uploaded as a `.zip` of the world folder and unpacked for you. A template without its own
  `server.properties` starts from the global one; **Use global** removes the template's copy again.
- **Auto-update.** On startup RustCL checks the latest release on GitHub. If a newer one is out it asks
  `Update now?`, downloads the file for your system, replaces itself and restarts. Turn it off with
  `"checkUpdates": false` in `storage/config.json`.
- **Linux build.** `rustcl-linux-x86_64` is fully static, so it runs on Ubuntu, Debian and other x86_64 distributions
  without installing anything. RustCL downloads pmmp's PHP 8.4 for PocketMine servers on Linux.
- **Worlds per template.** PocketMine templates get a `worlds/` folder; RustBridge loads every world in it when the
  server starts. Put `level-name=<world>` in the template's `server.properties` to spawn players there.
- **Resource packs work behind a proxy.** Players behind WaterdogPE only get packs from the proxy, so packs in a
  template's `resource_packs/` never reached them. The proxy now gets the packs of every PocketMine template and
  forces them when a template sets `force_resources: true`.
- **`resource_packs.yml` in every template.** Each template's `resource_packs/` folder has a PocketMine-style
  `resource_packs.yml` that lists its packs; reorder them or set `force_resources: true` there.
- Fixed: a restarted proxy could take port 19133 because the old one was still closing; RustCL now waits for 19132.
- Fixed (Linux): PHP warned that it could not load `opcache.so`; RustCL now points `php.ini` at the right folder.

## Known limits

- On Linux, Axolotl's NetherNet transport is off because pmmp's PHP has no `ext-webrtc`. Players join over RakNet.
- WaterdogPE (the proxy) still needs Java 17 or newer installed.

## Upgrading from 1.0.3

Stop RustCL with `exit` and replace the exe. From 1.0.4 on, RustCL offers each new version itself when it starts.

## Linux quick start

```
chmod +x rustcl-linux-x86_64
screen -S cloud ./rustcl-linux-x86_64
```

Answer `yes` when setup asks whether the web panel should be reachable from other machines, then open
`http://<your-vps-ip>:8000` and log in with the key it prints. Open UDP port 19132 (and the panel's TCP port) in
your VPS firewall.
