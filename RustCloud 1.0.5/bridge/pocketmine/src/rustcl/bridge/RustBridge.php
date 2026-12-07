<?php

declare(strict_types=1);

namespace rustcl\bridge;

use pocketmine\event\EventPriority;
use pocketmine\event\player\PlayerJoinEvent;
use pocketmine\event\player\PlayerKickEvent;
use pocketmine\event\player\PlayerLoginEvent;
use pocketmine\event\player\PlayerQuitEvent;
use pocketmine\lang\Translatable;
use pocketmine\permission\DefaultPermissions;
use pocketmine\player\Player;
use pocketmine\plugin\PluginBase;
use pocketmine\scheduler\ClosureTask;
use pocketmine\utils\TextFormat;
use rustcl\bridge\api\event\CloudConnectEvent;
use rustcl\bridge\api\event\CloudDisconnectEvent;
use rustcl\bridge\api\event\CloudMessageEvent;
use rustcl\bridge\api\event\CloudPlayerJoinNetworkEvent;
use rustcl\bridge\api\event\CloudPlayerQuitNetworkEvent;
use rustcl\bridge\api\event\CloudPlayerSwitchServerEvent;
use rustcl\bridge\api\event\CloudServerStartEvent;
use rustcl\bridge\api\event\CloudServerStopEvent;
use rustcl\bridge\api\event\CloudServerStatusChangeEvent;
use rustcl\bridge\api\RustCloudAPI;

final class RustBridge extends PluginBase{
	public const PREFIX = "§8[§6RustCL§8] §r";
	/** The variant without /hub and /lobby, installed by RustCL while hub_command_module is off. */
	public const LBF = "RustBridgeLBF";
	public const TEXT_TYPES = ["MESSAGE", "POPUP", "TIP", "TITLE", "ACTION_BAR", "TOAST_NOTIFICATION"];

	private static ?self $instance = null;

	private ?Connection $connection = null;
	private string $name = "";
	private string $template = "";
	private string $transferAddress = "127.0.0.1";
	private int $timeout = 15;
	private float $lastPacket = 0;
	private bool $verified = false;
	private bool $inGame = false;
	private string $status = "ONLINE";
	private float $cpuTime = 0;
	private float $cpuAt = 0;
	private ?SignModule $signs = null;

	/** @var array<string, array<string, mixed>> */
	public array $servers = [];
	/** @var array<string, array<string, mixed>> */
	public array $templates = [];
	/** @var array<string, array<string, mixed>> */
	public array $players = [];
	/** @var array<string, array<string, mixed>> */
	public array $groups = [];
	/** @var array<string, bool> */
	public array $modules = [];
	/** @var list<string> */
	private array $maintenance = [];
	/** @var list<string> lowercase names of the cloud's managers, made OP on every join */
	private array $managers = [];
	/** @var list<string> */
	private array $notify = [];
	/** @var array<string, \Closure(list<mixed>) : void> */
	private array $callbacks = [];

	public static function getInstance() : ?self{
		return self::$instance;
	}

	protected function onEnable() : void{
		self::$instance = $this;
		$config = $this->getServer()->getConfigGroup();
		$this->name = $config->getConfigString("server-name", "");
		if($this->name === ""){
			$this->getLogger()->warning("server-name is missing in server.properties, this server was not started by RustCL.");
			return;
		}
		$this->template = $config->getConfigString("template", "");
		$this->transferAddress = $config->getConfigString("transfer-address", "127.0.0.1");
		$this->timeout = max(5, $config->getConfigInt("server-timeout", 15));
		try{
			$this->connection = new Connection(
				$config->getConfigString("cloud-address", "127.0.0.1"),
				$config->getConfigInt("cloud-port", 3656),
				$config->getConfigString("auth-key", ""),
				$config->getConfigBool("network-encryption", false),
				$config->getConfigInt("packet-size-limit", 10485760)
			);
		}catch(\RuntimeException $e){
			$this->getLogger()->critical($e->getMessage());
			$this->getServer()->shutdown();
			return;
		}
		$this->loadTemplateWorlds();
		$this->lastPacket = microtime(true);
		$this->request("ServerHandshakeRequestPacket", [$this->name, getmypid(), $this->getServer()->getMaxPlayers()], function(array $f) : void{
			if(($f[0] ?? "") !== "VERIFIED"){
				$this->getLogger()->critical("RustCL denied the handshake, shutting down.");
				$this->getServer()->shutdown();
				return;
			}
			$this->verified = true;
			$this->getLogger()->info("Connected to RustCL as " . $this->name);
			(new CloudConnectEvent())->call();
		});

		$events = $this->getServer()->getPluginManager();
		$events->registerEvent(PlayerLoginEvent::class, $this->onLogin(...), EventPriority::HIGH, $this);
		$events->registerEvent(PlayerJoinEvent::class, $this->onJoin(...), EventPriority::MONITOR, $this);
		$events->registerEvent(PlayerQuitEvent::class, $this->onQuit(...), EventPriority::MONITOR, $this);
		$events->registerEvent(PlayerKickEvent::class, $this->onKick(...), EventPriority::MONITOR, $this);

		$commands = $this->getServer()->getCommandMap();
		$commands->register("rustbridge", new CloudCommand($this));
		$commands->register("rustbridge", new NotifyCommand($this));
		if($this->getName() !== self::LBF){
			$commands->register("rustbridge", new HubCommand($this));
		}

		// Both variants share one config folder, so a template only needs plugin_data/RustBridge/config.yml.
		$signs = new SignModule($this, $this->getServer()->getDataPath() . "plugin_data/RustBridge/");
		$this->signs = $signs;
		$events->registerEvents($signs, $this);

		$tick = 0;
		$signEvery = $signs->updateTicks();
		$this->getScheduler()->scheduleRepeatingTask(new ClosureTask(function() use (&$tick, $signEvery, $signs) : void{
			$this->poll();
			if(++$tick % 20 === 0){
				$this->keepAlive();
			}
			if($tick % $signEvery === 0){
				$signs->update();
			}
		}), 1);
	}

	protected function onDisable() : void{
		$this->connection?->close();
		$this->connection = null;
	}

	/** Loads every world the template ships in worlds/, so players and signs can use them without extra config. */
	private function loadTemplateWorlds() : void{
		$manager = $this->getServer()->getWorldManager();
		foreach(scandir($this->getServer()->getDataPath() . "worlds") ?: [] as $world){
			if($world === "." || $world === ".." || $manager->isWorldLoaded($world) || !$manager->isWorldGenerated($world)){
				continue;
			}
			if($manager->loadWorld($world, true)){
				$this->getLogger()->info("Loaded world " . $world);
			}
		}
	}

	/** Verified by RustCL and still connected. */
	public function isConnected() : bool{
		return $this->verified && $this->connection !== null;
	}

	public function getServerName() : string{
		return $this->name;
	}

	public function getTemplateName() : string{
		return $this->template;
	}

	/** @return list<string> */
	public function notifyList() : array{
		return $this->notify;
	}

	public function moduleOn(string $module) : bool{
		return $this->modules[$module] ?? false;
	}

	/** Marks this server IN_GAME (hidden from lobby selection) or back to ONLINE/FULL. */
	public function setInGame(bool $inGame) : void{
		$this->inGame = $inGame;
		$this->updateStatus(count($this->getServer()->getOnlinePlayers()));
	}

	/** @param list<mixed> $payload */
	public function send(string $name, array $payload) : void{
		$this->connection?->send($name, $payload);
	}

	/**
	 * @param list<mixed>                    $payload
	 * @param \Closure(list<mixed>) : void   $then
	 */
	public function request(string $name, array $payload, \Closure $then) : void{
		$id = bin2hex(random_bytes(8));
		$this->callbacks[$id] = $then;
		$this->send($name, [...$payload, $id]);
	}

	/** Players on a server or proxy, from the cloud's player list. */
	public function playerCount(string $server) : int{
		return count(array_filter($this->players, fn(array $p) => ($p["currentServer"] ?? null) === $server || ($p["currentProxy"] ?? null) === $server));
	}

	/**
	 * Servers of a template that are online, emptiest first.
	 * @return list<string>
	 */
	public function onlineServers(string $template, bool $includeFull = false) : array{
		$out = [];
		foreach($this->servers as $name => $s){
			$status = $s["serverStatus"] ?? "";
			if(($s["template"] ?? "") === $template && ($status === "ONLINE" || ($includeFull && $status === "FULL"))){
				$out[] = (string) $name;
			}
		}
		usort($out, fn(string $a, string $b) => ($this->playerCount($a) <=> $this->playerCount($b)) ?: strcmp($a, $b));
		return $out;
	}

	/** The emptiest online server of a lobby template that isn't in maintenance, other than this one. */
	public function lobbyServer() : ?string{
		$best = null;
		foreach($this->templates as $name => $t){
			if(($t["lobby"] ?? false) !== true || ($t["maintenance"] ?? false) === true){
				continue;
			}
			foreach($this->onlineServers((string) $name) as $server){
				if($server !== $this->name && ($best === null || $this->playerCount($server) < $this->playerCount($best))){
					$best = $server;
				}
			}
		}
		return $best;
	}

	/**
	 * Moves a player to another cloud server. A player here without a proxy gets a direct transfer to
	 * transfer-address and the target's port; everyone else is moved by the cloud (through their proxy,
	 * or by the server they are on).
	 */
	public function transfer(string $player, string $server) : bool{
		$target = $this->servers[$server] ?? null;
		if($target === null || $server === ($this->players[$player]["currentServer"] ?? null)){
			return false;
		}
		$online = $this->getServer()->getPlayerExact($player);
		if($online === null || ($this->players[$player]["currentProxy"] ?? null) !== null){
			$this->send("PlayerTransferPacket", [$player, $server]);
			return true;
		}
		return $online->transfer($this->transferAddress, (int) $target["port"], "Moving to $server");
	}

	private function poll() : void{
		if($this->connection === null){
			return;
		}
		$packets = $this->connection->read();
		if($packets === null){
			$this->lost("Lost the connection to RustCL");
			return;
		}
		if(count($packets) > 0){
			$this->lastPacket = microtime(true);
		}elseif(microtime(true) - $this->lastPacket > $this->timeout){
			$this->lost("RustCL stopped responding");
			return;
		}
		foreach($packets as [$name, $fields]){
			try{
				$this->handle($name, $fields);
			}catch(\Throwable $e){
				$this->getLogger()->logException($e);
			}
		}
	}

	private function lost(string $why) : void{
		$this->getLogger()->critical("$why, shutting down.");
		(new CloudDisconnectEvent($why))->call();
		$this->connection?->close();
		$this->connection = null;
		$this->getServer()->shutdown();
	}

	private function keepAlive() : void{
		if(!$this->verified){
			return;
		}
		$usage = getrusage();
		$cpu = $usage["ru_utime.tv_sec"] + $usage["ru_utime.tv_usec"] / 1e6 + $usage["ru_stime.tv_sec"] + $usage["ru_stime.tv_usec"] / 1e6;
		$now = microtime(true);
		$load = $this->cpuAt > 0 ? 100 * ($cpu - $this->cpuTime) / max(0.001, $now - $this->cpuAt) : 0;
		[$this->cpuTime, $this->cpuAt] = [$cpu, $now];
		$server = $this->getServer();
		$this->send("KeepAlivePacket", [
			$server->getTicksPerSecond(), $server->getTicksPerSecondAverage(),
			memory_get_usage(true), memory_get_peak_usage(true), self::memoryLimit(), round($load, 2),
		]);
	}

	private static function memoryLimit() : int{
		$limit = trim((string) ini_get("memory_limit"));
		$bytes = (int) $limit;
		return match(strtolower(substr($limit, -1))){
			"g" => $bytes * 1024 ** 3,
			"m" => $bytes * 1024 ** 2,
			"k" => $bytes * 1024,
			default => $bytes,
		};
	}

	/** @param list<mixed> $f */
	private function handle(string $name, array $f) : void{
		if(str_ends_with($name, "ResponsePacket")){
			$id = (string) array_pop($f);
			$callback = $this->callbacks[$id] ?? null;
			unset($this->callbacks[$id]);
			if($callback !== null){
				$callback($f);
			}
			return;
		}
		switch($name){
			case "DisconnectPacket":
				$this->getLogger()->info("RustCL stopped this server (" . ($f[0] ?? "") . ")");
				(new CloudDisconnectEvent((string) ($f[0] ?? "")))->call();
				$this->connection?->close();
				$this->connection = null;
				$this->getServer()->shutdown();
				break;
			case "BulkSyncPacket":
				$this->servers = self::byName($f[0] ?? []);
				$this->templates = self::byName($f[1] ?? []);
				$this->players = self::byName($f[2] ?? []);
				$this->groups = self::byName($f[3] ?? []);
				break;
			case "ServerSyncPacket":
				$name = (string) ($f[0]["name"] ?? "");
				$old = $this->servers[$name] ?? null;
				self::sync($this->servers, $f);
				$new = $this->servers[$name] ?? null;
				if($old === null && $new !== null){
					(new CloudServerStartEvent($name, (string) ($new["template"] ?? "")))->call();
				}elseif($old !== null && $new === null){
					(new CloudServerStopEvent($name, (string) ($old["template"] ?? "")))->call();
				}elseif($old !== null && $new !== null && ($old["serverStatus"] ?? "") !== ($new["serverStatus"] ?? "")){
					(new CloudServerStatusChangeEvent($name, (string) ($old["serverStatus"] ?? ""), (string) ($new["serverStatus"] ?? "")))->call();
				}
				break;
			case "TemplateSyncPacket":
				self::sync($this->templates, $f);
				break;
			case "PlayerSyncPacket":
				$name = (string) ($f[0]["name"] ?? "");
				$old = $this->players[$name] ?? null;
				self::sync($this->players, $f);
				$new = $this->players[$name] ?? null;
				$from = $old["currentServer"] ?? null;
				$to = $new["currentServer"] ?? null;
				if($old === null && $new !== null){
					(new CloudPlayerJoinNetworkEvent($name, $to === null ? null : (string) $to))->call();
				}elseif($old !== null && $new === null){
					(new CloudPlayerQuitNetworkEvent($name, $from === null ? null : (string) $from))->call();
				}elseif($to !== null && $to !== $from){
					(new CloudPlayerSwitchServerEvent($name, $from === null ? null : (string) $from, (string) $to))->call();
				}
				break;
			case "CustomMessagePacket":
				[$channel, $from, , $data] = $f + [null, null, null, null];
				if(is_string($channel) && is_array($data)){
					RustCloudAPI::deliver($channel, (string) $from, $data);
					(new CloudMessageEvent($channel, (string) $from, $data))->call();
				}
				break;
			case "ServerGroupSyncPacket":
				self::sync($this->groups, $f);
				break;
			case "ModuleSyncPacket":
				$this->modules = array_map(fn($on) => $on === true, (array) ($f[0] ?? []));
				break;
			case "SignSyncPacket":
				$this->signs?->load(array_values(array_filter((array) ($f[0] ?? []), "is_array")));
				break;
			case "MaintenanceListSyncPacket":
				$this->maintenance = array_values($f[0] ?? []);
				break;
			case "ManagerListSyncPacket":
				$managers = array_values(array_unique(array_map(fn($n) => strtolower((string) $n), (array) ($f[0] ?? []))));
				// Someone taken off the list loses OP; everyone on it who is online gets it right away.
				foreach(array_diff($this->managers, $managers) as $removed){
					$this->setOp($removed, false);
				}
				$this->managers = $managers;
				foreach($this->getServer()->getOnlinePlayers() as $player){
					if($this->isManager($player->getName())){
						$this->setOp($player->getName(), true);
					}
				}
				break;
			case "NotificationListSyncPacket":
				$this->notify = array_values($f[0] ?? []);
				break;
			case "CloudNotificationPacket":
				foreach($this->getServer()->getOnlinePlayers() as $player){
					if(in_array($player->getName(), $this->notify, true) && $player->hasPermission("rustbridge.notify")){
						$player->sendMessage(self::PREFIX . ($f[2] ?? $f[0]));
					}
				}
				break;
			case "PlayerKickPacket":
				$this->getServer()->getPlayerExact((string) $f[0])?->kick((string) ($f[1] ?? ""), null, ($f[2] ?? "") !== "" ? (string) $f[2] : null);
				break;
			case "PlayerTextPacket":
				$player = $this->getServer()->getPlayerExact((string) $f[0]);
				if($player !== null){
					self::sendText($player, (string) ($f[1] ?? ""), (string) ($f[2] ?? "MESSAGE"));
				}
				break;
			case "PlayerTransferPacket":
				// The cloud sends this here when the player has no proxy, so this server moves them itself.
				$player = $this->getServer()->getPlayerExact((string) $f[0]);
				$target = $this->servers[(string) ($f[1] ?? "")] ?? null;
				if($player !== null && $target !== null){
					$player->transfer($this->transferAddress, (int) $target["port"], "Moving to " . $f[1]);
				}
				break;
			case "CommandExecuteRequestPacket":
				$sender = new CapturingSender($this->getServer(), $this->getServer()->getLanguage());
				$command = (string) $f[0];
				$this->getServer()->dispatchCommand($sender, $command);
				$this->send("CommandExecuteResponsePacket", [["id" => $f[1] ?? "", "command_line" => $command, "messages" => $sender->lines], $f[2] ?? ""]);
				break;
		}
	}

	public static function sendText(Player $player, string $text, string $type) : void{
		match($type){
			"POPUP" => $player->sendPopup($text),
			"TIP" => $player->sendTip($text),
			"TITLE" => $player->sendTitle($text),
			"ACTION_BAR" => $player->sendActionBarMessage($text),
			"TOAST_NOTIFICATION" => $player->sendToastNotification("RustCL", $text),
			default => $player->sendMessage($text),
		};
	}

	/**
	 * @param array<mixed> $list
	 * @return array<string, array<string, mixed>>
	 */
	private static function byName(array $list) : array{
		$out = [];
		foreach($list as $entry){
			if(is_array($entry) && isset($entry["name"])){
				$out[(string) $entry["name"]] = $entry;
			}
		}
		return $out;
	}

	/**
	 * @param array<string, array<string, mixed>> $into
	 * @param list<mixed>                          $f [entry, removed]
	 */
	private static function sync(array &$into, array $f) : void{
		$entry = $f[0] ?? null;
		if(!is_array($entry) || !isset($entry["name"])){
			return;
		}
		if(($f[1] ?? false) === true){
			unset($into[$entry["name"]]);
		}else{
			$into[$entry["name"]] = $entry;
		}
	}

	public function isManager(string $player) : bool{
		return in_array(strtolower($player), $this->managers, true);
	}

	/** Saves OP to ops.txt and applies it to the player now, also during login before they are in the online list. */
	private function setOp(string $name, bool $op, ?Player $player = null) : void{
		$server = $this->getServer();
		if($op && !$server->isOp($name)){
			$server->addOp($name);
		}elseif(!$op && $server->isOp($name)){
			$server->removeOp($name);
		}
		($player ?? $server->getPlayerExact($name))?->setBasePermission(DefaultPermissions::ROOT_OPERATOR, $op);
	}

	private function onLogin(PlayerLoginEvent $event) : void{
		$player = $event->getPlayer();
		// Before the maintenance check, so managers can join a template in maintenance too.
		if($this->isManager($player->getName())){
			$this->setOp($player->getName(), true, $player);
		}
		$template = $this->templates[$this->template] ?? [];
		if(($template["maintenance"] ?? false) === true && !in_array($player->getName(), $this->maintenance, true) && !$player->hasPermission("rustbridge.maintenance.bypass")){
			$event->setKickMessage(TextFormat::RED . "This server is in maintenance.");
			$event->cancel();
		}
	}

	private function onJoin(PlayerJoinEvent $event) : void{
		$player = $event->getPlayer();
		$address = $player->getNetworkSession()->getIp() . ":" . $player->getNetworkSession()->getPort();
		$this->send("PlayerConnectPacket", [[
			"name" => $player->getName(), "address" => $address, "xboxUserId" => $player->getXuid(),
			"uniqueId" => $player->getUniqueId()->toString(), "currentServer" => $this->name, "currentProxy" => null,
		]]);
		$this->updateStatus(count($this->getServer()->getOnlinePlayers()));
	}

	private function onQuit(PlayerQuitEvent $event) : void{
		$this->send("PlayerDisconnectPacket", [$event->getPlayer()->getName()]);
		$this->updateStatus(count($this->getServer()->getOnlinePlayers()) - 1);
	}

	private function onKick(PlayerKickEvent $event) : void{
		$reason = $event->getDisconnectReason();
		$text = $reason instanceof Translatable ? $this->getServer()->getLanguage()->translate($reason) : $reason;
		$this->send("CloudNotificationPacket", ["PLAYER_KICKED", ["player" => $event->getPlayer()->getName(), "server" => $this->name, "reason" => TextFormat::clean($text)]]);
	}

	private function updateStatus(int $players) : void{
		$status = $this->inGame ? "IN_GAME" : ($players >= $this->getServer()->getMaxPlayers() ? "FULL" : "ONLINE");
		if($status !== $this->status && $this->verified){
			$this->status = $status;
			$this->send("ServerChangeStatusPacket", [$this->name, $status]);
		}
	}
}
