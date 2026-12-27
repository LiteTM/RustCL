<?php

declare(strict_types=1);

namespace rustcl\bridge\api;

/** A template of the cloud. */
final readonly class CloudTemplate{
	public function __construct(
		public string $name,
		/** "server" or "proxy" */
		public string $type,
		public bool $static,
		public bool $lobby,
		public int $minServers,
		public int $maxServers,
		public int $maxPlayers,
		public bool $maintenance,
		/** players on all servers of this template */
		public int $playerCount,
	){}

	/** @param array<string, mixed> $t */
	public static function from(array $t, int $players) : self{
		return new self(
			(string) ($t["name"] ?? ""), strtolower((string) ($t["templateType"] ?? "server")), ($t["static"] ?? false) === true, ($t["lobby"] ?? false) === true,
			(int) ($t["minServerCount"] ?? 0), (int) ($t["maxServerCount"] ?? 0), (int) ($t["maxPlayerCount"] ?? 0), ($t["maintenance"] ?? false) === true, $players
		);
	}
}
