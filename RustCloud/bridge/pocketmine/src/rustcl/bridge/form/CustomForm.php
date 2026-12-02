<?php

declare(strict_types=1);

namespace rustcl\bridge\form;

use pocketmine\form\Form;
use pocketmine\form\FormValidationException;
use pocketmine\player\Player;

/**
 * Inputs, dropdowns and toggles. The closure gets the answers in the order the elements were added:
 * a string for an input, the chosen option's text for a dropdown, a bool for a toggle.
 */
final class CustomForm implements Form{
	/** @var list<array<string, mixed>> */
	private array $elements = [];

	/** @param \Closure(Player, list<mixed>) : void $then */
	public function __construct(private string $title, private \Closure $then){}

	public function label(string $text) : self{
		$this->elements[] = ["type" => "label", "text" => $text];
		return $this;
	}

	public function input(string $label, string $default = "", string $placeholder = "") : self{
		$this->elements[] = ["type" => "input", "text" => $label, "default" => $default, "placeholder" => $placeholder];
		return $this;
	}

	/** @param list<string> $options */
	public function dropdown(string $label, array $options, int $default = 0) : self{
		$this->elements[] = ["type" => "dropdown", "text" => $label, "options" => array_values($options), "default" => $default];
		return $this;
	}

	public function toggle(string $label, bool $default = false) : self{
		$this->elements[] = ["type" => "toggle", "text" => $label, "default" => $default];
		return $this;
	}

	public function jsonSerialize() : array{
		return ["type" => "custom_form", "title" => $this->title, "content" => $this->elements];
	}

	public function handleResponse(Player $player, $data) : void{
		if($data === null){
			return;
		}
		if(!is_array($data) || count($data) !== count($this->elements)){
			throw new FormValidationException("Expected " . count($this->elements) . " answers");
		}
		$answers = [];
		foreach(array_values($data) as $i => $value){
			$element = $this->elements[$i];
			$answers[] = match($element["type"]){
				"label" => null,
				"input" => is_string($value) ? $value : throw new FormValidationException("Input $i must be text"),
				"toggle" => is_bool($value) ? $value : throw new FormValidationException("Toggle $i must be a bool"),
				"dropdown" => is_int($value) && isset($element["options"][$value]) ? $element["options"][$value] : throw new FormValidationException("Bad option for dropdown $i"),
				default => $value,
			};
		}
		($this->then)($player, $answers);
	}
}
