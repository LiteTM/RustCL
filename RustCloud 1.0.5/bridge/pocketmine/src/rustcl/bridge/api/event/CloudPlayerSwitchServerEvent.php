<?php

declare(strict_types=1);

namespace rustcl\bridge\api\event;

use pocketmine\event\Event;

/** A player moved from one server to another. Fired by RustBridge from cloud packets, not cancellable. */
final class CloudPlayerSwitchServerEvent extends Event{
	public function __construct(
		private string $player,
		private ?string $from,
		private string $to
	){}

	public function getPlayer() : string{
		return $this->player;
	}

	public function getFrom() : ?string{
		return $this->from;
	}

	public function getTo() : string{
		return $this->to;
	}
}
