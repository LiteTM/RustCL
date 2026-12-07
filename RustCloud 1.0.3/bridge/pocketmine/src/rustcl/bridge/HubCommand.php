<?php

declare(strict_types=1);

namespace rustcl\bridge;

use pocketmine\command\Command;
use pocketmine\command\CommandSender;
use pocketmine\player\Player;

/** /hub and /lobby: move to the emptiest online lobby server. Not registered by RustBridgeLBF. */
final class HubCommand extends Command{
	public function __construct(private RustBridge $bridge){
		parent::__construct("hub", "Go to a lobby server", "/hub", ["lobby"]);
		$this->setPermission("rustbridge.hub");
	}

	public function execute(CommandSender $sender, string $commandLabel, array $args) : void{
		if(!$this->testPermission($sender)){
			return;
		}
		if(!$sender instanceof Player){
			$sender->sendMessage(RustBridge::PREFIX . "§cOnly players can use /$commandLabel.");
			return;
		}
		$b = $this->bridge;
		// The module can be switched off while this server still runs the RustBridge variant.
		if(!$b->moduleOn("hub_command_module")){
			$sender->sendMessage(RustBridge::PREFIX . "§c/$commandLabel is turned off.");
			return;
		}
		if(($b->templates[$b->getTemplateName()]["lobby"] ?? false) === true){
			$sender->sendMessage(RustBridge::PREFIX . "§7You are already on a lobby.");
			return;
		}
		$lobby = $b->lobbyServer();
		if($lobby === null){
			$sender->sendMessage(RustBridge::PREFIX . "§cNo lobby server is available right now.");
			return;
		}
		$sender->sendMessage(RustBridge::PREFIX . "§7Connecting to §e{$lobby}§7...");
		$b->transfer($sender->getName(), $lobby);
	}
}
