<?php

declare(strict_types=1);

namespace rustcl\bridge\api\event;

use pocketmine\event\Event;

/** A server's status changed, e.g. ONLINE to FULL or IN_GAME. Fired by RustBridge from cloud packets, not cancellable. */
final class CloudServerStatusChangeEvent extends Event{
	public function __construct(
		private string $server,
		private string $oldStatus,
		private string $newStatus
	){}

	public function getServer() : string{
		return $this->server;
	}

	public function getOldStatus() : string{
		return $this->oldStatus;
	}

	public function getNewStatus() : string{
		return $this->newStatus;
	}
}
