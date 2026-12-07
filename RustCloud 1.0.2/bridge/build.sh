#!/usr/bin/env bash
# Builds the RustBridge plugins into RustCL 1.0.2/bundled/, where the RustCL binary embeds them.
# Needs PHP 8 and JDK 17. Usage: bridge/build.sh <Waterdog.jar> [php]
set -euo pipefail
cd "$(dirname "$0")"
WATERDOG=${1:?usage: bridge/build.sh <Waterdog.jar> [php]}
PHP=${2:-php}
OUT="../RustCL 1.0.2/bundled"
mkdir -p "$OUT"

rm -f "$OUT/RustBridge.phar"
"$PHP" -d phar.readonly=0 -r '
$p = new Phar($argv[2]);
$p->buildFromDirectory($argv[1]);
$p->setStub("<?php __HALT_COMPILER();");
' pocketmine "$OUT/RustBridge.phar"

CLASSES=$(mktemp -d)
javac -encoding UTF-8 --release 17 -cp "$WATERDOG" -d "$CLASSES" waterdog/src/rustcl/bridge/*.java
cp waterdog/plugin.yml "$CLASSES/"
jar --create --file "$OUT/RustBridge.jar" -C "$CLASSES" .
rm -rf "$CLASSES"
ls -l "$OUT"
