#!/bin/sh
# Builds dist/Luzzu-linux-x86_64.tar.gz: luzzu, resources and install.sh.
# Run from the luzzu folder after "cargo build --release".
# Build on an old system (Ubuntu 22.04) so it also runs on older and newer ones.
set -eu
cd "$(dirname "$0")/.."
target=${CARGO_TARGET_DIR:-target}
dist=${LUZZU_DIST:-dist}
out=$dist/Luzzu
rm -rf "$out"
mkdir -p "$out"
cp "$target/release/servoshell" "$out/luzzu"
strip "$out/luzzu"
cp -R resources "$out/"
# Leave out the files each computer makes for itself.
rm -f "$out/resources/mod.rs" "$out/resources/resource_protocol/theme.css" \
    "$out/resources/resource_protocol/theme.js" "$out"/resources/resource_protocol/wallpaper_mine_*
cp install.sh uninstall.sh README.md LICENSE "$out/"
cp luzzu_round_128.png "$out/luzzu.png"
chmod 755 "$out/luzzu" "$out/install.sh" "$out/uninstall.sh"
tar -C "$dist" --owner=0 --group=0 -czf "$dist/Luzzu-linux-x86_64.tar.gz" Luzzu
ls -lh "$dist/Luzzu-linux-x86_64.tar.gz"
