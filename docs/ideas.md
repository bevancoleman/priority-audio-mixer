# Ideas for later

Things that could be built but are not planned. Nothing here is promised. The decisions that rule them out of 1.0 are in [the design](design.md#decisions).

## Better speech detection

Today a chat counts as speaking when its incoming level crosses the profile's `speech_start`, stays speaking until it falls below `speech_keep`, and must hold for `speech_min_ms` (design decision 11). It needs no audio samples, only a level, and it is good enough to ship.

Its weakness is that it cannot tell speech from anything else that is loud: a notification ping, a soundboard clip, music in a voice channel. A louder-than-threshold sound ducks everything, and a quiet speaker can be missed.

Only build any of the options below if false triggers turn out to matter in real use. Every one except the last needs the chat's audio samples, not just its level, so the first piece of work is capturing each chat's stream from PipeWire.

| Option | How it works | Trade-offs |
| --- | --- | --- |
| Band-limited energy | The same level test, but only on roughly 300 Hz to 3.4 kHz, where voice sits. | Cheap: a small filter or FFT. Better against bass-heavy noise, still fooled by tones. The cheapest upgrade to try first. |
| `nnnoiseless` | A Rust port of RNNoise. A small neural network gives a voice probability for each 10 ms frame. | Accurate for speech, pure Rust. Needs 48 kHz mono frames. The likeliest next step after band-limited energy. |
| WebRTC VAD (`webrtc-vad`) | The classic Gaussian-mixture detector, four aggressiveness modes. | Light and proven, less accurate than RNNoise. Wraps C code, which sits badly with the pure-Rust policy in `deny.toml`. |
| Silero VAD (ONNX) | A modern neural detector, the most accurate here. | Needs an ONNX runtime, a heavy dependency for a small daemon. |
| Ask the chat app | Discord and Mumble already know who is speaking (Mumble through its RPC, Discord through its local RPC). | Exact, no audio analysis. Discord's RPC needs an app registration and sign-in, and each chat is its own integration. |

The same detectors could also watch **your own microphone**, so that speaking would send you to a chat without holding a key. Decision 7 keeps that out of 1.0: the talk hotkey is the only trigger, partly because speaker bleed into the microphone would re-trigger it (one of PipeDuck's known failures).

Whichever is chosen should stay behind the same "is this chat speaking" decision in `pam-engine`, with the thresholds still per profile, and should get a property test like the existing hysteresis ones.

## A Windows port

Windows is a non-goal today (see [the design](design.md#non-goals)). This is what it would take. A rough guess is three to six weeks of focused work for a usable build.

**What carries over.** `pam-engine` (ducking, hysteresis, priority) and `pam-config` are pure Rust, and `pam-runtime` is nearly so. The `Graph` trait and the fake graph mean the existing tests still apply. The Kirigami window runs on Windows through Qt.

**Pain points, hardest first:**

1. **Audio backend.** A new `Graph` on WASAPI (the `windows` crate) replaces `pam-pulse`.
   - Per-app volume, mute and peak meters are built in (`ISimpleAudioVolume`, `IAudioMeterInformation`), which is simpler than libpulse.
   - Streams are audio sessions that come and go, so restart and crash recovery need re-testing.
   - Matching by exe name is easier. Discord's "WebRTC VoiceEngine" stream name no longer matters.
   - Muting a chat's microphone per app should work through capture sessions, but it needs a spike (like M0.2) against real Discord and Mumble.
2. **Hotkeys.** `RegisterHotKey` gives no key release, and hold-to-talk needs one. A low-level keyboard hook (`WH_KEYBOARD_LL`) does see releases and would replace both the portal and evdev backends. Anti-cheat can interfere with hooks, and an elevated game will not deliver keys to a normal-rights hook.
3. **Daemon IPC.** `zbus` D-Bus does not exist on Windows, and `pamd`, `pamctl` and the window all use it. Put a transport trait in front, over named pipes or local sockets, keeping the same methods and signals. The largest refactor outside the audio backend.
4. **Service lifecycle.** systemd units, the `.install` hook and the window's start and stop of the service all change. Likely the tray launches `pamd`, or it becomes a Windows service. The "kill anything and nothing stays ducked" guarantees need proving again.
5. **Setup checks.** Most (Plasma shortcut conflicts, PipeWire, the `input` group, the portal) are Linux-only. About a third would be replaced by Windows ones, such as exclusive-mode devices and Windows' own communications ducking.
6. **Paths and config.** `XDG` directories become `%APPDATA%`. Small.
7. **Packaging and CI.** An installer (MSI or winget), a Windows CI runner and a Qt and Kirigami bundle (heavy through KDE's Craft). Code signing and SmartScreen warnings are a recurring cost for small releases.

**Worth knowing.**
- Windows already has "reduce other sounds when communications activity is detected". It is crude. What this adds is explicit priority between chats, a per-chat microphone target and hotkeys.
- Everything validated against real Discord and Mumble so far is Linux-only, so each assumption needs its own spike.

**First step if it is ever started:** a throwaway WASAPI spike that lists sessions, sets a per-app volume and mutes a capture session. That settles whether the core idea works before the IPC and hotkeys are touched. Keep it under `spikes/` like the others.

## Also parked

- Separate virtual devices per role (a non-goal for now).
- Sharing profiles between people (design decision 12).
- Flatpak and Snap support (design decision 8).
