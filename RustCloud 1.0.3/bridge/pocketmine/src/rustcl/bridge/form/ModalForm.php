<?php

declare(strict_types=1);

namespace rustcl\bridge\form;

use pocketmine\form\Form;
use pocketmine\form\FormValidationException;
use pocketmine\player\Player;

/** A yes/no question. The closure only runs when the player picks yes. */
final class ModalForm implements Form{
	/** @param \Closure(Player) : void $onYes */
	public function __construct(private string $title, private string $text, private \Closure $onYes, private string $yes = "Yes", private string $no = "No"){}

	public function jsonSerialize() : array{
		return ["type" => "modal", "title" => $this->title, "content" => $this->text, "button1" => $this->yes, "button2" => $this->no];
	}

	public function handleResponse(Player $player, $data) : void{
		if(!is_bool($data) && $data !== null){
			throw new FormValidationException("Expected a bool");
		}
		if($data === true){
			($this->onYes)($player);
		}
	}
}
