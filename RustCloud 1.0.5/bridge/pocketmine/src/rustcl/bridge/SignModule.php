<?php

declare(strict_types=1);

namespace rustcl\bridge;

use pocketmine\block\BaseSign;
use pocketmine\block\BlockTypeIds;
use pocketmine\block\RuntimeBlockStateRegistry;
use pocketmine\block\utils\SignText;
use pocketmine\event\block\BlockBreakEvent;
use pocketmine\event\block\SignChangeEvent;
use pocketmine\event\Listener;
use pocketmine\event\player\PlayerInteractEvent;
use pocketmine\event\player\PlayerQuitEvent;
use pocketmine\utils\Config;
use pocketmine\utils\TextFormat;
use pocketmine\world\Position;

/**
 * [RustCloud] signs: first line "[RustCloud]", second line a template. Each sign shows a free server of that
 * template and sends players there on click. The cloud stores the signs (servers run in tmp/), keyed by the
 * template of the server they stand on, so every server of that template shows them.
 */
final class SignModule implements Listener{
	private const STATES = ["online", "full", "maintenance", "searching"];

	/** @var array<string, array<string, mixed>> "world:x:y:z" => {template, world, x, y, z, target} */
	private array $signs = [];
	/** @var array<string, string> "world:x:y:z" => server the sign points at right now */
	private array $assigned = [];
	/** @var array<string, float> */
	private array $lastClick = [];
	/** @var array<string, list<list<string>>> state => frames */
	private array $layout = [];
	private int $ticks;
	private bool $glowing;
	private int $frame = 0;

	public function __construct(private RustBridge $bridge, string $folder){
		if(!is_dir($folder) && !mkdir($folder, 0777, true) && !is_dir($folder)){
			throw new \RuntimeException("Could not create $folder");
		}
		$file = $folder . "config.yml";
		if(!is_file($file)){
			copy($bridge->getResourcePath("config.yml"), $file);
		}
		$config = new Config($file, Config::YAML);
		$this->ticks = max(5, (int) $config->getNested("sign.update-ticks", 20));
		$this->glowing = (bool) $config->getNested("sign.glowing", true);
		foreach(self::STATES as $state){
			$frames = [];
			foreach((array) $config->getNested("sign.layout.$state", []) as $frame){
				$frames[] = array_map(fn($line) => (string) $line, array_slice(array_values((array) $frame), 0, 4));
			}
			$this->layout[$state] = count($frames) > 0 ? $frames : [["[RustCloud]", "{template}", "{server}", $state]];
		}
	}

	public function updateTicks() : int{
		return $this->ticks;
	}

	/** @param list<array<string, mixed>> $signs every sign in the cloud; only this server's template's are kept */
	public function load(array $signs) : void{
		$this->signs = [];
		foreach($signs as $sign){
			if(($sign["template"] ?? null) === $this->bridge->getTemplateName()){
				$this->signs[self::key((string) $sign["world"], (int) $sign["x"], (int) $sign["y"], (int) $sign["z"])] = $sign;
			}
		}
	}

	/** Picks a server for every sign and redraws the ones whose text changed. */
	public function update() : void{
		$this->frame++;
		$b = $this->bridge;
		$worlds = $b->getServer()->getWorldManager();
		$taken = [];
		$this->assigned = [];
		foreach($this->signs as $key => $sign){
			$world = $worlds->getWorldByName((string) $sign["world"]);
			[$x, $y, $z] = [(int) $sign["x"], (int) $sign["y"], (int) $sign["z"]];
			if($world === null || !$world->isChunkLoaded($x >> 4, $z >> 4)){
				continue;
			}
			$block = $world->getBlockAt($x, $y, $z);
			if(!$block instanceof BaseSign){
				// This world copy has no sign there (another server of the template, or a restart without
				// /cloud save). Put it back if the spot is empty; never drop it from the cloud from here.
				$restored = isset($sign["state"]) && $block->getTypeId() === BlockTypeIds::AIR ? RuntimeBlockStateRegistry::getInstance()->fromStateId((int) $sign["state"]) : null;
				if(!$restored instanceof BaseSign){
					continue;
				}
				$block = $restored;
			}
			$target = (string) $sign["target"];
			$template = $b->templates[$target] ?? null;
			$server = null;
			if($template !== null && ($template["maintenance"] ?? false) !== true){
				$candidates = $b->onlineServers($target, true);
				// Free servers first, then full ones; each sign gets its own server while there are enough.
				usort($candidates, fn(string $a, string $c) => (($b->servers[$a]["serverStatus"] ?? "") === "FULL") <=> (($b->servers[$c]["serverStatus"] ?? "") === "FULL"));
				foreach($candidates as $candidate){
					if($candidate !== $b->getServerName() && !isset($taken[$candidate])){
						$server = $candidate;
						break;
					}
				}
			}
			$status = $server !== null ? (string) ($b->servers[$server]["serverStatus"] ?? "") : "";
			$state = match(true){
				$template !== null && ($template["maintenance"] ?? false) === true => "maintenance",
				$server === null => "searching",
				$status === "FULL" => "full",
				default => "online",
			};
			if($server !== null){
				$taken[$server] = true;
				$this->assigned[$key] = $server;
			}
			$frames = $this->layout[$state];
			$vars = [
				"{server}" => $server ?? "-", "{template}" => $target, "{status}" => $status !== "" ? $status : "OFFLINE",
				"{players}" => $server !== null ? (string) $b->playerCount($server) : "0",
				"{max}" => (string) ($server !== null ? ($b->servers[$server]["maxPlayers"] ?? "?") : ($template["maxPlayerCount"] ?? "?")),
			];
			$text = new SignText(array_map(fn(string $line) => strtr($line, $vars), $frames[$this->frame % count($frames)]), null, $this->glowing);
			$current = $block->getFaceText(true);
			if($block->getPosition()->isValid() && $current->getLines() === $text->getLines() && $current->isGlowing() === $this->glowing && $block->isWaxed()){
				continue;
			}
			// Both faces, so a standing sign reads the same from behind.
			// No block update: a restored sign must not pop off before its support exists in this world copy.
			$world->setBlockAt($x, $y, $z, $block->setFaceText(true, $text)->setFaceText(false, $text)->setWaxed(true), false);
		}
	}

	/** @priority HIGH */
	public function onSignChange(SignChangeEvent $event) : void{
		$lines = $event->getNewText()->getLines();
		if(strcasecmp(trim(TextFormat::clean($lines[0] ?? "")), "[RustCloud]") !== 0){
			return;
		}
		$player = $event->getPlayer();
		$fail = function(string $why) use ($event, $player) : void{
			$event->cancel();
			$player->sendMessage(RustBridge::PREFIX . $why);
		};
		if(!$player->hasPermission("rustbridge.sign")){
			$fail("§cYou can't create cloud signs.");
			return;
		}
		$target = trim(TextFormat::clean($lines[1] ?? ""));
		if(!isset($this->bridge->templates[$target])){
			$fail("§cThe template §e{$target}§c doesn't exist.");
			return;
		}
		$pos = $event->getSign()->getPosition();
		$sign = [
			"template" => $this->bridge->getTemplateName(), "world" => $pos->getWorld()->getFolderName(),
			"x" => $pos->getFloorX(), "y" => $pos->getFloorY(), "z" => $pos->getFloorZ(), "target" => $target,
			// Wood, wall/standing and facing, so servers whose world lacks the sign can place the same one.
			"state" => $event->getSign()->getStateId(),
		];
		$this->signs[self::keyOf($pos)] = $sign;
		$this->bridge->send("SignAddPacket", [$sign]);
		$player->sendMessage(RustBridge::PREFIX . "§aCreated a sign for §e{$target}§a.");
	}

	/** @priority HIGH */
	public function onBreak(BlockBreakEvent $event) : void{
		$key = self::keyOf($event->getBlock()->getPosition());
		if(!isset($this->signs[$key])){
			return;
		}
		$player = $event->getPlayer();
		if(!$player->hasPermission("rustbridge.sign")){
			$event->cancel();
			return;
		}
		$this->bridge->send("SignRemovePacket", [$this->signs[$key]]);
		unset($this->signs[$key], $this->assigned[$key]);
		$player->sendMessage(RustBridge::PREFIX . "§7Removed the cloud sign.");
	}

	/** @priority HIGH */
	public function onInteract(PlayerInteractEvent $event) : void{
		$key = self::keyOf($event->getBlock()->getPosition());
		if(!isset($this->signs[$key])){
			return;
		}
		$player = $event->getPlayer();
		// Players join with either click; staff keep left click for breaking the sign.
		if($event->getAction() === PlayerInteractEvent::LEFT_CLICK_BLOCK && $player->hasPermission("rustbridge.sign")){
			return;
		}
		$event->cancel();
		$now = microtime(true);
		if($now - ($this->lastClick[$player->getName()] ?? 0) < 1){
			return;
		}
		$this->lastClick[$player->getName()] = $now;
		$server = $this->assigned[$key] ?? null;
		if($server === null){
			$player->sendMessage(RustBridge::PREFIX . "§cNo server of §e" . $this->signs[$key]["target"] . "§c is free right now.");
			return;
		}
		$player->sendMessage(RustBridge::PREFIX . "§7Connecting to §e{$server}§7...");
		$this->bridge->transfer($player->getName(), $server);
	}

	public function onQuit(PlayerQuitEvent $event) : void{
		unset($this->lastClick[$event->getPlayer()->getName()]);
	}

	private static function keyOf(Position $pos) : string{
		return self::key($pos->getWorld()->getFolderName(), $pos->getFloorX(), $pos->getFloorY(), $pos->getFloorZ());
	}

	private static function key(string $world, int $x, int $y, int $z) : string{
		return "$world:$x:$y:$z";
	}
}
