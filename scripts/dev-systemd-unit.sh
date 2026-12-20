#!/usr/bin/env bash
# Run the local release build as a systemd user service, to try the real unit:
# start on login, restart after a crash, restore volumes on stop.
#
#   scripts/dev-systemd-unit.sh          install and start
#   scripts/dev-systemd-unit.sh --remove stop and remove
#
# Needs `cargo build --release` first. Nothing outside your own ~/.config/systemd/user is
# touched, and --remove undoes all of it.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
bin="$root/target/release/pamd"
unit_dir="$HOME/.config/systemd/user"

if [[ "${1:-}" == "--remove" ]]; then
  systemctl --user disable --now pamd.service 2>/dev/null || true
  rm -rf "$unit_dir/pamd.service" "$unit_dir/pamd.service.d"
  systemctl --user daemon-reload
  echo "removed the pamd user service"
  exit 0
fi

if [[ ! -x "$bin" ]]; then
  echo "no release build at $bin: run 'cargo build --release' first" >&2
  exit 1
fi

mkdir -p "$unit_dir/pamd.service.d"
cp "$root/packaging/systemd/pamd.service" "$unit_dir/pamd.service"
# Point the unit at this build instead of /usr/bin/pamd.
printf '[Service]\nExecStart=\nExecStart=%s\n' "$bin" >"$unit_dir/pamd.service.d/dev.conf"
systemctl --user daemon-reload
systemctl --user enable --now pamd.service
echo "pamd is running as a user service."
echo "  logs:    journalctl --user -u pamd -f"
echo "  stop:    systemctl --user stop pamd"
echo "  remove:  $0 --remove"
