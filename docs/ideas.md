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

## Also parked

- Separate virtual devices per role (a non-goal for now).
- Sharing profiles between people (design decision 12).
- Flatpak and Snap support (design decision 8).
