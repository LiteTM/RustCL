<?php

declare(strict_types=1);

namespace rustcl\bridge;

/**
 * Non-blocking TCP link to RustCL, polled from the main thread every tick.
 * Frame: 4-byte big-endian length + JSON array [name, time, ...payload, authKey], zlib-compressed when enabled.
 */
final class Connection{
	/** @var resource */
	private $socket;
	private string $in = "";
	private string $out = "";

	public function __construct(string $address, int $port, private string $key, private bool $compress, private int $limit){
		$socket = @stream_socket_client("tcp://$address:$port", $errno, $error, 5);
		if($socket === false){
			throw new \RuntimeException("Could not connect to RustCL at $address:$port ($error)");
		}
		stream_set_blocking($socket, false);
		$this->socket = $socket;
	}

	/** @param list<mixed> $payload */
	public function send(string $name, array $payload) : void{
		$json = json_encode([$name, microtime(true), ...$payload, $this->key], JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_INVALID_UTF8_SUBSTITUTE);
		$body = $this->compress ? zlib_encode($json, ZLIB_ENCODING_DEFLATE, 3) : $json;
		$this->out .= pack("N", strlen($body)) . $body;
		$this->flush();
	}

	private function flush() : void{
		if($this->out === ""){
			return;
		}
		$written = @fwrite($this->socket, $this->out);
		if($written !== false && $written > 0){
			$this->out = substr($this->out, $written);
		}
	}

	/**
	 * @return list<array{string, list<mixed>}>|null packets received since the last call, null once the link is gone
	 */
	public function read() : ?array{
		$this->flush();
		while(($chunk = @fread($this->socket, 65536)) !== false && $chunk !== ""){
			$this->in .= $chunk;
		}
		if(feof($this->socket)){
			return null;
		}
		$packets = [];
		while(strlen($this->in) >= 4){
			$length = unpack("N", $this->in)[1];
			if($length > $this->limit){
				return null;
			}
			if(strlen($this->in) < 4 + $length){
				break;
			}
			$body = substr($this->in, 4, $length);
			$this->in = substr($this->in, 4 + $length);
			$json = $this->compress ? @zlib_decode($body) : $body;
			$data = $json === false ? null : json_decode($json, true);
			if(!is_array($data) || count($data) < 3 || array_pop($data) !== $this->key){
				continue;
			}
			$packets[] = [(string) $data[0], array_slice($data, 2)];
		}
		return $packets;
	}

	public function close() : void{
		@fclose($this->socket);
	}
}
