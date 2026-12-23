#!/bin/sh
# Luzzu installer for Linux. Installs for you only; no administrator rights for Luzzu itself.
# Run it from the unpacked Luzzu folder:  ./install.sh
# For testing: LUZZU_INSTALL_DIR=/some/folder, LUZZU_NO_SHORTCUTS=1, LUZZU_SKIP_PACKAGES=1.
set -eu

src=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
dest=${LUZZU_INSTALL_DIR:-$data/luzzu}
bin=$HOME/.local/bin

if [ ! -f "$src/luzzu" ]; then
    echo "The luzzu program was not found next to this file."
    echo "Please unpack the whole release first, then run install.sh from inside it."
    exit 1
fi
if [ "$(id -u)" = 0 ]; then
    echo "Please run this as your normal user, not with sudo."
    exit 1
fi
if [ "$(uname -m)" != x86_64 ]; then
    echo "This build is for 64-bit Intel/AMD computers (x86_64); this one is $(uname -m)."
    exit 1
fi

# 1. Things Luzzu needs from the system: GStreamer (sound and video) and curl.
missing_parts() {
    ldd "$src/luzzu" 2>/dev/null | grep 'not found' || true
    command -v curl >/dev/null 2>&1 || echo "curl"
    # Libraries Luzzu loads while it runs, so ldd does not list them.
    known=$( (ldconfig -p || /sbin/ldconfig -p) 2>/dev/null || true)
    if [ -n "$known" ]; then
        for lib in libxkbcommon.so.0 libxkbcommon-x11.so.0 libEGL.so.1 libX11-xcb.so.1 libXcursor.so.1 libXi.so.6; do
            case $known in *"$lib"*) ;; *) echo "$lib" ;; esac
        done
    fi
    for plugin in libgstplayback.so libgstisomp4.so libgstlibav.so libgstopengl.so; do
        for dir in /usr/lib/gstreamer-1.0 /usr/lib64/gstreamer-1.0 /usr/lib/x86_64-linux-gnu/gstreamer-1.0; do
            [ -e "$dir/$plugin" ] && continue 2
        done
        echo "GStreamer plugin $plugin"
    done
}

missing=$(missing_parts)
if [ -n "$missing" ] && [ "${LUZZU_SKIP_PACKAGES:-}" != 1 ]; then
    echo "Luzzu needs a few system packages that are not here yet:"
    echo "$missing" | sed 's/^[[:space:]]*/  - /'
    if command -v pacman >/dev/null 2>&1; then
        cmd="sudo pacman -S --needed curl alsa-lib gst-plugins-base gst-plugins-good gst-plugins-bad gst-libav libnice libxkbcommon-x11 libglvnd mesa libxcursor libxi espeak-ng"
    elif command -v apt-get >/dev/null 2>&1; then
        alsa=libasound2
        apt-cache show libasound2t64 >/dev/null 2>&1 && alsa=libasound2t64
        cmd="sudo apt-get install -y curl $alsa gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav gstreamer1.0-gl gstreamer1.0-nice libxkbcommon-x11-0 libegl1 libx11-xcb1 libxcursor1 libxi6 espeak-ng"
    elif command -v dnf >/dev/null 2>&1; then
        cmd="sudo dnf install curl alsa-lib gstreamer1-plugins-base gstreamer1-plugins-good gstreamer1-plugins-bad-free gstreamer1-plugin-libav libnice-gstreamer1 libxkbcommon-x11 libglvnd-egl mesa-libEGL libX11-xcb libXcursor libXi espeak-ng"
    elif command -v zypper >/dev/null 2>&1; then
        cmd="sudo zypper install curl libasound2 gstreamer-plugins-base gstreamer-plugins-good gstreamer-plugins-bad gstreamer-plugins-libav libxkbcommon-x11-0 Mesa-libEGL1 libX11-xcb1 libXcursor1 libXi6 espeak-ng"
    else
        cmd=""
    fi
    if [ -n "$cmd" ]; then
        echo
        echo "This command installs them:"
        echo "  $cmd"
        printf "Run it now? It asks for your password. [Y/n] "
        read -r answer || answer=n
        case $answer in
            [nN]*) echo "Skipped. Luzzu may not start, or may have no video, until you run it." ;;
            *)
                if ! $cmd; then
                    echo
                    echo "That did not finish. Luzzu will still be copied, but may have no video yet."
                    case $cmd in
                        *pacman*)
                            echo "If it said \"404\", your package list is old. Update your system (Omarchy menu > Update,"
                            echo "or: sudo pacman -Syu), then run install.sh again." ;;
                        *apt-get*)
                            echo "Try: sudo apt-get update   and then run install.sh again." ;;
                        *) echo "Update your system, then run install.sh again." ;;
                    esac
                fi ;;
        esac
    else
        echo "Please install GStreamer (base, good, bad and libav plugins) with your package manager."
    fi
fi

# Arch splits VLC in pieces; without these two, live TV has no picture. Only if VLC is here.
if [ "${LUZZU_SKIP_PACKAGES:-}" != 1 ] && command -v pacman >/dev/null 2>&1 && pacman -Q vlc >/dev/null 2>&1 &&
    ! pacman -Q vlc-plugin-ffmpeg vlc-plugin-dvb >/dev/null 2>&1; then
    echo
    echo "You have VLC. To watch live TV with it inside Luzzu, it needs two add-ons:"
    echo "  sudo pacman -S --needed vlc-plugin-ffmpeg vlc-plugin-dvb"
    printf "Run it now? [Y/n] "
    read -r answer || answer=n
    case $answer in
        [nN]*) echo "Skipped." ;;
        *) sudo pacman -S --needed vlc-plugin-ffmpeg vlc-plugin-dvb || echo "That did not finish; you can run it later." ;;
    esac
fi

# 2. Copy Luzzu. A running copy keeps its old file until it is closed.
echo "Installing Luzzu to $dest ..."
mkdir -p "$dest"
cp "$src/luzzu" "$dest/luzzu.new"
chmod 755 "$dest/luzzu.new"
mv -f "$dest/luzzu.new" "$dest/luzzu"
cp -R "$src/resources" "$dest/"
for f in uninstall.sh README.md LICENSE; do
    if [ -f "$src/$f" ]; then cp "$src/$f" "$dest/"; fi
done

# 3. The "luzzu" command and the app menu.
if [ "${LUZZU_NO_SHORTCUTS:-}" != 1 ]; then
    mkdir -p "$bin" "$data/applications" "$data/icons/hicolor/128x128/apps"
    ln -sf "$dest/luzzu" "$bin/luzzu"
    cp "$src/luzzu.png" "$data/icons/hicolor/128x128/apps/luzzu.png"
    cat > "$data/applications/luzzu.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Luzzu
GenericName=Web Browser
Comment=A small, friendly web browser built on Servo
Exec="$dest/luzzu" %u
Icon=luzzu
Terminal=false
Categories=Network;WebBrowser;
MimeType=text/html;x-scheme-handler/http;x-scheme-handler/https;
StartupWMClass=luzzu
DESKTOP
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$data/applications" >/dev/null 2>&1 || true
    fi
fi

echo
echo "Done. Open Luzzu from your app menu, or run: $dest/luzzu"
echo "To remove it later, run: $dest/uninstall.sh"
