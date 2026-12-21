# M0 spike results

Spec: `docs/design-spec.md`. M1 does not start until every spike below is recorded.

## Environment (2026-12-20)

| Component | Version |
| --- | --- |
| PipeWire | 1.6.12 |
| WirePlumber | 0.5.21 |
| pipewire-pulse | 1.6.12 |
| Plasma | 6.8.4 |
| xdg-desktop-portal-kde | 6.8.4 |
| Kirigami | 6.33.0 |
| Mumble | 1.5.939 |
| Discord | native package (version not yet recorded) |
| `pipewire` crate | 0.10.1 on crates.io (spec assumed ~0.9.x; 0.10.0 had a docs.rs build failure) |
| `ashpd` | 0.14.3 |
| User in `input` group | yes (evdev backend usable) |

## Status

| Spike | Status | Result |
| --- | --- | --- |
| M0.1 Portal press/release | PASS | 100/100 F9 and 92/92 F10 cycles delivered both events. Release arrived with evdev (median 0 ms, max 2 ms). A key already owned by another app is never delivered, though the bind reports success |
| M0.2 Per-stream volume and mute | PASS for synthetic streams | `pipewire` 0.10.1 writes and reads back. Not yet tried on real Discord and Mumble |
| M0.3 Kirigami + cxx-qt | PASS | cxx-qt 0.10.0, cargo only, 80 s clean build. Run offscreen only |
| M0.4 Mumble rpc | PASS | 400 calls (200 start and stop cycles), 0 failures, median 33.9 ms, p95 38.0 ms, max 43.5 ms |
| M0.5 Shared F10 | PASS for evdev, FAIL for the portal | Mumble's own F10 (Mute Self) stopped working while the portal held F10, and kept working with the evdev reader alone |
| M0.6 Speech detection cost | PASS for capture cost | 0.00% of one core for 6 monitors at 20 Hz. Peak analysis cost not yet measured |
| M0.7 Real stream names | Discord and Mumble done. Games still to do. | Discord in a voice channel, see the findings below |

## M0.2: per-stream volume and mute

Code: `spikes/m02-pipewire`. Test stream: `pw-cat -p tone.wav --properties='application.name=spiketone'`.

- **`pipewire` crate works.** Binding a stream node, `subscribe_params(Props)` and `set_param(Props)` with `mute` and `channelVolumes` changed the stream. The Props event with the new values arrived 0 to 1 ms after the write, so read-back is event-driven and needs no 100 ms poll.
- **Pulse path works too.** `pactl set-sink-input-mute` and `set-sink-input-volume` took effect and `pw-dump` showed them.
- **Volume curve is cubic.** PipeWire `channelVolumes` = (Pulse percent / 100)^3: 75% -> 0.4219, 50% -> 0.125, 35% -> 0.0429, 20% -> 0.008. The node `volume` field stays 1.0. Plasma's sliders use the Pulse scale. Decision: the engine and `Graph` trait use the Pulse (perceptual) scale, and backends convert.
- **Ids differ.** Pulse sink-input index and PipeWire node id are different numbers. Match on properties.
- **WirePlumber restores volumes by app.** A stream restarted under the same `application.name` came back at exactly the last volume set (0.4 -> 0.063997). A ducked app that restarts therefore returns ducked. See the base-volume rule in `docs/design.md`.
- Not covered: whether Discord and Mumble honor the writes audibly.

## M0.1: portal press and release

Code: `spikes/m01-hotkeys` (`ashpd` 0.14.3 with the `global_shortcuts` feature, plus a passive `evdev` reader that grabs nothing). Plasma 6.8.4, user pressing F9 and F10 by hand.

- **Release events are reliable.** Run 2: F9 portal down 100 and up 100, evdev down 100 and up 100. F10 portal 92 and 92, evdev 92 and 92. Run 1 had F10 at 262 and 262. No lost events.
- **Latency.** The portal release arrived with the evdev release: median 0 ms, max 2 ms. The 50 ms limit is met with a wide margin.
- **Bind success does not mean delivery.** In run 1 Discord had registered a global shortcut on F9 (`discord-toggle-mute=F9` in `kglobalshortcutsrc`). The portal reported `m01-f9 -> F9` as bound, but not one F9 event arrived, while evdev saw all 245 presses. KDE gave the key to the app that registered it first. This is scenario D11 for real. After the user removed Discord's binding, F9 delivered 100 of 100.
  - Design consequence: S5 and the hotkey Test must judge a hotkey by events actually received, not by the bind result. A conflict is shown as "bound, but no events arrived", with a hint to look for another app using the key.
- **evdev works as the fallback.** It saw every press of a key that another app owned, and it did not stop other apps seeing the key. The input group is enough.
## M0.4: Mumble rpc

Code: `spikes/m04-mumble-rpc/m04.py`. Mumble 1.5.939 open and not connected, so nothing was transmitted.

- 200 cycles of `mumble rpc starttalking` then `stoptalking`: 400 calls, 0 failures.
- Latency per call, including starting the `mumble` process: median 33.9 ms, p95 38.0 ms, max 43.5 ms. The limit was a median under 50 ms.
- Most of that is process start-up, so the D-Bus fallback would be faster, but a subprocess is good enough. The daemon runs the command on its own thread, so a slow call never delays ducking.
- Not covered: behaviour while connected to a server, and a failure when Mumble is not running (the S9 check handles that).

## M0.5: sharing a key with Mumble

Same spike, Mumble 1.5.939 open and not connected to a server, "Mute Self" bound to F10 in Mumble's shortcut settings. The mute icon is the observation.

- **Mumble alone:** tapping F10 flips the icon. The binding works on this system.
- **Portal binding F10 (spike running normally):** the icon never flipped. KDE's global shortcut grab is exclusive, so the app that registers a key gets it and Mumble does not.
- **evdev reader only (`PAM_NO_PORTAL=1`):** the icon flipped on every tap. evdev reads the key without taking it, so both apps work.
- Design consequence: a hotkey that a chat app also handles itself (Mumble's shout key, `rpc = false`) must use the evdev backend. The portal is right for keys only this app uses. Hotkeys get a `backend` of `auto`, `portal` or `evdev`, and `auto` picks evdev when the config marks the key as handled by the chat app.
- The evdev press and release counts for this run were not captured, only the icon behaviour was observed.

## M0.6: speech detection cost

- Per-stream monitoring works: `parec --monitor-stream=<sink-input index> -d <sink>.monitor` returned peak 7999 for an 8000-amplitude tone. The libpulse equivalent is `pa_stream_set_monitor_stream`.
- Six monitors at 8 kHz mono, 50 ms latency (20 Hz): 0.00% of one core, measured from `/proc` over 10 s. This covers capture only.
- Risk: a muted or paused stream may stop producing data. Detection must treat "no data" as silence.

## M0.3: Kirigami plus cxx-qt

Code: `spikes/m03-kirigami`. Qt 6.12.1, Kirigami 6.33.0, `cxx-qt`, `cxx-qt-lib` (`qt_full`) and `cxx-qt-build` all 0.10.0.

- A `Kirigami.ApplicationWindow` with a `ListView`, plus a Rust `#[qobject]` with a `#[qproperty]` and a `#[qinvokable]`, builds with `cargo build` alone. `CxxQtBuilder::new_qml_module` registers the QML file and the Rust type. No CMake and no `extra-cmake-modules` needed for the spike. Clean build: 80 s on this machine.
- Run with `QT_QPA_PLATFORM=offscreen`. A QML timer called the Rust invokable, the property changed, and QML read it back (`RESULT count=1`). Clean exit.
- Log noise: `Theme.qml ... org.kde.desktop ... disk cache` error is harmless.
- Not covered: a real on-screen window, `QApplication` (needed for the desktop style and system tray integration, the spike used `QGuiApplication`), and CMake packaging. The PKGBUILD for M5 can still build the GUI with cargo, which keeps `extra-cmake-modules` out of makedepends.

## M0.6 and M0.7: findings from the libpulse level monitor

Found while building the level monitor in `pam-pulse`, against the real server with a Mumble client open (not connected) and test tones played into a throw-away null sink so nothing was audible.

- **Levels read before the stream volume.** A half-scale tone reads 0.500, and still reads 0.500 after the stream is lowered to 0.3. Ducking a chat therefore does not change its own speech detection, so there is no feedback flutter, and the thresholds do not depend on the duck depth.
- **A monitor per stream costs nothing visible.** One `PEAK_DETECT` record stream per playback stream at 25 Hz, read from the daemon's own loop.
- **New streams start at volume 0.** A stream is first announced with volume 0.0, and WirePlumber restores its last volume a moment later. A write made in that gap is overwritten. The engine copes (the restore arrives as an outside change and becomes the base, or read-back retries) but the live tests wait 500 ms before writing.
- **Mumble's streams have no `application.process.binary`.** Real values: playback `name = "Mumble"`, `media.name = "Playback"`, capture `name = "Mumble"`, `media.name = "Capture"`, binary absent. The default Mumble match rule must use `name`, not `binary`. Discord is below.
- **Other apps appear too.** Speech-dispatcher streams showed up with their own binaries, which is why unmatched streams are never touched (A9).
- **No microphone at the time of testing.** Only `auto_null` existed, so capture streams errored with "no target node available". The live capture test skips itself in that case.

## M0.7: Discord in a voice channel

Native Discord 1.0.176 (the `discord` package, running as `~/.config/discord/app-*/Discord`), connected to a voice channel, with Mumble open but not connected. Read with `pactl list sink-inputs` and `pactl list source-outputs`.

- **Discord has no audio streams until it needs them.** Running and signed in, it shows nothing in PipeWire. The streams appear when a voice channel is joined (or a sound plays). A card for Discord therefore reads "no audio yet" until then, and the daemon cannot tell that apart from Discord not running, which only the process list can.
- **In a voice channel it has three streams, all with `application.process.binary = "Discord"`** (capital D):
  - playback `application.name = "discord"`, `application.icon_name = "discord"`, `media.name = "Playback"`, the notification and soundboard sounds;
  - playback `application.name = "WEBRTC VoiceEngine"`, `media.name = "playStream"`, the voices of the other people;
  - capture `application.name = "WEBRTC VoiceEngine"`, `media.name = "recStream"`, the microphone.
- **The default rule matches.** `binary = "discord|vesktop"` caught both playback streams (`pamctl status` showed `discord chat 2 playing`), and the `name = "webrtc voiceengine"` alternative matches the voice streams by name. Matching is case-insensitive.
- **Useful for later:** `application.icon_name = "discord"` is set, which is what the card icons will read.
