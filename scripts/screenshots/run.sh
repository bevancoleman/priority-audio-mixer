#!/usr/bin/env bash
# Retake the screenshots in docs/images, on a private session bus, with no screen and no sound.
#
#   scripts/screenshots/run.sh
#
# It builds nothing: build `pamd` and `pamctl` (cargo build) and the window (cd crates/pam-gui &&
# cargo build) first. It starts the daemon on demo.toml, plays stand-in apps (tone.py piped into
# renamed copies of pacat, so each has the program name the rules match) into a silent null sink,
# and photographs the window page by page with `pam-gui --screenshot`.
#
# Needs: pipewire-pulse (pactl, pacat), python3, and the Qt and Kirigami the window needs. The
# real Mumble or Discord on your machine is left out of the pictures by the demo config.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"

if [ -z "${PAM_SHOTS_INSIDE:-}" ]; then
    # Re-run inside a private session bus, so the daemon and window never touch yours.
    export PAM_SHOTS_INSIDE=1
    exec dbus-run-session -- "$0" "$@"
fi

out="$repo/docs/images"
work="$(mktemp -d "${TMPDIR:-/tmp}/pam-shots-XXXXXX")"
pamd="$repo/target/debug/pamd"
pamctl="$repo/target/debug/pamctl"
gui="$repo/crates/pam-gui/target/debug/pam-gui"
for f in "$pamd" "$pamctl" "$gui"; do
    [ -x "$f" ] || { echo "missing $f: build it first" >&2; exit 1; }
done
mkdir -p "$out" "$work/bin" "$work/xdg"

# Plasma's own platform theme, so the pictures have Plasma's fonts (a normal size and a smaller one)
# and icons, not Qt's bare fallback. It reads a fixed kdeglobals written here, so the pictures
# do not depend on whose desktop took them.
export QT_QPA_PLATFORM=offscreen QT_QPA_PLATFORMTHEME=KDE QT_NO_XDG_DESKTOP_PORTAL=1
export QT_QUICK_BACKEND=software QT_LOGGING_RULES="kf.iconthemes.warning=false"
export XDG_CONFIG_HOME="$work/xdg"
cat >"$work/xdg/kdeglobals" <<'EOF'
[General]
ColorScheme=BreezeLight
font=Noto Sans,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1
menuFont=Noto Sans,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1
smallestReadableFont=Noto Sans,8,-1,5,400,0,0,0,0,0,0,0,0,0,0,1
toolBarFont=Noto Sans,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1
fixed=Hack,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1

[Icons]
Theme=breeze
EOF

for who in mumble discord game music; do cp "$(command -v pacat)" "$work/bin/pam-demo-$who"; done

pids=()
sink="$(pactl load-module module-null-sink sink_name=pam_demo sink_properties=device.description=Demo)"
mic="$(pactl load-module module-remap-source master=pam_demo.monitor source_name=pam_demo_mic)"
cleanup() {
    # The daemon first, so that it puts the volumes back while the stand-ins are still there.
    # The system remembers the volume a stream had when it closed.
    if [ -n "${pamd_pid:-}" ]; then
        kill "$pamd_pid" 2>/dev/null || true
        wait "$pamd_pid" 2>/dev/null || true
    fi
    for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
    pactl unload-module "$mic" 2>/dev/null || true
    pactl unload-module "$sink" 2>/dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT

# play KIND LEVEL WHO: a stand-in app that plays a tone, loud as LEVEL (0 to 1)
play() {
    python3 "$here/tone.py" "$1" "$2" |
        PULSE_SINK=pam_demo "$work/bin/pam-demo-$3" --raw --format=s16le --rate=48000 --channels=1 >/dev/null 2>&1 &
    pids+=("$!")
}
# record WHO: a microphone stream for that chat (it records the silent sink, never a real microphone)
record() {
    "$work/bin/pam-demo-$1" --record -d pam_demo_mic --raw >/dev/null 2>&1 &
    pids+=("$!")
}
# shoot NAME PAGE SIZE [EXTRA OPTIONS]
shoot() {
    local name=$1 page=$2 size=$3
    shift 3
    timeout 60 "$gui" --page "$page" --size "$size" --screenshot "$out/$name.png" "$@" 2>&1 | grep -i "^screenshot\|failed" || true
}
daemon() {
    "$pamd" --config "$1" --state "$work/state.json" >"$work/pamd.log" 2>&1 &
    pamd_pid=$!
    pids+=("$pamd_pid")
    sleep 1.5
}

# The settings page lists ignored programs, so it is photographed with none ignored.
daemon "$here/demo.toml"
shoot settings settings 1092x480
kill "$pamd_pid"; sleep 1

# Everything else. Whatever is already playing on this machine, and a real Mumble or Discord, is
# kept out of the "other apps" list. A program is listed by its Flatpak id, else its binary, else
# its name, in lowercase. Discord's voice stream is "webrtc voiceengine".
ignored="$(pactl --format=json list sink-inputs | python3 -I -c '
import json, sys
keys = {"mumble", "discord", "webrtc voiceengine", "speech-dispatcher", "text-to-speech (speech-dispatcher)"}
for i in json.load(sys.stdin):
    p = i["properties"]
    for name in ("pipewire.access.portal.app_id", "application.process.binary", "application.name"):
        if p.get(name):
            keys.add(p[name].lower())
print(json.dumps(sorted(keys)))
')"
python3 -I -c 'import sys; sys.stdout.write(sys.stdin.read().replace("ignored = []", "ignored = " + sys.argv[1]))' \
    "$ignored" <"$here/demo.toml" >"$work/demo.toml"
daemon "$work/demo.toml"

play music 0.25 music
play game 0.30 game
play speech 0 mumble
quiet_mumble=$!
play speech 0 discord
record mumble
record discord
sleep 1
# Start every stand-in at 100%, whatever volume the system remembers for it.
pactl --format=json list sink-inputs | python3 -I -c '
import json, sys
for i in json.load(sys.stdin):
    if i["properties"].get("application.name", "").startswith("pam-demo-"):
        print(i["index"])
' | while read -r index; do pactl set-sink-input-volume "$index" 100%; done
sleep 2

shoot now-quiet now 1092x1080
shoot hotkeys hotkeys 1092x560
shoot ducking ducking 1092x800
shoot setup-1 setup 1092x700 --setup-step 0
shoot setup-2 setup 1092x520 --setup-step 1
shoot setup-3 setup 1092x460 --setup-step 2

"$pamctl" pause >/dev/null
sleep 1
shoot now-paused now 1092x1080
"$pamctl" resume >/dev/null

# Mumble starts talking: swap its silent stream for a voice.
kill "$quiet_mumble" 2>/dev/null || true
play speech 0.38 mumble
sleep 4
shoot now-talking now 1092x1080
shoot speech speech 1092x980

echo "pictures are in $out"
