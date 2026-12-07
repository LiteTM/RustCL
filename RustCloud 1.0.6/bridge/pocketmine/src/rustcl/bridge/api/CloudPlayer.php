<?php

declare(strict_types=1);

namespace rustcl\bridge\api;

/** A player somewhere on the network. */
final readonly class CloudPlayer{
	public function __construct(
		public string $name,
		public string $xuid,
		/** the server they play on, null while only on a proxy */
		public ?string $server,
		/** their proxy, null when they joined a server directly */
		public ?string $proxy,
	){}

	/** @param array<string, mixed> $p */
	public static function from(array $p) : self{
		$server = $p["currentServer"] ?? null;
		$proxy = $p["currentProxy"] ?? null;
		return new self((string) ($p["name"] ?? ""), (string) ($p["xboxUserId"] ?? ""), $server === null ? null : (string) $server, $proxy === null ? null : (string) $proxy);
	}
}
