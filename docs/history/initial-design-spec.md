# Priority Audio Mixer: design spec

Dec 20, 2026 · @Bevan Coleman

## Overview

Priority Audio Mixer (working title) is a Plasma-native app for CachyOS that decides which audio matters most: you pick who you talk to with a hotkey, and everything of lower priority ducks automatically. This document is the brief for an implementation agent. Items marked **Unverified** need a spike before anything is built on them (see Build plan).

**The use case.** The author runs a game, background media and two voice chats at once. Mumble carries command and control and has the higher priority. Discord carries squad chat and is the default. Today this is handled with a script that mutes Discord while a key is held. The app replaces that with a configurable, visible system.

**Target environment.** CachyOS (Arch-based), KDE Plasma 6 on Wayland, PipeWire with WirePlumber and pipewire-pulse. Discord and Mumble are the native packages, not Flatpak. GNOME and X11 are out of scope.

### Goals

1. **Roles.** Every audio app is assigned a role: Game, Media (background music) or Voice chat.
2. **Several voice chats at once.** Each chat has a priority. When a higher-priority chat has someone speaking, lower-priority chats duck. In the target setup Mumble outranks Discord.
3. **Talk-target switching.** The microphone goes to exactly one chat at a time. Discord is the default target. A hotkey switches the target to Mumble, either while held or as a toggle, and returns it to Discord on release or on the next press.
4. **Automatic ducking** between chats, the game and media, driven by who is speaking.
5. **Resilience.** Apps starting before or after the daemon, crashing and restarting, and USB audio devices appearing and disappearing never leave the system muted or turned down.
6. **A guided GUI.** Setup is explained in plain language, and every change applies live with no Apply button and no restart.
7. **A setup check** that validates the whole configuration at startup and while running, and raises an alert when something looks wrong.
8. **First-class on CachyOS.** Plasma look and feel, tray icon, native notifications, a systemd user service and a PKGBUILD.

### Non-goals

- Equalizers, effects, noise suppression or recording.
- Windows, macOS, GNOME or X11 support.
- Changing Discord’s or Mumble’s own settings. The app can only read audio streams and set their volume and mute state, so it shows a manual checklist for app-side settings.
- Creating separate virtual devices per role (a possible later feature).

## Concepts and data model

The app is built from six concepts: apps, roles, chats, the talk target, profiles and hotkeys. Everything the GUI shows or changes maps onto one of them.

| Concept | Definition |
| --- | --- |
| App | A user-named group of PipeWire streams found by a matcher, for example “Discord”. An app can own several playback and capture streams at once. |
| Role | What an app is for: `game`, `media` or `chat`. The role decides how the app takes part in ducking. |
| Chat | An app with role `chat`. It has a priority and a talk control (how the app lets its microphone stream be switched on and off). |
| Talk target | The one chat that currently receives your microphone. Exactly one chat is the target at any time. A profile names the default target (Discord in the target setup). |
| Profile | A named set of priorities, duck levels and default target. One profile is active; hotkeys can switch it. |
| Hotkey | A global key with a mode (`hold` or `toggle`) and an action (talk to a chat, mute everything, or switch profile). |

### Matching streams

- A stream is a PipeWire node with media class `Stream/Output/Audio` (playback) or `Stream/Input/Audio` (capture).
- An app has one or more match entries. An entry matches when every field it lists matches. The app matches when any entry matches. Fields: `binary` (`application.process.binary`), `name` (`application.name`), `media` (`media.name`). Each is a case-insensitive regular expression.
- Discord’s voice stream may appear as `WEBRTC VoiceEngine`, so the default Discord entry matches that name as well as `discord` and `vesktop`. This comes from the current muting script; confirm it against live PipeWire properties.
- One stream belongs to at most one app. If two apps match, the first in the list wins and the setup check warns.
- Streams that match no app are left alone and listed in the GUI as “Unassigned” so the user can drag them onto an app.

### Talk target

1. The microphone is shared by all chat apps. The app makes only the target chat’s capture stream audible by muting the capture streams of the other chats.
2. A chat’s talk control is a list. `capture-mute` mutes and unmutes the chat’s capture stream. `mumble-rpc` additionally runs `mumble rpc starttalking` and `stoptalking`. These two commands exist from Mumble 1.3.0; Mumble has no command for whisper or shout.
3. A `talk-to` hotkey can set `rpc = false`. Then the app only unmutes the chat’s capture stream and mutes the others, and the chat’s own key does the transmitting. This is how Mumble whisper and shout on F10 keep working.
4. When no talk hotkey is active, the target is the profile’s default target.

### Hotkeys

- `hold`: pressing activates the action and releasing deactivates it.
- `toggle`: each press flips the action on or off.
- Actions: `talk-to` (set the talk target), `mute-all` (mute every chat’s capture stream), `profile` (activate a profile; in `hold` mode only while held, then the previous profile returns).
- Active holds form a stack. The most recent press wins. Releasing it returns to the one below, and finally to the default.

### Config example

The config is one TOML file at `~/.config/priority-audio-mixer/config.toml` (placeholder name). Only the daemon writes it, atomically (write a temp file, then rename). Changes made in the GUI arrive through the daemon, and hand edits are picked up live. The key mapping below is an example, not a fixed default.

```toml
version = 1
active_profile = "ops"

[[apps]]
id = "discord"
label = "Discord"
role = "chat"
talk_control = ["capture-mute"]
match = [{ binary = "discord|vesktop" }, { name = "webrtc voiceengine" }]

[[apps]]
id = "mumble"
label = "Mumble"
role = "chat"
talk_control = ["capture-mute", "mumble-rpc"]
match = [{ binary = "mumble" }]

[[apps]]
id = "game"
label = "Game"
role = "game"
match = [{ binary = "your-game-binary" }]

[[apps]]
id = "music"
label = "Background music"
role = "media"
match = [{ binary = "spotify|vlc" }]

[[profiles]]
id = "ops"
label = "Command and control"
default_target = "discord"
priority = ["mumble", "discord"]   # highest first; game and media always rank below chats
duck_while_talking = true          # incoming lower-priority chats duck while you transmit
duck = { chat = 0.35, game = 0.30, media = 0.20 }   # starting values, tune in testing

[[profiles]]
id = "casual"
label = "Casual"
default_target = "discord"
priority = ["discord", "mumble"]
duck = { chat = 0.50, game = 0.50, media = 0.35 }

[[hotkeys]]
id = "talk-mumble"
label = "Talk to Mumble"
mode = "hold"
trigger = "F9"                      # preferred trigger; the user confirms it in the Plasma dialog
action = { kind = "talk-to", chat = "mumble", rpc = true }

[[hotkeys]]
id = "whisper-mumble"
label = "Mumble whisper/shout"
mode = "hold"
trigger = "F10"
action = { kind = "talk-to", chat = "mumble", rpc = false }

[[hotkeys]]
id = "casual-mode"
label = "Casual mode"
mode = "toggle"
trigger = ""                        # unbound until the user picks a key
action = { kind = "profile", profile = "casual" }
```

## Behavior

The daemon continuously computes a target gain and a mute state for every stream from three inputs, then applies the result and reads it back. The inputs are who is speaking, which hotkeys are active, and the active profile. Duck levels and fade times below are starting values to tune in testing.

### Ducking rules

1. **Ranking.** Chats rank by the active profile’s `priority` list, highest first. Game ranks below every chat, and Media ranks below Game.
2. **Triggers.** A chat is a trigger while speech is detected on its playback streams, which are the streams you hear. A chat is also a trigger while a `talk-to` hotkey targeting it is active and the profile has `duck_while_talking = true`. Game and Media are never triggers.
3. **Target gain.** For a source S that is not itself a trigger, gain(S) is the lowest duck level, for S’s role, among the active triggers that rank above S. A source is never ducked by a trigger that ranks below it.
4. **Speech detection.** Energy-based detection with hysteresis: the level needed to start speech is higher than the level needed to keep it, and a hold time bridges short pauses. Thresholds are per chat.
5. **Fades.** Gain changes follow a smooth curve. Starting values: attack 80 ms, hold 500 ms, release 700 ms. All three are profile settings.
6. **Base volume.** The applied volume is base × gain, where base is the volume the user last set. If a stream’s volume changes and the app did not cause it, the app takes the new value as the base (observed value divided by the current gain). The user can always move a slider by hand.
7. **Ducking never mutes.** Only the talk logic mutes.
8. **Restore.** Stopping the daemon, disabling the app or deleting a rule restores every base volume. The daemon also writes the ducked streams and their bases to a state file under `$XDG_STATE_HOME`, so a crashed daemon’s successor restores them on start.

### Talk-target rules

1. **Default.** With no talk hotkey active, the target is the profile’s `default_target`. Its capture streams are audible and every other chat’s capture streams are muted.
2. **Hold.** Pressing a `talk-to` hotkey pushes it on the hotkey stack. The target becomes its chat: the chat’s capture streams are unmuted, the others are muted, and if `rpc = true` the app runs `mumble rpc starttalking`. Releasing pops the stack and runs `stoptalking`. The target is then the new stack top, or the default.
3. **Toggle.** Pressing a `toggle` hotkey that is inactive pushes it. Pressing it again removes it from the stack, wherever it sits.
4. **Mute applies to late streams.** A capture stream that appears while a chat should be muted is muted within the same graph event, before it can carry audio.
5. **Target not running.** If the target chat has no matching streams, the hotkey changes nothing audible and the other chats are not muted. A rate-limited notification says the chat is not running.
6. **Read-back.** After every mute, unmute or volume change the daemon reads the value back from PipeWire. A mismatch is retried once, then reported as a finding in the setup check.
7. **Fail-safe.** On daemon start and on clean exit, every chat’s capture mute is recomputed from the default target, never from stale state. A crash cannot leave the default chat muted.
8. **Latency.** A key event should reach a mute change with no audible delay. Measure it in the first spike and record the figure.

### Worked examples (profile `ops`, Mumble above Discord)

| Situation | Discord playback | Mumble playback | Game | Media | Capture streams |
| --- | --- | --- | --- | --- | --- |
| Nobody speaking | base | base | base | base | Discord on, Mumble muted |
| Discord speaking | base | base | 30% | 20% | unchanged |
| Mumble speaking | 35% | base | 30% | 20% | unchanged |
| Mumble and Discord both speaking | 35% | base | 30% | 20% | unchanged |
| F9 held, nobody speaking | 35% | base | 30% | 20% | Mumble on, Discord muted, `starttalking` sent |
| F9 released | base | base | base | base | back to default, `stoptalking` sent |

Percentages are of the user’s own base volume.

## Architecture

One daemon owns the audio graph, the hotkeys and the configuration. The GUI is an optional client that can crash or close without affecting either.

*Diagram: One daemon owns audio and hotkeys; the GUI only talks to it (architecture · daemon, GUI and system services)*

The left column is what the user sees, the middle is the daemon, and the right column holds the system services it uses.

### Components

| Component | Responsibility | Tech |
| --- | --- | --- |
| Daemon (`pamd`) | Owns config, graph client, engine, hotkeys, setup check, tray and notifications. One instance per session. | Rust, no Qt dependency |
| GUI (`pam-gui`) | Kirigami window. Shows state, edits config through D-Bus, never touches PipeWire itself. | Rust, cxx-qt, QML |
| Graph | Registry listener, stream and device tracking, volume and mute writes with read-back, level capture for speech detection. | `pipewire` crate behind a `Graph` trait; libpulse fallback |
| Engine | Pure logic: ducking, talk target, hotkey stack, profile stack. Same inputs always give the same outputs. No I/O. | Plain Rust |
| Hotkeys | Portal session, shortcut binding, Activated and Deactivated events. An evdev backend sits behind the same trait. | `ashpd`; `evdev` |
| Setup check | Runs the validations in the Setup check section and emits findings. | Rust |
| Tray and notifications | StatusNotifierItem tray icon and freedesktop notifications. | `ksni`; zbus |

### Process rules

1. A systemd user unit (`pamd.service`) starts the daemon at login and restarts it on failure.
2. The daemon claims its D-Bus name on start. A second instance exits at once.
3. The GUI is started from the application menu or the tray. If the daemon is not running, the GUI shows a “Daemon not running” banner with a Start button that runs `systemctl --user start pamd.service`.
4. The engine has no PipeWire, D-Bus or portal types. It turns input events into commands. This lets every lifecycle scenario run as a plain unit test with a fake `Graph`.
5. Names such as `pamd`, `pam-gui` and the application ID `org.example.PriorityAudioMixer` are placeholders until the project is named.

## Tech stack

“Verified” means read in documentation or source during research. “Unverified” means plausible but not confirmed, so the first milestone must prove it with a spike (see Build plan).

| Area | Choice | Status | Notes |
| --- | --- | --- | --- |
| Language | Rust, stable toolchain | Verified | Daemon and GUI glue are both Rust. |
| Daemon runtime | `tokio` | Assumed | Needed by `zbus` and `ashpd`; one runtime for D-Bus, portal and timers. |
| GUI toolkit | Qt 6 with Kirigami, QML UI | Verified | KDE’s own Kirigami plus Rust tutorial builds with CMake and Cargo, `QApplication` and `QQmlApplicationEngine`, default style `org.kde.desktop`. |
| Rust to Qt bridge | `cxx-qt` 0.8.1, `cxx-qt-lib` (`qt_full`), `cxx-qt-build` | Verified, risky | Its README says early development, API changes frequently. Pin exact versions. Keep the Rust side of the GUI thin: a D-Bus client model exposed to QML. |
| KDE integration crates | `cxx-kde-frameworks` | Verified, partial | Covers KCrash, KCoreAddons, KI18n only, from git, marked subject to change. Do not depend on it for core features. |
| Audio graph | `pipewire` crate (about 0.9.x) behind a `Graph` trait | Verified, risky | Eleven releases, seven breaking. docs.rs failed to build 0.10.0. Pin the version. Setting node `Props` volume and mute from this crate is **unverified**. |
| Audio fallback | `libpulse` bindings (pipewire-pulse speaks the PulseAudio protocol) | Verified | Per-stream mute works with `pactl set-source-output-mute`, per-stream volume with `set-sink-input-volume`. Implements the same `Graph` trait. |
| Hotkeys, primary | XDG GlobalShortcuts portal via `ashpd` 0.14.3 | Verified API, unverified behavior | The API has `receive_activated` and `receive_deactivated`. Whether Plasma delivers key release reliably on the target machine is **unverified**. |
| Hotkeys, fallback | Raw key events from `/dev/input` (evdev), needs the `input` group | Unverified crate choice | Same approach as the guide: `libinput debug-events` is known to work for this. A Rust `evdev` crate is the likely choice. |
| Mumble control | Run `mumble rpc starttalking` and `stoptalking` as child processes | Verified | Mumble 1.3.0 and later. There is no rpc for whisper or shout, so those stay on Mumble’s own shortcut. |
| IPC | D-Bus session bus via `zbus` | Assumed | Daemon exports a service. GUI and CLI are clients. |
| Tray | `ksni` 0.3.x (StatusNotifierItem) | Verified | The StatusNotifierItem protocol is what Plasma uses. |
| Notifications | freedesktop `org.freedesktop.Notifications` through `zbus` | Assumed | Avoids a KNotification C++ shim. Plasma renders them natively. A shim is the later upgrade if actions or grouping are needed. |
| Config | TOML via `serde` and `toml` | Assumed | Hot-reloaded with `notify` file watching. The GUI edits go through the daemon, not the file. |
| Packaging | PKGBUILD, `.desktop` file, systemd user unit, SVG icon | Assumed | Target is CachyOS and Arch. |
| Build | CMake driving Cargo, `extra-cmake-modules` | Verified | Matches the KDE tutorial. Arch dependencies listed there: `cargo cmake extra-cmake-modules kirigami breeze qqc2-desktop-style`. |

### Reuse of existing projects

PipeDuck (MIT) is a reference for ideas only. The author of this project considers it too new to depend on. Do not copy code. The known failure modes in its README (crash while ducked leaves apps turned down, leftover sinks, mic mode re-triggering on speaker bleed) are written into the lifecycle scenarios below as things this design must avoid.

### Design constraints from the stack

1. The daemon must not link Qt. A GUI toolkit upgrade or cxx-qt breakage must not touch the hotkey and ducking path.
2. Everything that touches PipeWire goes through `Graph`. A second implementation (libpulse) and a fake for tests must satisfy the same trait.
3. Prefer adjusting existing streams’ volume and mute. Do not create virtual sinks or reroute apps unless a spike shows per-stream control is not workable. Rerouting is what leaves leftover sinks behind after a crash.

## GUI mocks and behavior

The wireframes are text so an agent can read them exactly. They show layout and content, not final styling. Build with Kirigami and standard Qt Quick Controls so the app follows the user’s Plasma theme.

### GUI principles

1. **Plain language.** Say “Discord is your squad chat”, not “stream role voice, priority 20”. Technical names appear only in a collapsed Details area.
2. **Everything is live.** There is no Apply, Save or Restart button. Every control change takes effect within one engine tick and is written to config. Undo is offered in a toast for 8 seconds after each change.
3. **Show, then ask.** The main window shows what is playing right now and which app is ducked, so the effect of every setting can be seen.
4. **Test beside the setting.** Each hotkey and each app row has a Test button. Tests run the real engine path, not a simulation.
5. **Problems come to the user.** Findings from the setup check appear as `InlineMessage` banners on the page they belong to, plus a badge on the tray icon.
6. **Daemon is the source of truth.** The GUI never edits the config file. It sends D-Bus calls and redraws from signals, so two GUI windows and the file watcher always agree.

### Window structure

A Kirigami `ApplicationWindow` with a `GlobalDrawer` holding five pages: Now, Apps, Hotkeys, Profiles, Setup check. A header action opens Settings (start at login, notifications, fade times). On a narrow window the drawer collapses to a hamburger menu.

### Mock 1: Now (main page)

```
+--------------------------------------------------------------------+
| [=]  Priority Audio Mixer                  Profile: [ Ops      v ] |
+--------------------------------------------------------------------+
| (i) Mumble is not running. Hold-to-talk for Mumble will do nothing |
|     until it starts.                                  [ Dismiss ]  |
+--------------------------------------------------------------------+
|  TALKING TO: [ Discord (squad) ]  hold F9 for  [ Mumble (command) ]|
|                                                                    |
|  Role        App               Level                 State         |
|  ----------  ----------------  --------------------  ------------ |
|  Voice 2     Mumble            |||||||.........  70%  speaking     |
|  Voice 1     Discord           ||||||||||.....  100%  ducked 35%   |
|  Game        Helldivers 2      |||||||........   72%  ducked 30%   |
|  Media       Spotify           ||||...........   40%  ducked 20%   |
|                                                                    |
|  Other apps (not managed)                                          |
|  Firefox   Steam Notifications                       [ Assign... ] |
+--------------------------------------------------------------------+
| Status: all good                         [ Open Setup check ]      |
+--------------------------------------------------------------------+
```

Behavior:

- Rows are sorted by effective priority, highest first. The order is the order of importance the user set.
- The Level bar shows the current applied volume as a fraction of the base volume. The State column says `speaking`, `ducked NN%`, `muted` or `idle`.
- “Talking to” is a segmented control. Clicking a segment changes the default talk target live. The text after it names the hotkey that switches temporarily.
- Rows appear and disappear as apps start and stop. A row for an app in config that is not running is shown dimmed with the state `not running`.
- “Other apps” lists audio streams that match no role. Assign opens the picker (Mock 3) so a stray app can be classed in two clicks.
- Banners are `InlineMessage` items stacked under the header, most severe first.

### Mock 2: Apps, guided setup

This page answers one question: “Which of my apps is what?” Users drag app cards into role lanes. Chat lanes are ordered: the top lane wins.

```
+--------------------------------------------------------------------+
| Apps         Drag each app to what it is for.                      |
+--------------------------------------------------------------------+
|  Voice chat - higher means more important, it ducks the ones below |
|  +--------------------------------------------------------------+  |
|  | 1  Mumble     command and control          [Test] [ ... ]    |  |
|  | 2  Discord    squad chat, default          [Test] [ ... ]    |  |
|  +--------------------------------------------------------------+  |
|  [ + Add another chat app ]                                        |
|                                                                    |
|  Game    (lowered while anyone talks)                              |
|  +--------------------------------------------------------------+  |
|  |    Helldivers 2                           [Test] [ ... ]    |  |
|  +--------------------------------------------------------------+  |
|                                                                    |
|  Background media    (lowered the most)                           |
|  +--------------------------------------------------------------+  |
|  |    Spotify                                [Test] [ ... ]    |  |
|  +--------------------------------------------------------------+  |
|                                                                    |
|  Not sorted yet: Firefox  Steam                                    |
+--------------------------------------------------------------------+
```

Behavior:

- Dragging a card between lanes or within the chat lane changes the role or rank immediately. The Now page updates in the same moment.
- Each card’s `...` menu: Rename, Set default chat, Details (match rules), Remove.
- **Test** plays a short tone through that app’s stream if it is running, or lowers it for two seconds, so the user hears which app is which. If the app is not running the button is disabled with the tooltip “Start Mumble first”.
- **Add another chat app** opens the picker: a list of running audio apps, plus “Choose from installed apps” which reads `.desktop` files. The first match rules are generated from the app’s reported name and binary.
- **Set default chat** marks the app that receives voice when no hotkey is held. Exactly one chat app is the default.
- **Details** is collapsed by default and shows the generated match rules (app name, binary, media name) as editable text with a live “matches 1 stream now” counter.

### Mock 3: Pick an app

```
+---------------------------------------------+
|  Which app should this be?                  |
|                                             |
|  Playing audio right now                    |
|  ( ) Firefox            playing             |
|  ( ) Steam              silent              |
|  ( ) Discord            already added       |
|                                             |
|  Not running                                |
|  ( ) Choose from installed apps...          |
|                                             |
|  It will be added as:  [ Background media v]|
|                          [ Cancel ] [ Add ] |
+---------------------------------------------+
```

### Mock 4: Hotkeys

```
+--------------------------------------------------------------------+
| Hotkeys      Hold to talk, or press once to turn on and off.       |
+--------------------------------------------------------------------+
|  Name              Key    What it does                  Mode       |
|  -----------------  -----  ----------------------------  --------- |
|  Talk to Mumble     F9    Talk in Mumble, mute Discord   [ Hold  v]|
|  Shout to Mumble    F10   Mumble shout (Mumble's own key) [ Hold v]|
|  Casual mode        --    Switch profile to Casual       [ Toggle v]|
|                                                                    |
|  [ + Add hotkey ]                                                  |
|                                                                    |
|  Selected: Talk to Mumble                                          |
|  Key           [ F9 ]  [ Change... ]   [ Test ]                    |
|  Talk to       [ Mumble v ]                                        |
|  Mode          ( ) Hold    ( ) Toggle                              |
|  While active  [x] Lower other voice chats   [x] Lower game        |
|  Also change profile  [ none v ]                                   |
|  Status        Registered with Plasma.   Release detection: OK     |
+--------------------------------------------------------------------+
```

Behavior:

- **Change...** opens the system shortcut chooser (the portal’s own dialog). The app never reads keys itself for rebinding when the portal is in use.
- **Test** shows a live line: `F9 pressed 0.00s ... released 1.42s`, proving press and release both arrive. It turns red with advice if release never arrives.
- Mode **Hold** means active while the key is down. **Toggle** means each press flips it. A toggle hotkey can also be released-by-timeout only if the user enables that in Details.
- A hotkey that only passes through to another app (for example Mumble’s own F10 shout) is marked “Mumble handles the key” and the daemon only ducks and mutes while it is down. This needs the evdev backend. If it is not available the row shows a warning banner.
- Conflicts (another app or Plasma already uses the key) are reported by the setup check and shown on the row.

### Mock 5: Profiles

```
+--------------------------------------------------------------------+
| Profiles      A profile is a saved mix. Switch any time.           |
+--------------------------------------------------------------------+
|  ( * ) Ops      Mumble first, then Discord                         |
|  (   ) Casual   Everything equal, gentle lowering                  |
|  [ + New profile ]                                                 |
|                                                                    |
|  Ops                                  [ Duplicate ] [ Delete ]     |
|  How much to lower when someone talks                              |
|                           Chat apps    Game     Media              |
|                              35%        30%      20%               |
|                           [====o----] [===o-----] [==o------]      |
|  Speed        Lower quickly   [==o----]  Return slowly [===o---]   |
|  Wait after speech stops      [ 0.5 s ]                            |
|  Voice priority order:  Mumble > Discord        (set on Apps page) |
+--------------------------------------------------------------------+
```

Behavior: sliders apply while being dragged. The slider labels are percentages of the base volume the app is lowered to. The Wait value is the hold time. Switching the selected radio button switches the active profile now.

### Mock 6: Setup check

```
+--------------------------------------------------------------------+
| Setup check                          Last run 12:04   [ Run again ]|
+--------------------------------------------------------------------+
|  [OK]   PipeWire is running                                        |
|  [OK]   Hotkey service found (KDE)                                 |
|  [OK]   F9 registered, release detected                            |
|  [WARN] F10 not registered                                         |
|           Another shortcut uses F10.        [ Choose another key ] |
|  [INFO] Mumble is not running                                      |
|  [ERR]  Discord has two microphone streams, the rules match both   |
|           [ Show streams ]                                         |
|                                                                    |
|  Check these yourself (the app cannot see them)                    |
|  [ ] Mumble: Push-to-talk is enabled                               |
|  [ ] Discord: Input mode is Voice Activity, not Push to Talk       |
+--------------------------------------------------------------------+
```

Each row has a plain-language title, a one-line cause, and one action button when a fix exists. The full list of checks is in the Setup check section below.

### Mock 7: First run wizard

Shown once, and again from Settings on request. Four steps, each skippable, each live.

1. **Welcome.** One sentence on what the app does. Button: Start.
2. **Find your apps.** Lists running audio apps with a role dropdown pre-guessed from the name (Discord and Mumble as voice chat, known game launchers as game, music players as media). The user corrects and confirms.
3. **Order your chats.** A drag list of the chosen chat apps with the caption “Who wins when two people talk at once?”, then a radio list “Which one is your default?”.
4. **Set your hotkeys.** One row per detected chat app with Change... and Test. Finishes with the setup check results.

### Mock 8: Tray and notifications

```
Tray menu
  [dot] Priority Audio Mixer       <- green, amber or red dot = worst finding
  Profile      > Ops / Casual
  Talk to      > Discord / Mumble
  ------------
  Pause ducking (restore volumes)
  Open window
  Setup check (1 warning)
  Quit (stop daemon)

Notifications (rate limited: same text at most once per 60 s)
  "Mumble is not running. F9 did nothing."
  "Microphone unplugged. Chat apps may be silent."
  "Audio service restarted. Volumes were restored."
```

Behavior: left click on the tray icon opens or focuses the window. The tray dot reflects the worst current finding. Pause ducking restores every base volume at once and stops the engine until toggled again.

## Use cases and lifecycle scenarios

These are the cases the design must handle. Each row is a test: the Expected behavior is what the daemon does, and the Acceptance check is how a test proves it with a fake `Graph` or a virtual PipeWire setup.

General rules that apply to every row:

- **Identity, not ids.** PipeWire node ids change on every start. Apps are tracked by match rules, never by id. A stream belongs to a role only through a rule match.
- **Base volume is remembered per stream.** When a stream is lowered the engine records its base volume. When it is released the engine restores the base volume, not a fixed 100%.
- **Fail safe.** Any uncertainty (daemon exit, graph error, lost connection) ends in restoring base volumes and unmuting, never in leaving something quiet.

### A. Apps starting and stopping

| # | Scenario | Expected behavior | Acceptance check |
| --- | --- | --- | --- |
| A1 | Apps already running when the daemon starts | Daemon reads the existing graph, matches streams to roles, and starts with no ducking. If a stream already looks lowered and a state file from a crashed run exists, restore its recorded base volume first. | Start fake graph with Discord at 0.35 and a state file recording base 1.0. After start Discord is 1.0 and the state file is cleared. |
| A2 | App starts after the daemon | New stream appears in the registry, matches a rule, shows on the Now page within 1 s, and is ducked at once if a trigger is active. | Add a Discord stream while Mumble is speaking. Discord is ducked in the next tick. |
| A3 | App has several streams (a browser with many tabs) | Rules can match many streams. All matched streams are treated as one app: lowered and restored together. Speech detection uses the loudest. | Two Firefox streams, both lowered together. Closing one leaves the other correct. |
| A4 | App starts but its stream appears late (Discord joins a call after launch) | The app card shows “running, no audio yet”. No error. Ducking and talk target start working when the stream appears. | Row stays `idle`. No finding is raised. |
| A5 | App closes normally while ducked | Stream disappears. Its state is dropped. Nothing to restore. Remaining apps are recomputed. | Remove ducked stream. No write to a dead node. No error. |
| A6 | App crashes while it was lowering others (chat app dies mid speech) | Its trigger vanishes with its stream. After the hold time and release fade all other apps return to base. | Remove the speaking Mumble stream. Game returns to base after hold plus release. |
| A7 | App crashes while it was itself ducked, then restarts | The new process creates a new stream with a new id. The engine does not carry over a lowered volume it did not set. It reads the new stream’s real volume as the base, and the engine’s own record for the old stream is discarded. | After restart the stream’s base equals its real volume, not the old lowered value. |
| A8 | App restarts and remembers its own volume | Same as A7. External volume is always adopted as the new base. | Set the stream to 0.6 before any trigger. Release returns to 0.6. |
| A9 | App already running but not matching any rule | Shown under “Other apps” with Assign. Never touched by the engine. | The stream’s volume is never written. |
| A10 | Two apps match one rule | Setup check reports an error. The engine uses the first match and warns once. | Finding raised. No oscillation between roles. |

### B. Audio devices appearing and disappearing

| # | Scenario | Expected behavior | Acceptance check |
| --- | --- | --- | --- |
| B1 | USB headset unplugged while apps are running | PipeWire usually moves streams to another device or drops them. The engine reacts to stream add and remove events only. It does not assume streams persist. A notification says “Microphone unplugged” if the default source was lost. | Remove the device’s nodes and streams. No errors. Notification fires once. |
| B2 | USB headset plugged back in | Streams reappear as new nodes. They are re-matched by rule and treated as in A2. Base volume is read fresh. | New stream matches, shows up, ducks correctly. |
| B3 | Default sink changes | The engine tracks streams, not sinks, so ducking continues. If a managed stream’s device changes its volume is re-read and adopted. | Move a stream to another sink. Engine keeps its record. |
| B4 | Default source changes (microphone swapped) | Chat apps’ capture streams move to the new source or are recreated. Talk-target mute is applied to streams, so it continues with the new streams. | Replace the mic. Hold F9. Discord’s new capture stream is muted. |
| B5 | Device unplugged while a hotkey is held | The talk-target logic is based on streams. Held state stays. When the new streams appear the target state is reapplied. When the key is released, all streams are restored. | Hold, remove, add, release. Final state is Discord unmuted. |
| B6 | Bluetooth headset connects slowly or flaps | A burst of add and remove events is coalesced for 300 ms before a recomputation. No notification spam. | 20 add and remove events in 1 s cause at most one recomputation per 300 ms and at most one notification. |

### C. Audio service and daemon failures

| # | Scenario | Expected behavior | Acceptance check |
| --- | --- | --- | --- |
| C1 | PipeWire or WirePlumber restarts | The daemon notices the lost connection, clears its tracking, shows banner “Audio service restarted”, reconnects with backoff (1 s, 2 s, 4 s, up to 15 s), then runs a full rescan. Streams that survived are re-read. No old ids are reused. | Drop the fake graph connection. After reconnect the state matches the new graph. |
| C2 | PipeWire is not running at login | Daemon starts and waits. The setup check reports an error. No crash loop. Starts working when PipeWire appears. | Start with graph unavailable. Daemon stays up and reports the finding. |
| C3 | Daemon exits normally | On exit the engine restores every base volume and unmutes every muted stream. | Send TERM while apps are ducked. All volumes at base. |
| C4 | Daemon crashes or is killed (SIGKILL) | systemd restarts it. On start the state file shows what was lowered or muted, and A1 recovery runs. A watchdog notification explains it. | Kill while Discord is muted. After restart Discord is unmuted. |
| C5 | GUI crashes or is closed | The daemon is unaffected. Hotkeys and ducking carry on. Reopening the GUI redraws from the daemon’s current state. | Kill the GUI. Hold F9. Stream is still muted correctly. |
| C6 | GUI opened with no daemon | Banner “Daemon not running” with a Start button. All controls disabled. | Stop the unit. GUI shows banner within 1 s. |
| C7 | Two GUI windows open | Both update from the same signals. Last change wins, both show it. | Change a role in one. The other redraws. |
| C8 | Config file edited by hand while running | The file watcher reloads, validates, and applies. A reload with an error keeps the old config and shows a banner with the line number. | Write invalid TOML. Daemon keeps running on the old config. |
| C9 | Suspend and resume | On resume the daemon does a full rescan. Held hotkeys are treated as released. | Simulate resume. Any ducked stream is recomputed and no hotkey is stuck. |
| C10 | Logout or shutdown | Same as C3 (the unit stops on session end). | The state file is empty after stop. |

### D. Hotkeys and talk target

| # | Scenario | Expected behavior | Acceptance check |
| --- | --- | --- | --- |
| D1 | Hold F9 (Mumble) when Mumble is running | Mumble transmits (rpc starttalking). Discord’s capture stream is muted. Release stops talking and unmutes Discord. The chat that is talking also ducks lower-priority chat output if the profile says so. | Press then release. Calls are `starttalking` then `stoptalking`. Discord’s mute is 1 then 0. |
| D2 | Hold F9 when Mumble is not running | No mute of Discord. Notification (rate limited). The default target stays active. | Discord remains unmuted and talking works. |
| D3 | Hold F10 (shout) with `rpc=false` | The daemon does not call rpc. Mumble handles the key itself. The daemon mutes Discord and ducks as for F9. | No rpc call. Discord muted while held. |
| D4 | F9 and F10 held together | A stack counts held hotkeys. Discord is muted until both are released. | Press F9, press F10, release F9. Discord still muted. Release F10. Unmuted. |
| D5 | Key release is lost (portal delivers press only) | A watchdog releases a held hotkey after the maximum hold time (default 120 s), and the Hotkeys page shows “release not detected” in the test. The setup check flags the backend as unsuitable for hold mode. | Withhold the release event. State clears at the timeout. |
| D6 | Toggle hotkey | Each press flips. Pressing again restores. State survives a profile switch. A restart of the daemon starts with toggles off. | Two presses end in the original state. |
| D7 | Profile switch while a hotkey is held | The new profile applies at once to current state. The held hotkey is kept in the stack. | Hold F9, switch Ops to Casual. Ducking depths change. Release works. |
| D8 | Target app is switched to Discord as default while Mumble is held | The held hotkey keeps its own target. The default changes for the next release. | Change default during hold. Release restores correctly. |
| D9 | Key pressed while the stream vanishes (target app crashes) | Hold state is kept. The mute and rpc are retried on the new stream. On release the stack empties. | Remove Mumble during hold. Release leaves everything unmuted. |
| D10 | Portal permission denied or dialog dismissed on first run | Hotkeys page shows “Needs permission” with a Retry button. The evdev backend is offered as an alternative with the input-group instructions. | Fake portal returns denied. Finding raised with the action. |
| D11 | Key already used by Plasma or another app | The portal may bind a different key or none. The row shows the key actually bound, and the setup check warns when it differs from the one requested. | Fake portal returns another trigger. Row shows it and a warning. |

### E. Ducking behavior

| # | Scenario | Expected behavior | Acceptance check |
| --- | --- | --- | --- |
| E1 | Two chats speak at once | The higher-ranked chat (Mumble in Ops) stays at base. The lower-ranked (Discord) is ducked to the chat depth. Game and media are ducked by the deeper of the active depths. | Both streams over the threshold. Mumble 1.0, Discord 0.35, game 0.30. |
| E2 | Chat speech is short | A hold time keeps the duck for 500 ms after speech to avoid flutter. Release then fades back over 700 ms. | Speech burst of 200 ms. No release before 500 ms. |
| E3 | The user changes an app’s volume in another tool while ducked | The new volume is adopted as base. Applied level becomes base times the current gain. | Set stream to 0.5 while gain is 0.3. Applied is 0.15 and base is 0.5. |
| E4 | The user mutes an app on purpose | A stream muted by someone else is left alone and not unmuted on release. The engine tracks which mutes it set. | External mute persists after release. |
| E5 | Own voice triggers ducking | Only playback streams of chat apps count as speech triggers, not capture. A talk hotkey is the trigger for the user’s own speech. | Capture activity alone causes no ducking. |
| E6 | Silence and noise | A level threshold plus a minimum duration (150 ms) prevents clicks and notification sounds from ducking. | A 50 ms click does not trigger. |
| E7 | Ducking disabled (Pause) | All volumes return to base within one fade. Triggers are ignored until resumed. | Pause during duck. Base restored. |

### F. Read-back and drift

| # | Scenario | Expected behavior | Acceptance check |
| --- | --- | --- | --- |
| F1 | The write succeeds but the stream does not change (wrong node, read-only, app overrides) | Read-back after 100 ms finds a mismatch. The engine retries once, then raises a finding “Could not control Discord’s volume”. | Fake graph ignores writes. Finding raised after one retry. |
| F2 | An app keeps resetting its own volume (some apps do) | After three mismatches in 10 s the engine stops fighting that stream, raises a finding, and does not spam writes. | Fake graph resets volume. Writes stop after three retries. |

## Setup check

The daemon runs these checks at start, every 30 s in the background, after any graph reconnect, and on demand. Each produces a finding with a severity (`ok`, `info`, `warn`, `error`), a plain-language title, a one-line cause, and optionally one fix action.

| # | Check | Severity when it fails | Fix action offered |
| --- | --- | --- | --- |
| S1 | PipeWire reachable | error | Start `pipewire` and `wireplumber` user units |
| S2 | WirePlumber running | error | Start unit |
| S3 | `pipewire-pulse` running (needed for the libpulse fallback) | warn | Start unit |
| S4 | Portal service available and implements GlobalShortcuts | error if no hotkey backend at all, otherwise warn | Show evdev setup steps |
| S5 | Each hotkey registered, and the bound trigger equals the requested one | warn | Open the portal’s shortcut settings |
| S6 | Release events observed for hold-mode hotkeys (from the last Test or real use) | warn until proven | Offer the evdev backend |
| S7 | evdev backend: user can read `/dev/input` (input group) | error only if a hotkey needs it | Show the one command and say a re-login is needed |
| S8 | Each app rule matches a stream: none (info if app not running, error if the app is running with audio but unmatched), one (ok), many (error) | as listed | Open the app’s Details |
| S9 | Mumble found, and `mumble rpc` works (Mumble must be running) | info if not running, warn if rpc fails | Show “Mumble 1.3.0 or newer needed” |
| S10 | Read-back matches the last write for each managed stream | warn after retry | Show the stream and the cause |
| S11 | No stuck state: ducked or muted with no active trigger for longer than hold plus release plus 5 s | warn | Restore now |
| S12 | Config is valid (ranges, duplicate keys, exactly one default chat, unique ranks, unknown app ids in hotkeys) | error, old config kept | Open the page with the error |
| S13 | Default microphone exists | warn | Open system sound settings |
| S14 | Another ducking tool is running (for example PipeDuck, EasyEffects sidechain) | info | Explain the clash |

**Manual checks.** Some things cannot be read from outside the apps. The page lists them as checkboxes the user ticks, stored in config: Mumble has push-to-talk enabled with the same key, Discord’s input mode is Voice Activity so the muted stream cannot be confused with its own Push to Talk, and the game’s own voice chat (if any) is disabled.

A check result must never block the engine. The engine keeps working unless a finding makes control impossible (S1).

## Daemon D-Bus interface

Bus name `org.example.PriorityAudioMixer1` on the session bus. Object path `/org/example/PriorityAudioMixer1`. Interface `org.example.PriorityAudioMixer1.Control`. Names are placeholders. Property types use D-Bus signatures; complex values travel as `a{sv}` or JSON strings so the interface can grow without a version break. All writes take effect live and persist to config.

### Methods

| Method | Arguments | Returns | Purpose |
| --- | --- | --- | --- |
| `GetState` | none | `a{sv}` | Full snapshot: roles, streams, gains, active triggers, talk target, profile |
| `GetConfig` | none | `s` (TOML text) | Current config |
| `SetApp` | `s id, a{sv} fields` | none | Create or change an app: name, role, rank, match rules, default chat |
| `RemoveApp` | `s id` | none | Delete an app |
| `MoveApp` | `s id, s role, i position` | none | Drag and drop between lanes |
| `SetDefaultChat` | `s id` | none | Which chat receives voice by default |
| `SetHotkey` | `s id, a{sv} fields` | none | Create or change a hotkey: target, mode, rpc flag, ducking flags, optional profile |
| `RemoveHotkey` | `s id` | none | Delete a hotkey |
| `RebindHotkey` | `s id` | none | Open the portal’s chooser |
| `SetProfile` | `s name` | none | Switch the active profile |
| `SetProfileField` | `s profile, s key, v value` | none | Change a duck depth or fade time |
| `SetPaused` | `b paused` | none | Pause ducking and restore base volumes |
| `TestApp` | `s id` | `b started` | Run the app Test |
| `TestHotkey` | `s id` | none | Start the press and release test, reports via `HotkeyTestResult` |
| `RunChecks` | none | none | Run the setup check now |
| `Undo` | `s change_id` | none | Revert a recent change |

### Signals

| Signal | Arguments | When |
| --- | --- | --- |
| `StateChanged` | `a{sv} delta` | Streams, gains or targets changed (rate limited to 20 per second) |
| `ConfigChanged` | `s change_id, s summary` | Any change, so the GUI can offer Undo |
| `FindingsChanged` | `a(ssssss)` | Check results: id, severity, title, cause, action id, subject |
| `HotkeyTestResult` | `s id, d pressed_at, d released_at` | During the Test |
| `Notification` | `s severity, s text` | Mirrors what the daemon sent to the desktop |

### Properties

`ActiveProfile` (s), `TalkTarget` (s), `Paused` (b), `Version` (s), `WorstSeverity` (s).

### Command line

A small CLI (`pamctl`) wraps the same interface for scripting and for testing without the GUI: `status`, `profile NAME`, `talk NAME`, `pause`, `resume`, `check`, `apps`, `set KEY VALUE`. Anything a user can do in the GUI must be doable from `pamctl`.

## Build plan

Several choices rest on unverified claims. Milestone M0 proves or disproves each one before the real build begins. Do not start M1 until the M0 results are written down in the repository.

### M0: Spikes (throwaway code, one small program each)

| Spike | Question | Pass condition | If it fails |
| --- | --- | --- | --- |
| M0.1 Portal press and release | Does Plasma deliver `Activated` and `Deactivated` for F9 and F10 via `ashpd`, promptly, every time? Does the first-run dialog bind the requested key? | 100 of 100 hold cycles report both events, and the release arrives within 50 ms of the real release | Use the evdev backend for hold mode. Portal stays for toggles |
| M0.2 PipeWire volume and mute | Can the `pipewire` crate set per-stream volume and mute and read it back? Do Discord and Mumble honor it? | Writes visible in `wpctl` and audibly effective, read-back matches | Use the libpulse backend as the primary implementation |
| M0.3 Kirigami plus cxx-qt | Does a Kirigami window with a Rust-backed model build and run on CachyOS with current packages? | A window with a live list, built from a clean checkout in one command | Pin older cxx-qt, or write the GUI shell in C++ and keep Rust for the model |
| M0.4 Mumble rpc | Latency and reliability of `mumble rpc starttalking` and `stoptalking`. Is `rpc` a fast enough subprocess? | Median under 50 ms, no lost calls in 200 cycles | Use Mumble’s D-Bus interface directly through `zbus` |
| M0.5 Shared key | Can Mumble’s own F10 shout binding and this app’s F10 hold detection both see the key at the same time? | Both fire | Use a different physical key for the daemon, or require evdev for that hotkey |
| M0.6 Speech detection | Can the app read stream levels (peak) cheaply enough to detect speech on playback streams? | Under 2% of one core at 20 Hz for 6 streams | Use the app’s own talk-state where it exists, or a lower rate |

Write the results in `docs/spikes.md` with exact versions of PipeWire, Plasma, Mumble and Discord.

### Milestones

1. **M1 Engine and fake graph.** Pure Rust engine, `Graph` trait, in-memory fake, config model and validation. All scenarios A to F run as unit tests against the fake. No real audio yet.
2. **M2 Real graph.** The PipeWire (or libpulse) implementation, read-back, state file, fail-safe restore. Command line tool for manual testing. Daemon runs under systemd.
3. **M3 Hotkeys.** Portal backend, evdev backend, hotkey stack, Mumble rpc, talk target. Works from `pamctl`.
4. **M4 D-Bus and setup check.** Full interface, all checks S1 to S14.
5. **M5 GUI.** Now, Apps, Hotkeys, Profiles, Setup check pages, tray, notifications, first-run wizard. Every control live with Undo.
6. **M6 Package and polish.** PKGBUILD, `.desktop`, icon, translations hook, documentation, crash and soak tests.

### Test strategy

- **Unit tests** for the engine with the fake `Graph`: one test per scenario ID in the lifecycle tables (A1 to F2). The test names carry the ID.
- **Property tests** (for example `proptest`): for any sequence of stream add, remove, volume-change and hotkey events, the final state after all triggers end equals the base volumes and no mute set by the engine remains.
- **Integration tests** with virtual null sinks and a headless PipeWire in a container, to cover real node churn. Stream add and remove are driven by `pw-cat` or small test clients.
- **Fault injection:** kill the daemon, restart PipeWire, drop the D-Bus connection, and confirm the recovery rows C1 to C4.
- **GUI tests** using Qt Quick’s test tools against a mock daemon service on a private session bus.
- **Manual checklist** with Discord and Mumble on a real CachyOS machine, run before each release.

### Definition of done for the first release

A user who has Discord, Mumble and one game can: finish the wizard in under three minutes, hold F9 to talk to Mumble with Discord muted, hear Discord lowered when Mumble speaks, unplug and replug a USB headset without a restart, and kill any process (daemon, GUI, Mumble, Discord) without ending up with a muted or lowered app.

## Open questions and assumptions

These need the author’s decision or a spike before or during the build. Where a default is given the implementation should use it until told otherwise.

1. **Name and application ID.** “Priority Audio Mixer”, `pamd`, `pam-gui`, `pamctl` and `org.example.PriorityAudioMixer` are placeholders. Default: keep them until the author names the project.
2. **Key mapping.** Earlier in the project F9 meant general squad chat in Mumble and F10 shout or whisper. This spec’s examples treat Mumble as command and control and Discord as squad chat and default. The mapping is data in config, so it is only an example. Confirm which key does what.
3. **Release events on Plasma.** The portal API provides `Deactivated`, but delivery on the author’s Plasma version is unverified (M0.1). The design supports an evdev fallback for this reason.
4. **Shared F10.** Whether Mumble’s shout binding and the daemon can both receive F10 is unverified (M0.5).
5. **Per-stream control from `pipewire-rs`.** Unverified (M0.2). The `Graph` trait lets libpulse replace it.
6. **External changes policy.** Default in this spec: adopt an app’s own volume change as the new base, and leave external mutes alone. The author may prefer to enforce the daemon’s value.
7. **Own speech as a trigger.** Default: only the talk hotkey counts as the user’s own speech. Microphone voice activity detection could be added later but risks speaker bleed (a known problem in other tools).
8. **Flatpak and Snap apps.** Out of scope. Stream properties differ and match rules would need extending.
9. **Whisper and shout without Mumble’s own binding.** Mumble has no rpc for them. The design leaves the key to Mumble and only reacts. If the author wants the daemon to be the single key owner, that needs a Mumble feature that does not exist today.
10. **More than two chat apps.** The design allows any number with a strict rank order. Equal ranks are not supported, to keep behavior predictable. Confirm this is acceptable.
11. **Speech detection method.** Peak level on playback streams is assumed (M0.6). Some apps may mix remote voices with other audio, so the trigger could fire on notification sounds. The minimum duration and threshold mitigate this.
12. **Settings storage and sharing.** Config is a single TOML file. Export and import for sharing a profile between friends is a later feature.

## Sources

Researched while preparing this spec. Items marked unverified in the text were not confirmed from these pages.

- XDG Desktop Portal, GlobalShortcuts interface: https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html
- `ashpd` crate (GlobalShortcuts API, version 0.14.3): https://docs.rs/ashpd
- KDE bug 498575, BindShortcuts issues in the portal backend: https://bugs.kde.org/show\_bug.cgi?id=498575
- KDE developer tutorial, Kirigami with Rust: https://develop.kde.org/docs/getting-started/kirigami/
- `cxx-qt` (0.8.1, early development): https://github.com/KDAB/cxx-qt
- `cxx-kde-frameworks`: https://github.com/KDE/cxx-kde-frameworks
- `ksni` crate (StatusNotifierItem): https://docs.rs/ksni
- `pipewire` crate: https://docs.rs/pipewire
- `wiremix`, a Rust PipeWire mixer used as a reference: https://github.com/tsowell/wiremix
- Mumble command line and rpc commands (1.3.0 and later): https://www.mumble.info/documentation/
- `libinput debug-events` manual: https://wayland.freedesktop.org/libinput/doc/latest/tools.html
- KGlobalAccel release signal merge request (draft, shipping status unconfirmed): https://invent.kde.org/frameworks/kglobalaccel/-/merge\_requests/41
- PipeDuck, reference only (MIT): https://github.com/ErRusso/pipeduck
- `discord-ducking` (EasyEffects sidechain approach), reference only
- `pw-duck`, the AUR project PipeDuck builds on, reference only
