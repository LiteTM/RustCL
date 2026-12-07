<?php

declare(strict_types=1);

namespace rustcl\bridge;

use pocketmine\event\EventPriority;
use pocketmine\event\player\PlayerJoinEvent;
use pocketmine\event\player\PlayerKickEvent;
use pocketmine\event\player\PlayerLoginEvent;
use pocketmine\event\player\PlayerQuitEvent;
use pocketmine\lang\Translatable;
use pocketmine\player\Player;
use pocketmine\plugin\PluginBase;
use pocketmine\scheduler\ClosureTask;
use pocketmine\utils\TextFormat;

final class RustBridge extends PluginBase{
	public const PREFIX = "§8[§6RustCL§8] §r";

	private static ?self $instance = null;

	private ?Connection $connection = null;
	private string $name = "";
	private string $template = "";
	private int $timeout = 15;
	private float $lastPacket = 0;
	private bool $verified = false;
	private bool $inGame = false;
	private string $status = "ONLINE";
	private float $cpuTime = 0;
	private float $cpuAt = 0;

	/** @var array<string, array<string, mixed>> */
	public array $servers = [];
	/** @var array<string, array<string, mixed>> */
	public array $templates = [];
	/** @var array<string, array<string, mixed>> */
	public array $players = [];
	/** @var list<string> */
	private array $maintenance = [];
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
		$this->lastPacket = microtime(true);
		$this->request("ServerHandshakeRequestPacket", [$this->name, getmypid(), $this->getServer()->getMaxPlayers()], function(array $f) : void{
			if(($f[0] ?? "") !== "VERIFIED"){
				$this->getLogger()->critical("RustCL denied the handshake, shutting down.");
				$this->getServer()->shutdown();
				return;
			}
			$this->verified = true;
			$this->getLogger()->info("Connected to RustCL as " . $this->name);
		});

		$events = $this->getServer()->getPluginManager();
		$events->registerEvent(PlayerLoginEvent::class, $this->onLogin(...), EventPriority::HIGH, $this);
		$events->registerEvent(PlayerJoinEvent::class, $this->onJoin(...), EventPriority::MONITOR, $this);
		$events->registerEvent(PlayerQuitEvent::class, $this->onQuit(...), EventPriority::MONITOR, $this);
		$events->registerEvent(PlayerKickEvent::class, $this->onKick(...), EventPriority::MONITOR, $this);
		$this->getServer()->getCommandMap()->register("rustbridge", new CloudCommand($this));

		$tick = 0;
		$this->getScheduler()->scheduleRepeatingTask(new ClosureTask(function() use (&$tick) : void{
			$this->poll();
			if(++$tick % 20 === 0){
				$this->keepAlive();
			}
		}), 1);
	}

	protected function onDisable() : void{
		$this->connection?->close();
		$this->connection = null;
	}

	public function getServerName() : string{
		return $this->name;
	}

	/** @return list<string> */
	public function notifyList() : array{
		return $this->notify;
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
				$this->connection?->close();
				$this->connection = null;
				$this->getServer()->shutdown();
				break;
			case "BulkSyncPacket":
				$this->servers = self::byName($f[0] ?? []);
				$this->templates = self::byName($f[1] ?? []);
				$this->players = self::byName($f[2] ?? []);
				break;
			case "ServerSyncPacket":
				self::sync($this->servers, $f);
				break;
			case "TemplateSyncPacket":
				self::sync($this->templates, $f);
				break;
			case "PlayerSyncPacket":
				self::sync($this->players, $f);
				break;
			case "MaintenanceListSyncPacket":
				$this->maintenance = array_values($f[0] ?? []);
				break;
			case "NotificationListSyncPacket":
				$this->notify = array_values($f[0] ?? []);
				break;
			case "CloudNotificationPacket":
				foreach($this->getServer()->getOnlinePlayers() as $player){
					if(in_array($player->getName(), $this->notify, true)){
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
				$this->getLogger()->warning("Can't move " . $f[0] . " to " . ($f[1] ?? "?") . ": transfers between servers need a proxy.");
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

	private function onLogin(PlayerLoginEvent $event) : void{
		$player = $event->getPlayer();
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
