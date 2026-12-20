#!/usr/bin/env bash
# Run a throw-away Mumble server on localhost for testing Priority Audio Mixer.
#
#   ./scripts/dev-mumble-server.sh          start it (Ctrl-C to stop)
#
# One-time install:  sudo pacman -S mumble-server
#
# It listens on 127.0.0.1:64738 only, has no password, keeps its database in a temp directory
# that is deleted on exit, and never touches the system Mumble server or its config. In the
# Mumble client use Server > Connect > Add New, address 127.0.0.1, port 64738, any user name.
set -euo pipefail

if ! command -v mumble-server >/dev/null 2>&1; then
    echo "mumble-server is not installed. Run: sudo pacman -S mumble-server" >&2
    exit 1
fi

dir="$(mktemp -d "${TMPDIR:-/tmp}/pam-mumble-XXXXXX")"
trap 'rm -rf "$dir"' EXIT

cat >"$dir/server.ini" <<INI
database=$dir/server.sqlite
host=127.0.0.1
port=64738
serverpassword=
welcometext="Priority Audio Mixer test server"
users=10
bandwidth=72000
registerName=PAM test
logfile=
INI

echo "Mumble test server on 127.0.0.1:64738 (config in $dir). Ctrl-C to stop."
# Not `exec`: the shell must stay alive so the trap can delete the temp directory.
mumble-server -fg -ini "$dir/server.ini" || true
