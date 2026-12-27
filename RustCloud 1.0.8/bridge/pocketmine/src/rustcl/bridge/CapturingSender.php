<?php

declare(strict_types=1);

namespace rustcl\bridge;

use pocketmine\console\ConsoleCommandSender;
use pocketmine\lang\Translatable;
use pocketmine\utils\TextFormat;

/** Console sender that keeps command output so it can be sent back to RustCL. */
final class CapturingSender extends ConsoleCommandSender{
	/** @var list<string> */
	public array $lines = [];

	public function sendMessage(Translatable|string $message) : void{
		if($message instanceof Translatable){
			$message = $this->getLanguage()->translate($message);
		}
		foreach(explode("\n", trim($message)) as $line){
			$this->lines[] = TextFormat::clean($line);
		}
	}
}
