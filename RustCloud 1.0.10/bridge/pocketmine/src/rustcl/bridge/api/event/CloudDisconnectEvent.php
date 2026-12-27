<?php

declare(strict_types=1);

namespace rustcl\bridge\api\event;

use pocketmine\event\Event;

/** The connection to RustCL ended; this server is about to shut down. Fired by RustBridge from cloud packets, not cancellable. */
final class CloudDisconnectEvent extends Event{
	public function __construct(
		private string $reason
	){}

	public function getReason() : string{
		return $this->reason;
	}
}
