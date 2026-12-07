<?php

declare(strict_types=1);

namespace rustcl\bridge\api\event;

use pocketmine\event\Event;

/** A cross-server message (RustCloudAPI::publish) reached this server. Fired by RustBridge from cloud packets, not cancellable. */
final class CloudMessageEvent extends Event{
	public function __construct(
		private string $channel,
		private string $fromServer,
		private array $data
	){}

	public function getChannel() : string{
		return $this->channel;
	}

	public function getFromServer() : string{
		return $this->fromServer;
	}

	/** @return array<mixed> */
	public function getData() : array{
		return $this->data;
	}
}
