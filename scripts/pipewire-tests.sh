#!/usr/bin/env bash
# Run the tests that need an audio server against a private PipeWire, for CI's container. On a
# desktop, run them against your own server instead (`cargo test -- --ignored`): a second
# WirePlumber would take hold of the real sound cards.
set -euo pipefail

if [[ -e /dev/snd ]]; then
	echo "this machine has sound devices; run the tests against its own audio server instead" >&2
	exit 1
fi

if [[ -z ${PAM_PRIVATE_BUS:-} ]]; then
	exec env PAM_PRIVATE_BUS=1 dbus-run-session -- "$0" "$@"
fi

dir=$(mktemp -d)
export XDG_RUNTIME_DIR=$dir/run XDG_CONFIG_HOME=$dir/config XDG_STATE_HOME=$dir/state
mkdir -m 700 "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_STATE_HOME"
unset PIPEWIRE_REMOTE PULSE_SERVER

pids=()
cleanup() {
	status=$?
	kill "${pids[@]}" 2>/dev/null || true
	if ((status != 0)); then
		tail -n 40 "$dir"/*.log >&2 || true
	fi
	rm -rf "$dir"
}
trap cleanup EXIT

for server in pipewire wireplumber pipewire-pulse; do
	"$server" >"$dir/$server.log" 2>&1 &
	pids+=($!)
	sleep 1
done
timeout 20 bash -c 'until pactl info >/dev/null 2>&1; do sleep 0.5; done'

# The microphone test wants a real one. One test at a time: they share the server.
cargo test --locked -p pam-pulse -p pamd --test live --test e2e -- \
	--ignored --test-threads=1 --skip "$(sed -n '/#\[ignore = "opens the real microphone/{n;s/^fn \([a-z0-9_]*\).*/\1/p}' crates/pam-pulse/tests/live.rs)"
