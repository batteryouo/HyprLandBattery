#!/usr/bin/env bash
#
# install.sh — Symlink this repo's dotfiles into ~/.config.
#
# Usage:
#   ./install.sh            Build the panel helpers, symlink the config directories
#                           and enable system services
#   ./install.sh --check    Only check for missing packages, don't install
#
# Safe to re-run: existing (non-symlink) configs are backed up with a
# timestamp suffix before the symlink is created.

set -euo pipefail

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SOURCE_DIR="$REPO_DIR/dotfiles/.config"
TARGET_DIR="$HOME/.config"
BIN_DIR="$HOME/.local/bin"
HELPERS=(hlb hlb-wifi-prompt)

# Top-level config directories/files this repo manages under ~/.config.
CONFIGS=(hypr waybar swaync fastfetch rofi eww gtk-3.0 gtk-4.0)

# Packages expected to be installed on the system (Arch Linux package names).
REQUIRED_PACKAGES=(
  hyprland
  hyprpaper
  hyprlock
  hyprswitch
  uwsm
  sddm
  waybar
  swaync
  fastfetch
  rofi
  kitty
  thunar
  grim
  slurp
  wl-clipboard
  cliphist
  wireplumber
  brightnessctl
  playerctl
  pavucontrol
  rust
  gtk4
  bluez-utils
  networkmanager
  network-manager-applet
  polkit-kde-agent
  ttf-jetbrains-mono-nerd
  mousepad
  loupe
  mpv
  evince
  papirus-icon-theme
  libreoffice-still
  libreoffice-still-zh-tw
  hunspell-en_us
  ttf-carlito
  ttf-caladea
  cups
  system-config-printer
  avahi
  nss-mdns
  power-profiles-daemon
  xournalpp
)

# Packages expected from the AUR.
AUR_PACKAGES=(
  onlyoffice-bin
  ttf-tw
)

SYSTEM_SERVICES=(avahi-daemon cups power-profiles-daemon)
RESOLVED_MDNS_DROPIN=/etc/systemd/resolved.conf.d/no-mdns.conf

log()  { printf '==> %s\n' "$1"; }
warn() { printf 'warning: %s\n' "$1" >&2; }

check_packages() {
  if ! command -v pacman >/dev/null 2>&1; then
    warn "pacman not found; skipping dependency check (this repo targets Arch Linux)."
    return
  fi

  local missing=() missing_aur=()
  for pkg in "${REQUIRED_PACKAGES[@]}"; do
    if ! pacman -Qi "$pkg" >/dev/null 2>&1; then
      missing+=("$pkg")
    fi
  done
  for pkg in "${AUR_PACKAGES[@]}"; do
    if ! pacman -Qi "$pkg" >/dev/null 2>&1; then
      missing_aur+=("$pkg")
    fi
  done

  if [ "${#missing[@]}" -eq 0 ] && [ "${#missing_aur[@]}" -eq 0 ]; then
    log "All required packages are installed."
  fi
  if [ "${#missing[@]}" -gt 0 ]; then
    warn "Missing packages: ${missing[*]}"
    warn "Install them with: sudo pacman -S --needed ${missing[*]}"
  fi
  if [ "${#missing_aur[@]}" -gt 0 ]; then
    warn "Missing AUR packages: ${missing_aur[*]}"
    warn "Install them with an AUR helper, e.g.: yay -S --needed ${missing_aur[*]}"
  fi
}

link_config() {
  local name="$1"
  local src="$SOURCE_DIR/$name"
  local dest="$TARGET_DIR/$name"

  if [ ! -e "$src" ]; then
    warn "Source '$src' does not exist, skipping."
    return
  fi

  if [ -L "$dest" ] && [ "$(readlink "$dest")" = "$src" ]; then
    log "'$dest' is already linked correctly, skipping."
    return
  fi

  if [ -e "$dest" ] || [ -L "$dest" ]; then
    local backup="${dest}.backup-$(date +%Y%m%d%H%M%S)"
    warn "'$dest' already exists, backing up to '$backup'."
    mv "$dest" "$backup"
  fi

  ln -s "$src" "$dest"
  log "Linked '$dest' -> '$src'."
}

# Panel, Wi-Fi and launcher helpers called by eww, waybar and Hyprland scripts.
install_helpers() {
  if ! command -v cargo >/dev/null 2>&1; then
    warn "cargo not found; skipping the panel helpers (install the 'rust' package)."
    return
  fi
  log "Building panel helpers..."
  cargo build --release --locked --quiet --manifest-path "$REPO_DIR/helpers/Cargo.toml"
  local bin
  for bin in "${HELPERS[@]}"; do
    install -Dm755 "$REPO_DIR/helpers/target/release/$bin" "$BIN_DIR/$bin"
  done
  log "Installed ${HELPERS[*]} into $BIN_DIR."
}

configure_thunar() {
  if ! command -v xfconf-query >/dev/null 2>&1; then
    warn "xfconf-query not found; skipping Thunar preferences."
    return
  fi

  if ! xfconf-query -c thunar -p /misc-middle-click-in-tab \
      -n -t bool -s true; then
    warn "Could not configure Thunar; run install.sh again from a graphical session."
    return
  fi
  log "Configured Thunar to open middle-clicked folders in new tabs."
}

# Lets CUPS resolve network printers advertised over mDNS (e.g. "printer.local").
configure_printer_discovery() {
  if ! grep -q 'mdns_minimal' /etc/nsswitch.conf; then
    if sudo sed -i -E '/^hosts:/ s/ (resolve|dns)/ mdns_minimal [NOTFOUND=return] \1/' /etc/nsswitch.conf \
        && grep -q 'mdns_minimal' /etc/nsswitch.conf; then
      log "Enabled mDNS host lookups in /etc/nsswitch.conf."
    else
      warn "Could not add mdns_minimal to the hosts line in /etc/nsswitch.conf."
    fi
  fi

  # Avahi and systemd-resolved must not both answer mDNS on the same interface.
  if systemctl is-active --quiet systemd-resolved && [ ! -f "$RESOLVED_MDNS_DROPIN" ]; then
    sudo mkdir -p "$(dirname "$RESOLVED_MDNS_DROPIN")"
    printf '[Resolve]\nMulticastDNS=no\n' | sudo tee "$RESOLVED_MDNS_DROPIN" >/dev/null
    sudo systemctl restart systemd-resolved
    log "Disabled mDNS in systemd-resolved so Avahi can handle it."
  fi
}

enable_system_services() {
  local service
  for service in "${SYSTEM_SERVICES[@]}"; do
    if ! systemctl cat "$service.service" >/dev/null 2>&1; then
      warn "'$service.service' is not installed; skipping."
      continue
    fi
    if systemctl is-enabled --quiet "$service" && systemctl is-active --quiet "$service"; then
      continue
    fi
    sudo systemctl enable --now "$service"
    log "Enabled and started $service."
  done
}

main() {
  mkdir -p "$TARGET_DIR"

  log "Checking for required packages..."
  check_packages

  if [ "${1:-}" = "--check" ]; then
    exit 0
  fi

  install_helpers

  log "Linking config directories into $TARGET_DIR ..."
  for name in "${CONFIGS[@]}"; do
    link_config "$name"
  done
  configure_thunar

  log "Configuring system services (may prompt for sudo)..."
  configure_printer_discovery
  enable_system_services

  log "Done."
}

main "$@"
