<?php

declare(strict_types=1);

namespace rustcl\bridge\api\event;

use pocketmine\event\Event;

/** A player left the network. Fired by RustBridge from cloud packets, not cancellable. */
final class CloudPlayerQuitNetworkEvent extends Event{
	public function __construct(
		private string $player,
		private ?string $lastServer
	){}

	public function getPlayer() : string{
		return $this->player;
	}

	public function getLastServer() : ?string{
		return $this->lastServer;
	}
}
