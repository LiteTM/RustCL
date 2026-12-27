<div align="center">

# - RustAPI for RustCL -

[![PHP](https://img.shields.io/badge/PHP-8.2+-ff8700?logo=php&logoColor=white)](https://www.php.net/)
[![PocketMine-MP](https://img.shields.io/badge/PocketMine--MP-5-ff8700)](https://github.com/pmmp/PocketMine-MP)
[![Type](https://img.shields.io/badge/type-virion-ff8700)](virion.yml)
[![RustCL](https://img.shields.io/badge/RustCL-1.0.5-3fb950)](https://github.com/LiteTM/RustCL)
[![Version](https://img.shields.io/badge/version-1.0.0-555)](virion.yml)

</div>

RustAPI is a **virion** (a library you build into your own plugin). Use the RustCL cloud from any PocketMine-MP 5 plugin: list servers and players, move and message players
anywhere on the network, start/stop servers, run commands on other servers, send data between servers, and
listen to cloud events.

Every server RustCL starts already runs RustBridge, which holds the one connection to the cloud. This virion
is a thin wrapper around it (`rustcl\api\RustCloud`). Without RustBridge (a server not started by RustCL) every
call is a safe no-op: lists are empty, actions return `false`, callbacks get `"NOT_AVAILABLE"` / `null`. So the
same plugin runs inside and outside the cloud.

## Install

1. Add the virion. With Poggit, in `.poggit.yml`:
   ```yaml
   libs:
     - src: <owner>/RustCL/RustAPI
       version: ^1.0.0
   ```
   Without Poggit, copy `src/rustcl/api/` into your plugin and rename the namespace `rustcl\api` to one of your
   own (e.g. `myplugin\libs\rustcl\api`), so two plugins can't ship different copies under the same name.
2. In `plugin.yml`:
   ```yaml
   softdepend: [RustBridge, RustBridgeLBF]
   ```
   (RustBridgeLBF is the same plugin without `/hub`; RustCL installs one or the other.)
3. Needs RustCL 1.0.5 or newer (cross-server messages and `execute()` need the matching cloud) and API 1.x.
   An incompatible RustBridge is reported once in the log and treated as missing.

## Status

```php
use rustcl\api\RustCloud;

RustCloud::isAvailable();   // RustBridge installed and compatible
RustCloud::isConnected();   // verified by the cloud; before that, lists are empty
RustCloud::getServerName(); // "Lobby-1"
RustCloud::getTemplateName(); // "Lobby"
```

## Servers and templates

```php
foreach(RustCloud::getServers("Duels") as $s){      // CloudServer, or all servers with no argument
    echo "$s->name $s->status $s->players/$s->maxPlayers on port $s->port\n";  // status: ONLINE, FULL, IN_GAME, ...
}
$s = RustCloud::getServer("Duels-2");                // ?CloudServer
$t = RustCloud::getTemplate("Duels");                // ?CloudTemplate: type, static, lobby, minServers, maxServers, maxPlayers, maintenance, playerCount
RustCloud::getTemplates();                           // list<CloudTemplate>
RustCloud::getGroups();                              // ["PvP" => ["Duels", "FFA"]]
```

## Players

```php
$p = RustCloud::getPlayer("Steve");                  // ?CloudPlayer: name, xuid, server, proxy
RustCloud::getOnlinePlayers();                       // everyone on the network
RustCloud::getNetworkPlayerCount();
```

## Actions

Work for players on any server. They return `false` when the player (or target) is unknown.

```php
RustCloud::transfer($player, "Duels-2");             // Player or name
RustCloud::transferToTemplate($player, "Duels");     // emptiest online, non-full server of the template
RustCloud::sendToLobby($player);                     // emptiest lobby server
RustCloud::kick("Steve", "Cheating");
RustCloud::message("Steve", "§aMatch found!", "TITLE"); // MESSAGE, POPUP, TIP, TITLE, ACTION_BAR, TOAST_NOTIFICATION
```

## Cloud control

These have the same power as a cloud manager: only call them for trusted senders (console, staff).
Callbacks run on the main thread when the cloud answers.

```php
RustCloud::startServer("Duels", 2, function(string $result) : void{ /* "NONE" = ok, "TEMPLATE_EXISTENCE", "MAX_SERVERS" */ });
RustCloud::stopServer("Duels-2", false, function(string $result) : void{ /* "NONE" or "SERVER_EXISTENCE" */ });
RustCloud::saveServer("Lobby-1", function(string $result) : void{ /* "NONE", "SERVER_EXISTENCE", "REQUEST_TIMEOUT" */ });
RustCloud::execute("Duels-1", "list", function(?array $lines) : void{
    // the command's output lines, or null if the server is unknown or didn't answer within 5 seconds
});
```

## Cross-server messages

Send JSON data to one server, or to every other PocketMine server. Channel: 1–64 characters of
`A-Z a-z 0-9 _ - . :` (an invalid one throws `InvalidArgumentException`); data: an array, at most 64 KiB as JSON.
The cloud fills in the real sender name, so `$from` can't be faked by another server.

```php
// on every server
RustCloud::subscribe("duels:queue", function(string $from, array $data) : void{
    // $from = "Lobby-1", $data = ["player" => "Steve", "kit" => "nodebuff"]
});

// on Lobby-1
RustCloud::publish("duels:queue", ["player" => "Steve", "kit" => "nodebuff"], "Duels-1"); // one server
RustCloud::publish("staff:alert", ["text" => "Hacker on Lobby-1"]);                     // every other server
```

## Events

PocketMine events in `rustcl\bridge\api\event`. They fire only on real changes (not on the full state sync when a
server connects) and can't be cancelled. Register the listener with `RustCloud::registerEvents()`, which skips
registering when RustBridge is missing (the event classes don't exist then).

```php
use rustcl\bridge\api\event\{CloudServerStartEvent, CloudServerStopEvent, CloudServerStatusChangeEvent,
    CloudPlayerJoinNetworkEvent, CloudPlayerQuitNetworkEvent, CloudPlayerSwitchServerEvent,
    CloudConnectEvent, CloudDisconnectEvent, CloudMessageEvent};

final class CloudListener implements Listener{
    public function onStart(CloudServerStartEvent $e) : void{ /* getServer(), getTemplate() */ }
    public function onStop(CloudServerStopEvent $e) : void{ /* getServer(), getTemplate() */ }
    public function onStatus(CloudServerStatusChangeEvent $e) : void{ /* getServer(), getOldStatus(), getNewStatus() */ }
    public function onJoin(CloudPlayerJoinNetworkEvent $e) : void{ /* getPlayer(), getServer() (null while only on a proxy) */ }
    public function onQuit(CloudPlayerQuitNetworkEvent $e) : void{ /* getPlayer(), getLastServer() */ }
    public function onSwitch(CloudPlayerSwitchServerEvent $e) : void{ /* getPlayer(), getFrom() (?string), getTo() */ }
    public function onConnect(CloudConnectEvent $e) : void{ /* the cloud state is ready */ }
    public function onDisconnect(CloudDisconnectEvent $e) : void{ /* getReason(); the server shuts down next */ }
    public function onMessage(CloudMessageEvent $e) : void{ /* getChannel(), getFromServer(), getData() */ }
}

// in onEnable()
RustCloud::registerEvents(new CloudListener(), $this);
```

## Notes

- Nothing blocks: reads use the state RustBridge keeps, and requests go over its connection.
- Don't keep `Player` objects from callbacks; keep names.
- `RustCloud::API_MAJOR` is the RustBridge API major version this copy was built for.
