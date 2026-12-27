<?php

declare(strict_types=1);

namespace rustcl\bridge\api;

/** A server or proxy of the cloud, as RustCL last reported it. */
final readonly class CloudServer{
	public function __construct(
		public string $name,
		public string $template,
		public int $port,
		/** PENDING, STARTING, ONLINE, FULL, IN_GAME, STOPPING or OFFLINE */
		public string $status,
		public int $players,
		public int $maxPlayers,
	){}

	/** @param array<string, mixed> $s */
	public static function from(array $s, int $players) : self{
		return new self((string) ($s["name"] ?? ""), (string) ($s["template"] ?? ""), (int) ($s["port"] ?? 0), (string) ($s["serverStatus"] ?? ""), $players, (int) ($s["maxPlayers"] ?? 0));
	}

	public function isOnline() : bool{
		return in_array($this->status, ["ONLINE", "FULL", "IN_GAME"], true);
	}
}
