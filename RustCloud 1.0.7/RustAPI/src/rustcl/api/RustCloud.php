<?php

declare(strict_types=1);

namespace rustcl\api;

use pocketmine\event\Listener;
use pocketmine\player\Player;
use pocketmine\plugin\Plugin;
use pocketmine\Server;
use rustcl\bridge\api\CloudPlayer;
use rustcl\bridge\api\CloudServer;
use rustcl\bridge\api\CloudTemplate;
use rustcl\bridge\api\RustCloudAPI;

/**
 * RustAPI virion: the RustCL cloud for any PocketMine-MP 5 plugin.
 *
 * Forwards to RustBridge (or RustBridgeLBF), which every RustCL server already runs. Without it (a server not
 * started by RustCL, or an incompatible version) isAvailable() is false and every call does nothing and returns
 * null / false / an empty list, so a plugin using this also runs outside the cloud.
 * Add `softdepend: [RustBridge, RustBridgeLBF]` to plugin.yml so RustBridge enables first.
 */
final class RustCloud{
	/** RustBridge's RustCloudAPI::API_VERSION must have this major version. */
	public const API_MAJOR = 1;

	private static ?bool $compatible = null;

	private function __construct(){}

	/** RustBridge is installed, enabled and compatible. The cloud state may still be loading: see isConnected(). */
	public static function isAvailable() : bool{
		if(!class_exists(RustCloudAPI::class)){
			return false;
		}
		$plugins = Server::getInstance()->getPluginManager();
		$bridge = $plugins->getPlugin("RustBridge") ?? $plugins->getPlugin("RustBridgeLBF");
		if($bridge === null || !$bridge->isEnabled()){
			return false;
		}
		if(self::$compatible === null){
			self::$compatible = (int) explode(".", RustCloudAPI::API_VERSION)[0] === self::API_MAJOR;
			if(!self::$compatible){
				Server::getInstance()->getLogger()->error("[RustAPI] RustBridge has API " . RustCloudAPI::API_VERSION . ", but this plugin was built for " . self::API_MAJOR . ".x. Cloud features are off; update RustCL or the plugin.");
			}
		}
		return self::$compatible;
	}

	/**
	 * Registers a listener for the cloud events (rustcl\bridge\api\event\*) only when RustBridge is there:
	 * registering it without RustBridge would fail, because those event classes don't exist then.
	 */
	public static function registerEvents(Listener $listener, Plugin $plugin) : bool{
		if(!self::isAvailable()){
			return false;
		}
		Server::getInstance()->getPluginManager()->registerEvents($listener, $plugin);
		return true;
	}

	/** Verified by RustCL; before that, lists are empty and actions do nothing. */
	public static function isConnected() : bool{
		return self::isAvailable() && RustCloudAPI::isConnected();
	}

	public static function getServerName() : string{
		return self::isAvailable() ? RustCloudAPI::getServerName() : "";
	}

	public static function getTemplateName() : string{
		return self::isAvailable() ? RustCloudAPI::getTemplateName() : "";
	}

	// ---- servers and templates ----

	/** @return list<CloudServer> */
	public static function getServers(?string $template = null) : array{
		return self::isAvailable() ? RustCloudAPI::getServers($template) : [];
	}

	public static function getServer(string $name) : ?CloudServer{
		return self::isAvailable() ? RustCloudAPI::getServer($name) : null;
	}

	/** @return list<CloudTemplate> */
	public static function getTemplates() : array{
		return self::isAvailable() ? RustCloudAPI::getTemplates() : [];
	}

	public static function getTemplate(string $name) : ?CloudTemplate{
		return self::isAvailable() ? RustCloudAPI::getTemplate($name) : null;
	}

	/** @return array<string, list<string>> group => template names */
	public static function getGroups() : array{
		return self::isAvailable() ? RustCloudAPI::getGroups() : [];
	}

	// ---- players ----

	public static function getPlayer(string $name) : ?CloudPlayer{
		return self::isAvailable() ? RustCloudAPI::getPlayer($name) : null;
	}

	/** @return list<CloudPlayer> */
	public static function getOnlinePlayers() : array{
		return self::isAvailable() ? RustCloudAPI::getOnlinePlayers() : [];
	}

	public static function getNetworkPlayerCount() : int{
		return self::isAvailable() ? RustCloudAPI::getNetworkPlayerCount() : 0;
	}

	// ---- actions ----

	public static function transfer(Player|string $player, string $server) : bool{
		return self::isAvailable() && RustCloudAPI::transfer($player, $server);
	}

	public static function transferToTemplate(Player|string $player, string $template) : bool{
		return self::isAvailable() && RustCloudAPI::transferToTemplate($player, $template);
	}

	public static function sendToLobby(Player|string $player) : bool{
		return self::isAvailable() && RustCloudAPI::sendToLobby($player);
	}

	public static function kick(string $player, string $reason) : bool{
		return self::isAvailable() && RustCloudAPI::kick($player, $reason);
	}

	/** @param string $type MESSAGE, POPUP, TIP, TITLE, ACTION_BAR or TOAST_NOTIFICATION */
	public static function message(string $player, string $text, string $type = "MESSAGE") : bool{
		return self::isAvailable() && RustCloudAPI::message($player, $text, $type);
	}

	// ---- cloud control (cloud-manager power: only for trusted senders) ----

	/** @param (\Closure(string $result) : void)|null $then "NONE" on success */
	public static function startServer(string $template, int $count = 1, ?\Closure $then = null) : void{
		self::isAvailable() ? RustCloudAPI::startServer($template, $count, $then) : $then?->__invoke("NOT_AVAILABLE");
	}

	/** @param (\Closure(string $result) : void)|null $then "NONE" on success */
	public static function stopServer(string $name, bool $force = false, ?\Closure $then = null) : void{
		self::isAvailable() ? RustCloudAPI::stopServer($name, $force, $then) : $then?->__invoke("NOT_AVAILABLE");
	}

	/** @param (\Closure(string $result) : void)|null $then "NONE" on success */
	public static function saveServer(string $name, ?\Closure $then = null) : void{
		self::isAvailable() ? RustCloudAPI::saveServer($name, $then) : $then?->__invoke("NOT_AVAILABLE");
	}

	/** @param (\Closure(list<string>|null $lines) : void)|null $then */
	public static function execute(string $server, string $command, ?\Closure $then = null) : void{
		self::isAvailable() ? RustCloudAPI::execute($server, $command, $then) : $then?->__invoke(null);
	}

	// ---- cross-server messages ----

	/** @param array<mixed> $data JSON data, at most 64 KiB; $targetServer null = every other server */
	public static function publish(string $channel, array $data, ?string $targetServer = null) : bool{
		if(!self::isAvailable()){
			return false;
		}
		RustCloudAPI::publish($channel, $data, $targetServer);
		return true;
	}

	/** @param \Closure(string $fromServer, array<mixed> $data) : void $handler */
	public static function subscribe(string $channel, \Closure $handler) : bool{
		if(!self::isAvailable()){
			return false;
		}
		RustCloudAPI::subscribe($channel, $handler);
		return true;
	}
}
