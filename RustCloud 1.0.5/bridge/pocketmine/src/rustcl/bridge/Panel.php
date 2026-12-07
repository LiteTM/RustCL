<?php

declare(strict_types=1);

namespace rustcl\bridge;

use pocketmine\player\Player;
use rustcl\bridge\form\CustomForm;
use rustcl\bridge\form\MenuForm;
use rustcl\bridge\form\ModalForm;

/** The /cloud forms: servers, templates, players, modules, this server and a message to the cloud console. */
final class Panel{
	private const PAGE = 8;
	private const STATUSES = ["All", "ONLINE", "FULL", "IN_GAME", "STARTING", "STOPPING"];

	/** @var array<string, array<string, array{string, string}>> player => list => [name filter, dropdown filter] */
	private array $filters = [];

	public function __construct(private RustBridge $bridge){}

	public function open(Player $player) : void{
		$b = $this->bridge;
		$form = new MenuForm("RustCL", "§7This server: §e" . $b->getServerName() . "\n§7Servers: §e" . count($b->servers) . " §8| §7Players: §e" . count($b->players));
		$form->button("Servers", fn(Player $p) => $this->servers($p, 0))
			->button("Templates", fn(Player $p) => $this->templates($p, 0))
			->button("Players", fn(Player $p) => $this->players($p, 0))
			->button("Modules", fn(Player $p) => $this->modules($p))
			->button("This server", fn(Player $p) => $this->server($p, $b->getServerName()))
			->button("Message the cloud console", fn(Player $p) => $this->consoleMessage($p));
		$player->sendForm($form);
	}

	/** @param \Closure(string) : void $reply */
	public function start(string $template, int $count, \Closure $reply) : void{
		$this->bridge->request("ServerStartRequestPacket", [$template, $count], fn(array $f) => $reply(match($f[0] ?? ""){
			"NONE" => "§aStarting $count server(s) of §e{$template}§a.",
			"TEMPLATE_EXISTENCE" => "§cThe template §e{$template}§c doesn't exist.",
			"MAX_SERVERS" => "§cThe template §e{$template}§c already runs its maximum number of servers.",
			default => "§cCould not start servers: " . ($f[0] ?? "?"),
		}));
	}

	/** @param \Closure(string) : void $reply */
	public function stop(string $target, bool $force, \Closure $reply) : void{
		$this->bridge->request("ServerStopRequestPacket", [$target, $force], fn(array $f) => $reply(($f[0] ?? "") === "NONE"
			? ($force ? "§aForce-stopping §e{$target}§a." : "§aStopping §e{$target}§a.")
			: "§cNo server, template or group matches §e{$target}§c."));
	}

	/** @param \Closure(string) : void $reply */
	public function save(string $server, \Closure $reply) : void{
		$this->bridge->request("ServerSaveRequestPacket", [$server], fn(array $f) => $reply(match($f[0] ?? ""){
			"NONE" => "§aSaved §e{$server}§a into its template.",
			"SERVER_EXISTENCE" => "§cThe server §e{$server}§c doesn't exist.",
			default => "§cSaving §e{$server}§c timed out.",
		}));
	}

	public function servers(Player $player, int $page) : void{
		$b = $this->bridge;
		$entries = [];
		foreach($b->servers as $name => $s){
			$status = (string) ($s["serverStatus"] ?? "?");
			$entries[(string) $name] = ["§l{$name}§r\n§8$status §7" . $b->playerCount((string) $name) . "/" . ($s["maxPlayers"] ?? "?"), [$status]];
		}
		$this->paged($player, "servers", "Servers", $entries, $page, self::STATUSES,
			fn(Player $p, string $server) => $this->server($p, $server), fn(Player $p, int $page) => $this->servers($p, $page));
	}

	public function server(Player $player, string $name) : void{
		$b = $this->bridge;
		$s = $b->servers[$name] ?? null;
		if($s === null){
			$this->reply($player, "§cThe server §e{$name}§c is gone.");
			return;
		}
		$mb = fn($bytes) : string => is_numeric($bytes) && $bytes >= 0 ? round($bytes / 1048576) . " MB" : "?";
		$stat = fn($v) : string => is_numeric($v) && $v >= 0 ? (string) round((float) $v, 1) : "?";
		$text = "§7Template: §e" . ($s["template"] ?? "?")
			. "\n§7Status: §e" . ($s["serverStatus"] ?? "?")
			. "\n§7Port: §e" . ($s["port"] ?? "?")
			. "\n§7Players: §e" . $b->playerCount($name) . "/" . ($s["maxPlayers"] ?? "?")
			. "\n§7TPS: §e" . $stat($s["tps"] ?? -1) . " §8(avg " . $stat($s["avgTps"] ?? -1) . ")"
			. "\n§7Memory: §e" . $mb($s["memoryUsage"] ?? -1) . " §8/ " . $mb($s["memoryLimit"] ?? -1)
			. "\n§7CPU: §e" . $stat($s["cpuUsage"] ?? -1) . "%";
		$form = new MenuForm($name, $text);
		if($name !== $b->getServerName()){
			$form->button("Join this server", fn(Player $p) => $this->move($p, $p->getName(), $name));
		}
		$form->button("Save", fn(Player $p) => $this->save($name, $this->replier($p)))
			->button("Stop", fn(Player $p) => $p->sendForm(new ModalForm("Stop $name", "Stop §e{$name}§r? Its players are kicked.", fn(Player $p) => $this->stop($name, false, $this->replier($p)))))
			->button("Force stop", fn(Player $p) => $p->sendForm(new ModalForm("Force stop $name", "Kill §e{$name}§r right away? Unsaved progress is lost.", fn(Player $p) => $this->stop($name, true, $this->replier($p)))))
			->button("Back", fn(Player $p) => $this->servers($p, 0));
		$player->sendForm($form);
	}

	public function templates(Player $player, int $page) : void{
		$b = $this->bridge;
		$entries = [];
		foreach($b->templates as $name => $t){
			$type = (string) ($t["templateType"] ?? "server");
			$tags = [$type];
			if(($t["lobby"] ?? false) === true){
				$tags[] = "lobby";
			}
			if(($t["maintenance"] ?? false) === true){
				$tags[] = "maintenance";
			}
			$running = count(array_filter($b->servers, fn(array $s) => ($s["template"] ?? "") === $name));
			$entries[(string) $name] = ["§l{$name}§r\n§8" . implode(", ", $tags) . " §7$running/" . ($t["maxServerCount"] ?? "?"), $tags];
		}
		$this->paged($player, "templates", "Templates", $entries, $page, ["All", "server", "proxy", "lobby", "maintenance"],
			fn(Player $p, string $template) => $this->template($p, $template), fn(Player $p, int $page) => $this->templates($p, $page));
	}

	public function template(Player $player, string $name) : void{
		$b = $this->bridge;
		$t = $b->templates[$name] ?? null;
		if($t === null){
			$this->reply($player, "§cThe template §e{$name}§c is gone.");
			return;
		}
		$yes = fn(string $key) : string => ($t[$key] ?? false) === true ? "§ayes" : "§cno";
		$running = count(array_filter($b->servers, fn(array $s) => ($s["template"] ?? "") === $name));
		$text = "§7Type: §e" . ($t["templateType"] ?? "server")
			. "\n§7Lobby: " . $yes("lobby") . "\n§7Maintenance: " . $yes("maintenance") . "\n§7Static: " . $yes("static")
			. "\n§7Servers: §e$running §8(min " . ($t["minServerCount"] ?? "?") . ", max " . ($t["maxServerCount"] ?? "?") . ")"
			. "\n§7Max players: §e" . ($t["maxPlayerCount"] ?? "?");
		$form = new MenuForm($name, $text);
		$form->button("Start servers", fn(Player $p) => $p->sendForm((new CustomForm("Start $name", function(Player $p, array $a) use ($name) : void{
			$this->start($name, max(1, (int) $a[0]), $this->replier($p));
		}))->input("How many servers?", "1")))
			->button("Its servers", function(Player $p) use ($name) : void{
				$this->filters[$p->getName()]["servers"] = [$name, "All"];
				$this->servers($p, 0);
			})
			->button("Stop all servers", fn(Player $p) => $p->sendForm(new ModalForm("Stop $name", "Stop every server of §e{$name}§r?", fn(Player $p) => $this->stop($name, false, $this->replier($p)))))
			->button("Back", fn(Player $p) => $this->templates($p, 0));
		$player->sendForm($form);
	}

	public function players(Player $player, int $page) : void{
		$b = $this->bridge;
		$entries = [];
		foreach($b->players as $name => $p){
			$at = (string) ($p["currentServer"] ?? $p["currentProxy"] ?? "?");
			$entries[(string) $name] = ["§l{$name}§r\n§8$at", [$at]];
		}
		$servers = array_keys($b->servers);
		sort($servers);
		$this->paged($player, "players", "Players", $entries, $page, ["All", ...$servers],
			fn(Player $p, string $name) => $this->player($p, $name), fn(Player $p, int $page) => $this->players($p, $page));
	}

	public function player(Player $player, string $name) : void{
		$b = $this->bridge;
		$info = $b->players[$name] ?? null;
		if($info === null){
			$this->reply($player, "§c$name is no longer online.");
			return;
		}
		$at = $info["currentServer"] ?? null;
		$text = "§7Server: §e" . ($at ?? "?") . "\n§7Proxy: §e" . ($info["currentProxy"] ?? "none")
			. "\n§7Address: §e" . ($info["address"] ?? "?") . "\n§7XUID: §e" . (($info["xboxUserId"] ?? "") !== "" ? $info["xboxUserId"] : "none");
		$form = new MenuForm($name, $text);
		if($name !== $player->getName() && $at !== null && $at !== $b->getServerName()){
			$form->button("Join their server", fn(Player $p) => $this->move($p, $p->getName(), (string) $at));
			$form->button("Bring them here", fn(Player $p) => $this->move($p, $name, $b->getServerName()));
		}
		$form->button("Transfer to a server...", fn(Player $p) => $this->transferForm($p, $name))
			->button("Send a message...", fn(Player $p) => $p->sendForm((new CustomForm("Message $name", function(Player $p, array $a) use ($name) : void{
				if(trim((string) $a[1]) === ""){
					return;
				}
				$this->bridge->send("PlayerTextPacket", [$name, (string) $a[1], (string) $a[0]]);
				$this->reply($p, "§aSent to §e{$name}§a.");
			}))->dropdown("Type", RustBridge::TEXT_TYPES)->input("Text")))
			->button("Kick...", fn(Player $p) => $p->sendForm((new CustomForm("Kick $name", function(Player $p, array $a) use ($name) : void{
				$this->bridge->send("PlayerKickPacket", [$name, trim((string) $a[0]), ""]);
				$this->reply($p, "§aKicked §e{$name}§a.");
			}))->input("Reason", "", "Kicked by staff")))
			->button("Back", fn(Player $p) => $this->players($p, 0));
		$player->sendForm($form);
	}

	public function modules(Player $player) : void{
		$modules = $this->bridge->modules;
		ksort($modules);
		$names = array_keys($modules);
		$form = new CustomForm("Modules", function(Player $p, array $a) use ($names, $modules) : void{
			foreach($names as $i => $module){
				if($a[$i] !== $modules[$module]){
					$this->bridge->send("ModuleUpdatePacket", [$module, $a[$i], $p->getName()]);
					$this->reply($p, "§7$module is now " . ($a[$i] ? "§aon" : "§coff") . "§7.");
				}
			}
		});
		foreach($modules as $module => $on){
			$form->toggle(ucfirst(str_replace(["_module", "_"], ["", " "], $module)), $on);
		}
		$player->sendForm($form);
	}

	public function consoleMessage(Player $player) : void{
		$player->sendForm((new CustomForm("Message the cloud console", function(Player $p, array $a) : void{
			$message = trim((string) $a[0]);
			if($message !== ""){
				$this->bridge->send("CloudConsoleMessagePacket", [$p->getName(), $message]);
				$this->reply($p, "§aSent to the cloud console.");
			}
		}))->input("Message", "", "Shown in the RustCL console"));
	}

	private function transferForm(Player $player, string $name) : void{
		$b = $this->bridge;
		$targets = [];
		foreach($b->servers as $server => $s){
			$proxy = ($b->templates[$s["template"] ?? ""]["templateType"] ?? "server") === "proxy";
			if(!$proxy && $server !== ($b->players[$name]["currentServer"] ?? null) && in_array($s["serverStatus"] ?? "", ["ONLINE", "FULL", "IN_GAME"], true)){
				$targets[] = (string) $server;
			}
		}
		sort($targets);
		if(count($targets) === 0){
			$this->reply($player, "§cThere is no other server to move §e{$name}§c to.");
			return;
		}
		$player->sendForm((new CustomForm("Transfer $name", fn(Player $p, array $a) => $this->move($p, $name, (string) $a[0])))
			->dropdown("Server", $targets));
	}

	private function move(Player $staff, string $player, string $server) : void{
		$this->reply($staff, $this->bridge->transfer($player, $server)
			? "§7Moving §e{$player}§7 to §e{$server}§7..."
			: "§cCould not move §e{$player}§c to §e{$server}§c.");
	}

	/**
	 * A filterable list split into pages.
	 * @param array<string, array{string, list<string>}> $entries id => [button text, tags the dropdown filter matches]
	 * @param list<string>                              $tags    dropdown options, "All" first
	 * @param \Closure(Player, string) : void           $pick
	 * @param \Closure(Player, int) : void              $reopen
	 */
	private function paged(Player $player, string $key, string $title, array $entries, int $page, array $tags, \Closure $pick, \Closure $reopen) : void{
		[$text, $tag] = $this->filters[$player->getName()][$key] ?? ["", "All"];
		ksort($entries);
		$shown = array_filter($entries, fn(array $e, int|string $id) => ($text === "" || stripos((string) $id, $text) !== false) && ($tag === "All" || in_array($tag, $e[1], true)), ARRAY_FILTER_USE_BOTH);
		$pages = max(1, (int) ceil(count($shown) / self::PAGE));
		$page = max(0, min($page, $pages - 1));
		$filtered = $text !== "" || $tag !== "All" ? "§7Filter: §e" . ($text !== "" ? "\"$text\" " : "") . ($tag !== "All" ? $tag : "") . "\n" : "";
		$form = new MenuForm("$title (" . count($shown) . ")", $filtered . "§7Page §e" . ($page + 1) . "§7/§e$pages");
		$form->button("§9Filter...", fn(Player $p) => $this->filterForm($p, $key, $tags, fn(Player $p) => $reopen($p, 0)));
		if($filtered !== ""){
			$form->button("§9Clear filter", function(Player $p) use ($key, $reopen) : void{
				unset($this->filters[$p->getName()][$key]);
				$reopen($p, 0);
			});
		}
		foreach(array_slice($shown, $page * self::PAGE, self::PAGE, true) as $id => $e){
			$form->button($e[0], fn(Player $p) => $pick($p, (string) $id));
		}
		if($page > 0){
			$form->button("« Previous page", fn(Player $p) => $reopen($p, $page - 1));
		}
		if($page < $pages - 1){
			$form->button("Next page »", fn(Player $p) => $reopen($p, $page + 1));
		}
		$form->button("Back", fn(Player $p) => $this->open($p));
		$player->sendForm($form);
	}

	/**
	 * @param list<string>          $tags
	 * @param \Closure(Player) : void $then
	 */
	private function filterForm(Player $player, string $key, array $tags, \Closure $then) : void{
		[$text, $tag] = $this->filters[$player->getName()][$key] ?? ["", "All"];
		$form = new CustomForm("Filter", function(Player $p, array $a) use ($key, $then) : void{
			$this->filters[$p->getName()][$key] = [trim((string) $a[0]), (string) ($a[1] ?? "All")];
			$then($p);
		});
		$form->input("Name contains", $text, "Leave empty for all");
		if(count($tags) > 1){
			$form->dropdown("Show", $tags, max(0, (int) array_search($tag, $tags, true)));
		}
		$player->sendForm($form);
	}

	/** @return \Closure(string) : void */
	private function replier(Player $player) : \Closure{
		return fn(string $message) => $this->reply($player, $message);
	}

	private function reply(Player $player, string $message) : void{
		if($player->isConnected()){
			$player->sendMessage(RustBridge::PREFIX . $message);
		}
	}
}
