<?php

declare(strict_types=1);

namespace rustcl\bridge\api\event;

use pocketmine\event\Event;

/** A server or proxy was added to the cloud (it is starting). Fired by RustBridge from cloud packets, not cancellable. */
final class CloudServerStartEvent extends Event{
	public function __construct(
		private string $server,
		private string $template
	){}

	public function getServer() : string{
		return $this->server;
	}

	public function getTemplate() : string{
		return $this->template;
	}
}
