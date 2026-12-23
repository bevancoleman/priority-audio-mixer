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
| Ask the chat app | Discord and Mumble already know who is speaking (Mumble through a client plugin, Discord through its local RPC). | Exact, no audio analysis. Discord's RPC needs an app registration and sign-in, and each chat is its own integration. |

### How a neural detector would fit with native PipeWire

The detectors that need samples depend on the PipeWire-native work below. The flow would be:

1. **Tap each chat's audio.** For every chat, the daemon opens a passive capture stream on that chat's playback stream. A second client can listen to an app's output without changing where it goes (`pw-record --target <node>` appears to do this, to be confirmed in a spike). The stream asks for 48 kHz mono float and PipeWire resamples and downmixes. It exists only while the chat has a stream playing, so an idle Discord costs nothing.
2. **Detect on a worker thread.** `nnnoiseless` takes 10 ms frames of 480 samples and returns a voice probability for each. The stream callback only hands frames over and never blocks.
3. **Turn probability into "speaking".** The existing hysteresis keeps its shape but runs on the probability instead of the peak. `speech_start` and `speech_keep` become probability thresholds, and `speech_min_ms` works as it does now. A per-profile setting chooses the detector, and the level-based one stays as the fallback.
4. **Leave the engine alone.** It still receives "chat X is speaking, yes or no" each tick. The fake graph supplies that in tests, so its property tests do not change.
5. **Your own microphone** could use the same tap (see below).

Things to watch:

- **Ducking feeding back into detection.** Per-stream volume is applied at the app's own node. A tap there hears a ducked chat as quieter, and at 20% the detector could flap. Dividing by the gain we applied fixes it. With virtual role sinks the ducking happens after the tap point and the problem goes away, which is another reason to build the sinks first.
- **Cost.** RNNoise is light, but one detector runs per active chat. Measure it in the spike.
- **Latency.** One 10 ms frame plus the hysteresis delay, about what the minimum duration already adds.
- **Privacy.** The audio is processed in memory, never stored or sent anywhere. The docs should say so plainly, since the app would be listening to call audio.

A good first spike: tap Discord's playback stream and print the voice probability during a call. Real speech should score high and pings and music low.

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

## Using voice detection to make ducking dependable and easy to set up

Today every chat needs its speech levels tuned by hand (`speech_start`, `speech_keep`, `pamctl tune`), and they go stale whenever someone changes a volume slider in the chat. A voice detector that works on the sound itself (see the options above) could remove most of that.

- **Nothing to tune.** A voice probability does not depend on how loud the chat is. Thresholds on the probability would be the same for every chat, and turning a friend up in Discord would no longer break ducking.
- **Adaptive levels, if the level detector stays.** Track each chat's noise floor and set the start level a margin above it, so it follows the volume sliders.
- **Detection health checks.** A chat that is "speaking" for minutes on end (the threshold is too low and everything is ducked all the time), or that carries sound but never triggers (too high), is a setup problem the app can see. Report it as a setup check with a fix, the way S6 and S16 do, instead of leaving the user to wonder why ducking feels wrong.
- **A "test my setup" step** in the wizard: ask for a few words, confirm each chat's incoming stream is matched and heard, and that muting its microphone works.

Most of this needs the native PipeWire taps described below. The health checks need only the existing levels, so they could come first.

## Upgrading chats that have weak noise handling

The idea is to clean the microphone before the chat app sees it, so keyboard clicks and breathing never reach Mumble or anyone else, whatever the app does. Two facts change the picture:

- **Mumble already has RNNoise.** The installed Mumble 1.5.939 offers "RNNoise" (and "Speex and RNNoise together") as its noise suppression. Before building anything, check its settings: if the complaint is clicks and breath getting through, RNNoise plus a signal-to-noise voice-activity mode is the first thing to try.
- **The pieces exist and are packaged.** `noise-suppression-for-voice` (an RNNoise plugin for PipeWire's filter chain) and EasyEffects (gate, denoise, equaliser) are both in the Arch repositories.

Options, cheapest first:

1. **Recognise and document it.** A setup check that notices a denoised microphone source (a filter-chain, EasyEffects or NoiseTorch source) and tells the user which chats are still pointed at the raw microphone. A recipe in `docs/chat-setup.md` for a filter-chain snippet. No audio in `pamd` at all, and a crash of the daemon cannot take the microphone away.
2. **Generate the filter-chain for them.** One button writes a PipeWire configuration snippet that makes a "Clean microphone" source (RNNoise, optionally gated on its voice probability so breaths between words are silenced). The user picks that source in each chat once. It runs inside PipeWire, not in `pamd`.
3. **Do it inside `pamd`.** A virtual source made by the daemon, with `nnnoiseless` in the middle. It would let the same voice probability drive ducking and gate the microphone together. But a daemon-owned source disappears when the daemon dies, and an app whose input vanishes can end up silent. That breaks the promise that killing anything leaves nothing broken, and it makes the mixer a noise-suppression product, which `design.md` lists as a non-goal.

My view: option 1 is worth doing, 2 if users ask, and 3 only if the failure case can be made safe. Option 1 and the Mumble settings check cost almost nothing.

## Better integration

Ideas for fitting into the desktop and the apps around it. The ones marked **wanted** are the ones the maintainer would like first.

- **Mumble talking state (considered, not started).** Mumble knows who is talking, and the daemon could use that instead of guessing from the stream's level, which would remove false triggers from pings and music. `mumble rpc` cannot do it: it only sends commands (mute, unmute, deafen, undeafen, start and stop talking) and reports nothing back. The way in is Mumble's plugin API, whose `mumble_onUserTalkingStateChanged` callback fires when any user starts or stops talking. That means a small native plugin (a Rust `cdylib` with the C interface from `MumblePlugin.h`) that the user installs into Mumble's plugins folder, and that tells the daemon over a local socket. The daemon would use it beside the level detector, as an opt-in per chat, so a chat without it still works. It needs testing inside real Mumble, so decide whether the extra install step is worth it first. The maintainer chose to keep the level threshold for now.
- **Plasma integration (wanted).**
  - A Plasma on-screen display when the microphone moves to another chat.
  - Desktop-file actions, so right-clicking the launcher offers "Casual mode" and "Pause".
  - A KRunner entry for the same actions.
  - Handling the mic mute key (`XF86AudioMicMute`) and headset mute buttons.
  - A native Plasma widget showing who is speaking and who has the microphone, lighter than the tray icon.
- **Switch profile when a game starts.** Feral GameMode announces game start and stop over D-Bus, and Steam, Lutris and Heroic expose what is running. A rule such as "Star Citizen starts, so use Ops" would remove the need for a hotkey.
- **Speaking state from Discord.** Discord's local RPC needs an app registration and sign-in. A small Vencord or Vesktop plugin could expose speaking state and mute over a local socket instead. One piece of code per chat app.
- **Control from outside.** The D-Bus interface and `pamctl` already exist, so this is mostly documentation: a Stream Deck, an OBS scene change or Home Assistant switching profile or pausing the mixer.
- **Start with the session.** A one-click "start at login" in Settings, and the window offering to start the service on first run if it is off.

## PipeWire-native features

Today the daemon talks to PipeWire through its PulseAudio compatibility layer (`pam-pulse`, design decision 5). That works and is tested, but the `pipewire` crate would allow more. These are the options, in order of effort.

**Event-driven graph and native volume.** Instead of polling for streams and volumes, subscribe to the registry and to node parameter changes, and set volume and mute as node properties. Streams appear and disappear as events, an app changing its own volume is seen at once, and the dependency on `pipewire-pulse` goes away. Moderate work, no change to behaviour. It fits behind the existing `Graph` trait.

**Native level meters and samples.** PipeWire has no ready-made peak value, so levels still come from capturing the stream. Doing it natively lowers latency and, more usefully, hands the daemon the actual samples. That is what the better speech detectors above need, so the two features belong together.

**Virtual sinks per role.** Create nodes such as "PAM Chat", "PAM Games" and "PAM Media", route each app's streams to the one for its role, and duck by moving one fader per role instead of every app's volume.

- *Gains:* an app's own volume is never touched, which removes the whole "stream comes back at the ducked volume" trap. Browsers and games with many streams become one control. Apps that reopen their stream are handled by routing rather than matching. It also opens the door to one "Games" fader in other tools.
- *Costs:* moving a stream to another sink can click or glitch. The loopback adds some latency, about a quantum. Apps that pick their own output device, Wine and Proton games, and Bluetooth headsets all need testing. The extra devices show up in every other volume control.
- *Biggest risk:* leftover devices after a crash, one of PipeDuck's known failures. Nodes created by the daemon's own connection should be removed by PipeWire when it disconnects, which would make a crash safe, but this must be proven in a spike before anything is built. This is why design decision 5 and the non-goals keep it as a possible later feature.

**Smooth ducking in the graph.** The wish is smooth fades without polling. The risk is losing features, so this has a list of things it must keep:

- the speech settings per profile (`speech_start`, `speech_keep`, `speech_min_ms`), tunable live. A plain sidechain compressor only has attack and release times;
- ducking from your own talk key (`duck_while_talking`), which no audio level can trigger;
- strict ranking across any number of chats, the deepest active depth winning, `leave_alone` and live profile switching;
- "kill anything and nothing stays lowered";
- the engine's property tests and fake graph, and the gains the window and the log report;
- a Windows port that does not have to rebuild all of this.

The design that keeps them is a split. The engine stays the only place that decides: it detects speech, ranks the chats and works out each role's target gain. The graph only smooths: a gain stage per role ramps toward the target the daemon sets, at audio rate. Run each gain stage as a node owned by the daemon's own connection, so that if the daemon dies the node goes away and WirePlumber should reroute its streams to the default output at full volume. That has to be proven in a spike. The engine keeps its tests, and the gain stage gets its own small test for the ramp shape and for failing open.

It needs the virtual sinks above, so it carries the same costs: an app that picks its own output device, or a Wine or Proton game, would not be ducked.

My order would be: event-driven graph first, then native samples when a better speech detector is wanted, then virtual sinks, with the graph-side gain stage on top, if the "app volume gets disturbed" problems turn out to matter in real use.

## Watching: Discord's Rust client

Discord announced on 4 November 2026 that it is rebuilding its clients on a shared Rust core, with the desktop interface on GPUI (Zed's UI framework) instead of Electron ("Phoenix"). Early access began in December for Nitro subscribers, Linux included. No date is given for a general release, and it is unclear whether Electron keeps shipping alongside it. The press coverage says nothing about the audio stack, stream or process names, local RPC, or Wayland shortcuts, so none of this is verified against the app.

Where it could break this app, most serious first:

1. **Microphone mute.** `capture-mute` works on Discord's capture stream. If the new client opens its microphone differently, muting Discord while you talk to Mumble could stop working. This is the one that matters during a call.
2. **Stream matching.** The Discord rule is `binary = "discord|vesktop"` plus the stream name `webrtc voiceengine`, both checked against the current client. A new audio engine could use other names, and Discord would then appear under "Other apps playing sound" and not be ducked. The fix is adding the new names to the rule.
3. **Speaking detection** is by level, so it keeps working once the stream is matched.
4. Discord's own push-to-talk bugs reported in early access are Discord's, and do not affect us unless a Discord key is what you talk with.

When someone has the new client: run `pamctl apps`, look at the "Other apps playing sound" row while a call is going, check that the microphone mute works (`docs/testing.md`), then update the match rule and `docs/chat-setup.md`.

## Also parked

- Separate virtual devices per role (a non-goal for now).
- Sharing profiles between people (design decision 12).
- Flatpak and Snap support (design decision 8).
