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
| M0.2 PipeWire volume/mute | PARTIAL | Pulse path verified, `pipewire` crate not yet tried (below) |
| M0.3 Kirigami + cxx-qt | TODO | |
| M0.4 Mumble rpc | TODO, needs Mumble running | |
| M0.5 Shared F10 | TODO, needs user at keyboard + Mumble | |
| M0.6 Speech detection cost | TODO | |

## M0.2 notes

Test stream: `pw-cat -p tone.wav --properties='application.name=spiketone ...'`.

- `pactl set-sink-input-mute <idx> 1` took effect; `pw-dump` showed node Props `mute: true`. Read-back works.
- `pactl set-sink-input-volume <idx> 35%` reported 35% via pactl, but node Props `volume` stayed 1.0. The Pulse percentage is applied through `channelVolumes`/softVolumes, not the master `volume`. The `Graph` trait must define one canonical volume (linear, per-stream) and each backend must map to it. Check the Pulse-to-linear curve (likely cubic) before writing the engine.
- Pulse sink-input index (154) differs from PipeWire node id (74). Match on properties, not ids, which the spec already requires.
- Live graph at test time had no Discord or Mumble streams, so real-app matching (e.g. `WEBRTC VoiceEngine`) is still unverified.
