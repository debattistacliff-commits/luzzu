#!/bin/sh
# Removes Luzzu. Your settings stay in ~/.config/Luzzu unless you delete that folder.
set -eu
data=${XDG_DATA_HOME:-$HOME/.local/share}
dest=${LUZZU_INSTALL_DIR:-$data/luzzu}

if [ ! -f "$dest/luzzu" ]; then
    echo "Luzzu is not installed in $dest."
    exit 1
fi
printf "Remove Luzzu from %s? [y/N] " "$dest"
read -r answer || answer=n
case $answer in
    [yY]*) ;;
    *) echo "Nothing was removed."; exit 0 ;;
esac
if [ "$(readlink "$HOME/.local/bin/luzzu" 2>/dev/null || true)" = "$dest/luzzu" ]; then
    rm -f "$HOME/.local/bin/luzzu"
fi
rm -f "$data/applications/luzzu.desktop" "$data/icons/hicolor/128x128/apps/luzzu.png"
# Only what the installer put there (and Luzzu's own copies of new-tab pictures).
rm -rf "$dest/resources"
rm -f "$dest/luzzu" "$dest/README.md" "$dest/LICENSE" "$dest/uninstall.sh"
rmdir "$dest" 2>/dev/null || echo "Some other files are still in $dest."
echo "Luzzu is removed. Your settings are still in ${XDG_CONFIG_HOME:-$HOME/.config}/Luzzu."
