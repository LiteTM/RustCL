#!/usr/bin/env bash
# Builds the RustBridge plugins into RustCL 1.0.5/bundled/, where the RustCL binary embeds them.
# Needs PHP 8 and JDK 17. Usage: bridge/build.sh <Waterdog.jar> [php]
set -euo pipefail
cd "$(dirname "$0")"
WATERDOG=${1:?usage: bridge/build.sh <Waterdog.jar> [php]}
PHP=${2:-php}
OUT="../RustCL 1.0.5/bundled"
mkdir -p "$OUT"

phar() {
  rm -f "$2"
  "$PHP" -d phar.readonly=0 -r '
$p = new Phar($argv[2]);
$p->buildFromDirectory($argv[1]);
$p->setStub("<?php __HALT_COMPILER();");
' "$1" "$2"
}
phar pocketmine "$OUT/RustBridge.phar"
# RustBridgeLBF: the same plugin under another name, which skips /hub and /lobby.
LBF=$(mktemp -d)
cp -r pocketmine/. "$LBF"
sed -i 's/^name: RustBridge$/name: RustBridgeLBF/' "$LBF/plugin.yml"
phar "$LBF" "$OUT/RustBridgeLBF.phar"
rm -rf "$LBF"

CLASSES=$(mktemp -d)
javac -encoding UTF-8 --release 17 -cp "$WATERDOG" -d "$CLASSES" waterdog/src/rustcl/bridge/*.java
cp waterdog/plugin.yml "$CLASSES/"
jar --create --file "$OUT/RustBridge.jar" -C "$CLASSES" .
rm -rf "$CLASSES"
ls -l "$OUT"
