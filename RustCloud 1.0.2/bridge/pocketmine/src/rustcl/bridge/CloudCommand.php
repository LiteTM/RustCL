<?php

declare(strict_types=1);

namespace rustcl\bridge;

use pocketmine\command\Command;
use pocketmine\command\CommandSender;
use pocketmine\player\Player;

final class CloudCommand extends Command{
	public function __construct(private RustBridge $bridge){
		parent::__construct("cloud", "Manage the RustCL network", "/cloud <list|start|stop|save|notify>");
		$this->setPermission("rustbridge.command");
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
		$arg = fn(int $i) => isset($args[$i]) ? (string) $args[$i] : null;
		switch($arg(0)){
			case "list":
				$servers = $this->bridge->servers;
				ksort($servers);
				$reply("§7Servers (§e" . count($servers) . "§7):");
				foreach($servers as $name => $s){
					$sender->sendMessage(" §8- §e$name §7" . $s["serverStatus"] . " §8| §7" . $this->bridge->playerCount($name) . "/" . $s["maxPlayers"] . " §8| §7port " . $s["port"]);
				}
				return;
			case "start":
				if($arg(1) === null){
					$reply("§cUsage: /cloud start <template> [count]");
					return;
				}
				$count = max(1, (int) ($arg(2) ?? 1));
				$this->bridge->request("ServerStartRequestPacket", [$arg(1), $count], fn(array $f) => $reply(match($f[0] ?? ""){
					"NONE" => "§aStarting $count server(s) of §e" . $arg(1) . "§a.",
					"TEMPLATE_EXISTENCE" => "§cThe template §e" . $arg(1) . "§c doesn't exist.",
					"MAX_SERVERS" => "§cThe template §e" . $arg(1) . "§c already runs its maximum number of servers.",
					default => "§cCould not start servers: " . ($f[0] ?? "?"),
				}));
				return;
			case "stop":
				if($arg(1) === null){
					$reply("§cUsage: /cloud stop <server|template|group>");
					return;
				}
				$this->bridge->request("ServerStopRequestPacket", [$arg(1), false], fn(array $f) => $reply(($f[0] ?? "") === "NONE" ? "§aStopping §e" . $arg(1) . "§a." : "§cNo server matches §e" . $arg(1) . "§c."));
				return;
			case "save":
				$target = $arg(1) ?? $this->bridge->getServerName();
				$this->bridge->request("ServerSaveRequestPacket", [$target], fn(array $f) => $reply(match($f[0] ?? ""){
					"NONE" => "§aSaved §e$target§a into its template.",
					"SERVER_EXISTENCE" => "§cThe server §e$target§c doesn't exist.",
					default => "§cSaving §e$target§c timed out.",
				}));
				return;
			case "notify":
				if(!$sender instanceof Player){
					$reply("§cOnly players can receive notifications.");
					return;
				}
				$on = !in_array($sender->getName(), $this->bridge->notifyList(), true);
				$this->bridge->send("PlayerUpdateNotificationStatePacket", [$sender->getName(), $on]);
				$reply($on ? "§aYou will now receive cloud notifications." : "§cYou will no longer receive cloud notifications.");
				return;
			default:
				$reply("§7/cloud list §8- §fservers and their status");
				$reply("§7/cloud start <template> [count] §8- §fstart servers");
				$reply("§7/cloud stop <server|template|group> §8- §fstop servers");
				$reply("§7/cloud save [server] §8- §fsave worlds into the template");
				$reply("§7/cloud notify §8- §ftoggle cloud notifications");
		}
	}
}
