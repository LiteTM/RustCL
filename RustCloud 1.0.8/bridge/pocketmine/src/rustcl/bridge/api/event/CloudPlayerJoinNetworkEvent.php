<?php

declare(strict_types=1);

namespace rustcl\bridge\api\event;

use pocketmine\event\Event;

/** A player joined the network (any server or proxy). Fired by RustBridge from cloud packets, not cancellable. */
final class CloudPlayerJoinNetworkEvent extends Event{
	public function __construct(
		private string $player,
		private ?string $server
	){}

	public function getPlayer() : string{
		return $this->player;
	}

	public function getServer() : ?string{
		return $this->server;
	}
}
