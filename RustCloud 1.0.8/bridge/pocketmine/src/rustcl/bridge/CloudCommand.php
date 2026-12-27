<?php

declare(strict_types=1);

namespace rustcl\bridge;

use pocketmine\command\Command;
use pocketmine\command\CommandSender;
use pocketmine\player\Player;

/** /cloud: the control panel for players, plus start/stop/save/list for players and the console. */
final class CloudCommand extends Command{
	private Panel $panel;

	public function __construct(private RustBridge $bridge){
		parent::__construct("cloud", "Manage the RustCL network", "/cloud [list|start|stop|save|help]");
		$this->setPermission("rustbridge.command");
		$this->panel = new Panel($bridge);
	}

	public function execute(CommandSender $sender, string $commandLabel, array $args) : void{
		if(!$this->testPermission($sender)){
			return;
		}
		$reply = function(string $message) use ($sender) : void{
			if(!$sender instanceof Player || $sender->isConnected()){
				$sender->sendMessage(RustBridge::PREFIX . $message);
			}
		};
		$arg = fn(int $i) : ?string => isset($args[$i]) ? (string) $args[$i] : null;
		switch($arg(0)){
			case null:
				if($sender instanceof Player){
					$this->panel->open($sender);
				}else{
					$this->help($reply);
				}
				return;
			case "list":
				$this->list($sender, strtolower($arg(1) ?? "servers"), $reply);
				return;
			case "start":
				if($arg(1) === null){
					$reply("§cUsage: /cloud start <template> [count]");
					return;
				}
				$this->panel->start($arg(1), max(1, (int) ($arg(2) ?? 1)), $reply);
				return;
			case "stop":
				if($arg(1) === null){
					$reply("§cUsage: /cloud stop <server|template|group> [force]");
					return;
				}
				$this->panel->stop($arg(1), in_array(strtolower($arg(2) ?? ""), ["force", "true", "-f"], true), $reply);
				return;
			case "save":
				$this->panel->save($arg(1) ?? $this->bridge->getServerName(), $reply);
				return;
			default:
				$this->help($reply);
		}
	}

	/** @param \Closure(string) : void $reply */
	private function help(\Closure $reply) : void{
		$reply("§7/cloud §8- §fopen the control panel (in-game)");
		$reply("§7/cloud list [servers|templates|modules|players|groups] §8- §flist what the cloud runs");
		$reply("§7/cloud start <template> [count] §8- §fstart servers");
		$reply("§7/cloud stop <server|template|group> [force] §8- §fstop servers");
		$reply("§7/cloud save [server] §8- §fsave worlds into the template");
		$reply("§7/cloudnotify §8- §ftoggle cloud notifications");
	}

	/** @param \Closure(string) : void $reply */
	private function list(CommandSender $sender, string $what, \Closure $reply) : void{
		$b = $this->bridge;
		$rows = [];
		switch($what){
			case "servers":
				foreach($b->servers as $n => $s){
					$rows[] = "§e$n §7" . ($s["serverStatus"] ?? "?") . " §8| §7" . $b->playerCount((string) $n) . "/" . ($s["maxPlayers"] ?? "?") . " §8| §7port " . ($s["port"] ?? "?");
				}
				break;
			case "templates":
				foreach($b->templates as $n => $t){
					$running = count(array_filter($b->servers, fn(array $s) => ($s["template"] ?? "") === $n));
					$rows[] = "§e$n §7" . ($t["templateType"] ?? "server") . (($t["lobby"] ?? false) === true ? " §8| §alobby" : "")
						. (($t["maintenance"] ?? false) === true ? " §8| §cmaintenance" : "") . " §8| §7$running/" . ($t["maxServerCount"] ?? "?") . " servers";
				}
				break;
			case "modules":
				foreach($b->modules as $n => $on){
					$rows[] = "§e$n " . ($on ? "§aon" : "§coff");
				}
				break;
			case "players":
				foreach($b->players as $n => $p){
					$rows[] = "§e$n §7on " . ($p["currentServer"] ?? "?") . (($p["currentProxy"] ?? null) !== null ? " §8via §7" . $p["currentProxy"] : "");
				}
				break;
			case "groups":
				foreach($b->groups as $n => $g){
					$rows[] = "§e$n §7" . implode(", ", (array) ($g["templates"] ?? []));
				}
				break;
			default:
				$reply("§cUsage: /cloud list [servers|templates|modules|players|groups]");
				return;
		}
		sort($rows);
		$reply("§7" . ucfirst($what) . " (§e" . count($rows) . "§7):");
		foreach($rows as $row){
			$sender->sendMessage(" §8- " . $row);
		}
	}
}
