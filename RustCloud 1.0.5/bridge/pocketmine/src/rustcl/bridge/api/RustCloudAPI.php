<?php

declare(strict_types=1);

namespace rustcl\bridge\api;

use pocketmine\player\Player;
use pocketmine\utils\Utils;
use rustcl\bridge\RustBridge;

/**
 * Public API of RustBridge for other plugins. Everything reads the cloud state RustBridge already keeps, and
 * every request goes over RustBridge's one connection; nothing here blocks. Plugins normally use it through the
 * RustBridge API virion (rustcl\api\RustCloud), which also works when RustBridge isn't installed.
 */
final class RustCloudAPI{
	/** Semver of this API. The virion refuses a different major version. */
	public const API_VERSION = "1.0.0";

	public const MESSAGE = "MESSAGE";
	public const POPUP = "POPUP";
	public const TIP = "TIP";
	public const TITLE = "TITLE";
	public const ACTION_BAR = "ACTION_BAR";
	public const TOAST = "TOAST_NOTIFICATION";

	/** @var array<string, list<\Closure(string, array<mixed>) : void>> channel => subscribers */
	private static array $subscribers = [];

	private function __construct(){}

	private static function bridge() : ?RustBridge{
		$bridge = RustBridge::getInstance();
		return $bridge !== null && $bridge->isEnabled() ? $bridge : null;
	}

	/** True once this server is verified by RustCL. Before that, lists are empty and actions do nothing. */
	public static function isConnected() : bool{
		return self::bridge()?->isConnected() ?? false;
	}

	public static function getServerName() : string{
		return self::bridge()?->getServerName() ?? "";
	}

	public static function getTemplateName() : string{
		return self::bridge()?->getTemplateName() ?? "";
	}

	// ---- servers and templates ----

	/** @return list<CloudServer> every server and proxy, or only those of one template */
	public static function getServers(?string $template = null) : array{
		$bridge = self::bridge();
		if($bridge === null){
			return [];
		}
		$out = [];
		foreach($bridge->servers as $name => $s){
			if($template === null || ($s["template"] ?? "") === $template){
				$out[] = CloudServer::from($s, $bridge->playerCount((string) $name));
			}
		}
		return $out;
	}

	public static function getServer(string $name) : ?CloudServer{
		$bridge = self::bridge();
		$s = $bridge?->servers[$name] ?? null;
		return $bridge === null || $s === null ? null : CloudServer::from($s, $bridge->playerCount($name));
	}

	/** @return list<CloudTemplate> */
	public static function getTemplates() : array{
		$bridge = self::bridge();
		return $bridge === null ? [] : array_values(array_map(fn(array $t) => self::template($bridge, $t), $bridge->templates));
	}

	public static function getTemplate(string $name) : ?CloudTemplate{
		$bridge = self::bridge();
		$t = $bridge?->templates[$name] ?? null;
		return $bridge === null || $t === null ? null : self::template($bridge, $t);
	}

	/** @param array<string, mixed> $t */
	private static function template(RustBridge $bridge, array $t) : CloudTemplate{
		$players = 0;
		foreach($bridge->servers as $name => $s){
			if(($s["template"] ?? "") === ($t["name"] ?? null)){
				$players += $bridge->playerCount((string) $name);
			}
		}
		return CloudTemplate::from($t, $players);
	}

	/** @return array<string, list<string>> group name => its template names */
	public static function getGroups() : array{
		$out = [];
		foreach(self::bridge()?->groups ?? [] as $name => $g){
			$out[(string) $name] = array_values(array_map("strval", (array) ($g["templates"] ?? [])));
		}
		return $out;
	}

	// ---- players ----

	public static function getPlayer(string $name) : ?CloudPlayer{
		$p = self::bridge()?->players[$name] ?? null;
		return $p === null ? null : CloudPlayer::from($p);
	}

	/** @return list<CloudPlayer> everyone on the network */
	public static function getOnlinePlayers() : array{
		return array_values(array_map(fn(array $p) => CloudPlayer::from($p), self::bridge()?->players ?? []));
	}

	public static function getNetworkPlayerCount() : int{
		return count(self::bridge()?->players ?? []);
	}

	// ---- actions ----

	/** Moves a player (on any server) to a cloud server. False if the player or server is unknown, or they are already there. */
	public static function transfer(Player|string $player, string $server) : bool{
		$bridge = self::bridge();
		$name = self::name($player);
		return $bridge !== null && isset($bridge->players[$name]) && $bridge->transfer($name, $server);
	}

	/** Moves a player to the emptiest online, non-full server of a template (not the one they are on). */
	public static function transferToTemplate(Player|string $player, string $template) : bool{
		$bridge = self::bridge();
		if($bridge === null){
			return false;
		}
		$name = self::name($player);
		if(!isset($bridge->players[$name])){
			return false;
		}
		$current = $bridge->players[$name]["currentServer"] ?? null;
		foreach($bridge->onlineServers($template) as $server){
			if($server !== $current){
				return $bridge->transfer($name, $server);
			}
		}
		return false;
	}

	/** Moves a player to the emptiest lobby server. False if no lobby is available. */
	public static function sendToLobby(Player|string $player) : bool{
		$bridge = self::bridge();
		$lobby = $bridge?->lobbyServer();
		$name = self::name($player);
		return $bridge !== null && $lobby !== null && isset($bridge->players[$name]) && $bridge->transfer($name, $lobby);
	}

	/** Kicks a player from wherever they are on the network. False if they aren't online. */
	public static function kick(string $player, string $reason) : bool{
		$bridge = self::bridge();
		if($bridge === null || !isset($bridge->players[$player])){
			return false;
		}
		$here = $bridge->getServer()->getPlayerExact($player);
		if($here !== null){
			$here->kick($reason);
		}else{
			$bridge->send("PlayerKickPacket", [$player, $reason, ""]);
		}
		return true;
	}

	/**
	 * Shows text to a player anywhere on the network.
	 * @param string $type one of the MESSAGE / POPUP / TIP / TITLE / ACTION_BAR / TOAST constants
	 */
	public static function message(string $player, string $text, string $type = self::MESSAGE) : bool{
		$bridge = self::bridge();
		if($bridge === null || !isset($bridge->players[$player])){
			return false;
		}
		if(!in_array($type, RustBridge::TEXT_TYPES, true)){
			throw new \InvalidArgumentException("Unknown text type $type");
		}
		$here = $bridge->getServer()->getPlayerExact($player);
		if($here !== null){
			RustBridge::sendText($here, $text, $type);
		}else{
			$bridge->send("PlayerTextPacket", [$player, $text, $type]);
		}
		return true;
	}

	// ---- cloud control: the same power as a cloud manager, so only call these for trusted senders ----

	/**
	 * Starts servers of a template.
	 * @param (\Closure(string $result) : void)|null $then "NONE" on success, else "TEMPLATE_EXISTENCE" or "MAX_SERVERS"
	 */
	public static function startServer(string $template, int $count = 1, ?\Closure $then = null) : void{
		self::ask("ServerStartRequestPacket", [$template, max(1, $count)], $then);
	}

	/**
	 * Stops a server, or every server of a template when given a template name.
	 * @param (\Closure(string $result) : void)|null $then "NONE" on success, else "SERVER_EXISTENCE"
	 */
	public static function stopServer(string $name, bool $force = false, ?\Closure $then = null) : void{
		self::ask("ServerStopRequestPacket", [$name, $force], $then);
	}

	/**
	 * Saves a server's worlds into its template.
	 * @param (\Closure(string $result) : void)|null $then "NONE", "SERVER_EXISTENCE" or "REQUEST_TIMEOUT"
	 */
	public static function saveServer(string $name, ?\Closure $then = null) : void{
		self::ask("ServerSaveRequestPacket", [$name], $then);
	}

	/**
	 * Runs a console command on another server.
	 * @param (\Closure(list<string>|null $lines) : void)|null $then the command's output; null if the server is unknown or didn't answer in 5 seconds
	 */
	public static function execute(string $server, string $command, ?\Closure $then = null) : void{
		$bridge = self::bridge();
		if($then !== null){
			Utils::validateCallableSignature(function(?array $lines) : void{}, $then);
		}
		if($bridge === null){
			$then?->__invoke(null);
			return;
		}
		$bridge->request("CommandExecuteRequestPacket", [$server, $command], function(array $f) use ($then) : void{
			$result = $f[0] ?? null;
			$then?->__invoke(is_array($result) ? array_values(array_map("strval", (array) ($result["messages"] ?? []))) : null);
		});
	}

	/**
	 * @param list<mixed>                           $payload
	 * @param (\Closure(string) : void)|null $then
	 */
	private static function ask(string $packet, array $payload, ?\Closure $then) : void{
		if($then !== null){
			Utils::validateCallableSignature(function(string $result) : void{}, $then);
		}
		$bridge = self::bridge();
		if($bridge === null){
			$then?->__invoke("NOT_CONNECTED");
			return;
		}
		$bridge->request($packet, $payload, fn(array $f) => $then?->__invoke((string) ($f[0] ?? "")));
	}

	// ---- cross-server messages ----

	/**
	 * Sends JSON data to one server, or to every other PocketMine server when $targetServer is null.
	 * Channel: 1-64 characters of A-Z a-z 0-9 _ - . : ; data: at most 64 KiB as JSON.
	 * @param array<mixed> $data
	 */
	public static function publish(string $channel, array $data, ?string $targetServer = null) : void{
		self::checkChannel($channel);
		self::bridge()?->send("CustomMessagePacket", [$channel, "", $targetServer ?? "", $data]);
	}

	/**
	 * Calls $handler for every message on a channel that reaches this server.
	 * @param \Closure(string $fromServer, array<mixed> $data) : void $handler
	 */
	public static function subscribe(string $channel, \Closure $handler) : void{
		self::checkChannel($channel);
		Utils::validateCallableSignature(function(string $fromServer, array $data) : void{}, $handler);
		self::$subscribers[$channel][] = $handler;
	}

	private static function checkChannel(string $channel) : void{
		if(preg_match('/^[A-Za-z0-9_.:-]{1,64}$/', $channel) !== 1){
			throw new \InvalidArgumentException("Invalid channel \"$channel\": use 1-64 characters of A-Z a-z 0-9 _ - . :");
		}
	}

	/**
	 * @internal called by RustBridge
	 * @param array<mixed> $data
	 */
	public static function deliver(string $channel, string $from, array $data) : void{
		foreach(self::$subscribers[$channel] ?? [] as $handler){
			try{
				$handler($from, $data);
			}catch(\Throwable $e){
				// one broken subscriber must not stop the others
				\GlobalLogger::get()->logException($e);
			}
		}
	}

	private static function name(Player|string $player) : string{
		return $player instanceof Player ? $player->getName() : $player;
	}
}
