<?php

declare(strict_types=1);

namespace rustcl\bridge;

use pocketmine\command\Command;
use pocketmine\command\CommandSender;
use pocketmine\player\Player;

/** /cloudnotify: opt in or out of cloud notifications (server start/stop/crash, player join/leave/kick/switch). */
final class NotifyCommand extends Command{
	public function __construct(private RustBridge $bridge){
		parent::__construct("cloudnotify", "Toggle RustCL notifications", "/cloudnotify");
		$this->setPermission("rustbridge.notify");
	}

	public function execute(CommandSender $sender, string $commandLabel, array $args) : void{
		if(!$this->testPermission($sender)){
			return;
		}
		if(!$sender instanceof Player){
			$sender->sendMessage(RustBridge::PREFIX . "§cOnly players can receive notifications.");
			return;
		}
		$on = !in_array($sender->getName(), $this->bridge->notifyList(), true);
		$this->bridge->send("PlayerUpdateNotificationStatePacket", [$sender->getName(), $on]);
		$sender->sendMessage(RustBridge::PREFIX . ($on ? "§aYou will now receive cloud notifications." : "§cYou will no longer receive cloud notifications."));
	}
}
