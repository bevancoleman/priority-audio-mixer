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
| M0.1 Portal press/release | TODO, needs user at keyboard | |
| M0.2 Per-stream volume and mute | PASS for synthetic streams | `pipewire` 0.10.1 writes and reads back. Not yet tried on real Discord and Mumble |
| M0.3 Kirigami + cxx-qt | PASS | cxx-qt 0.10.0, cargo only, 80 s clean build. Run offscreen only |
| M0.4 Mumble rpc | TODO, needs Mumble running | |
| M0.5 Shared F10 | TODO, needs user at keyboard + Mumble | |
| M0.6 Speech detection cost | PASS for capture cost | 0.00% of one core for 6 monitors at 20 Hz. Peak analysis cost not yet measured |
| M0.7 Real stream names | TODO, needs Discord and Mumble in a call | |

## M0.2: per-stream volume and mute

Code: `spikes/m02-pipewire`. Test stream: `pw-cat -p tone.wav --properties='application.name=spiketone'`.

- **`pipewire` crate works.** Binding a stream node, `subscribe_params(Props)` and `set_param(Props)` with `mute` and `channelVolumes` changed the stream. The Props event with the new values arrived 0 to 1 ms after the write, so read-back is event-driven and needs no 100 ms poll.
- **Pulse path works too.** `pactl set-sink-input-mute` and `set-sink-input-volume` took effect and `pw-dump` showed them.
- **Volume curve is cubic.** PipeWire `channelVolumes` = (Pulse percent / 100)^3: 75% -> 0.4219, 50% -> 0.125, 35% -> 0.0429, 20% -> 0.008. The node `volume` field stays 1.0. Plasma's sliders use the Pulse scale. Decision: the engine and `Graph` trait use the Pulse (perceptual) scale, and backends convert.
- **Ids differ.** Pulse sink-input index and PipeWire node id are different numbers. Match on properties.
- **WirePlumber restores volumes by app.** A stream restarted under the same `application.name` came back at exactly the last volume set (0.4 -> 0.063997). A ducked app that restarts therefore returns ducked. See the base-volume rule in `docs/design.md`.
- Not covered: whether Discord and Mumble honor the writes audibly.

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
