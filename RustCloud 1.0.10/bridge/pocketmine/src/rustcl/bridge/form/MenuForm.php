<?php

declare(strict_types=1);

namespace rustcl\bridge\form;

use pocketmine\form\Form;
use pocketmine\form\FormValidationException;
use pocketmine\player\Player;

/** A list of buttons. Each button runs its own closure. */
final class MenuForm implements Form{
	/** @var list<array{string, \Closure(Player) : void}> */
	private array $buttons = [];

	public function __construct(private string $title, private string $text = ""){}

	/** @param \Closure(Player) : void $then */
	public function button(string $label, \Closure $then) : self{
		$this->buttons[] = [$label, $then];
		return $this;
	}

	public function jsonSerialize() : array{
		return [
			"type" => "form",
			"title" => $this->title,
			"content" => $this->text,
			"buttons" => array_map(fn(array $b) => ["text" => $b[0]], $this->buttons),
		];
	}

	public function handleResponse(Player $player, $data) : void{
		if($data === null){
			return;
		}
		if(!is_int($data) || !isset($this->buttons[$data])){
			throw new FormValidationException("Unknown button " . var_export($data, true));
		}
		($this->buttons[$data][1])($player);
	}
}
