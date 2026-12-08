<?php

declare(strict_types=1);

namespace rustcl\bridge\api\event;

use pocketmine\event\Event;

/** RustCL verified this server; the cloud state is now available. Fired by RustBridge from cloud packets, not cancellable. */
final class CloudConnectEvent extends Event{
}
