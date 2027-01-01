# Priority Audio Mixer: design

Status: **final design v1.0**, 2026-12-20. Supersedes the initial spec, kept in `docs/history/initial-design-spec.md`.

## Overview

Priority Audio Mixer is a Plasma-native app for CachyOS that decides which audio matters most: you pick who you talk to with a hotkey, and everything of lower priority ducks automatically. This document is the design of record. Items marked **Unverified** need a spike before anything is built on them (see Build plan). Section “Decisions” lists what changed from the initial spec and why.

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

The config is one TOML file at `~/.config/priority-audio-mixer/config.toml`. Only the daemon writes it, atomically (write a temp file, then rename). Changes made in the GUI arrive through the daemon, and hand edits are picked up live. The key mapping below is an example, not a fixed default.

```toml
version = 1
active_profile = "ops"
ignored = []                        # programs not to list as "other apps" (the Ignore button)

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
leave_alone = []                   # apps this profile never turns down, e.g. ["game"]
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

# The beep that says where the microphone went. Its pitch is the chat's place in the profile's
# priority list: 880 Hz for the first, 659 Hz for the second, 523 Hz for the rest.
[cues]
enabled = true
volume = 0.3                        # above 0, at most 1
osd = true                          # also show the chat name on Plasma's on-screen display
```

## Behavior

The daemon continuously computes a target gain and a mute state for every stream from three inputs, then applies the result and reads it back. The inputs are who is speaking, which hotkeys are active, and the active profile. Duck levels and fade times below are starting values to tune in testing.

### Ducking rules

1. **Ranking.** Chats rank by the active profile’s `priority` list, highest first. Game ranks below every chat, and Media ranks below Game.
2. **Triggers.** A chat is a trigger while speech is detected on its playback streams, which are the streams you hear. A chat is also a trigger while a `talk-to` hotkey targeting it is active and the profile has `duck_while_talking = true`. Game and Media are never triggers.
3. **Target gain.** For any source S, including a chat that is itself a trigger, gain(S) is the lowest duck level, for S’s role, among the active triggers that rank above S. A source is never ducked by a trigger that ranks below it.
4. **Speech detection.** Energy-based detection with hysteresis: the level needed to start speech is higher than the level needed to keep it, and a hold time bridges short pauses. Thresholds are per chat.
5. **Fades.** Gain changes follow a smooth curve. Starting values: attack 80 ms, hold 500 ms, release 700 ms. All three are profile settings.
6. **Base volume.** The applied volume is base × gain, where base is the volume the user last set. If a stream’s volume changes and the app did not cause it, the app takes the new value as the base, and the applied volume becomes base × gain (scenario E3). The observed value is not divided by the gain, which could push the base above full scale. The user can always move a slider by hand.
   - **Scale.** Volumes in the engine, the config and the GUI use the Plasma slider (Pulse) scale. Backends convert: PipeWire `channelVolumes` is that value cubed.
   - **Restart trap.** WirePlumber restores a restarting app's last volume, which may be a value the engine set while ducking. The engine keeps `last_applied` and `base` per app, and when a new stream of that app appears with a volume equal to `last_applied` (within 0.5%), it adopts the remembered `base` instead. The same record is in the state file, so it survives a daemon crash. Any other value is adopted as the new base (A8).
7. **Ducking never mutes.** Only the talk logic mutes.
8. **Restore.** Stopping the daemon, disabling the app or deleting a rule restores every base volume. The daemon also writes the ducked streams and their bases to a state file under `$XDG_STATE_HOME`, so a crashed daemon’s successor restores them on start.

### Talk-target rules

1. **Default.** With no talk hotkey active, the target is the profile’s `default_target`. Its capture streams are audible and every other chat’s capture streams are muted.
2. **Hold.** Pressing a `talk-to` hotkey pushes it on the hotkey stack. The target becomes its chat: the chat’s capture streams are unmuted, the others are muted, and if `rpc = true` the app runs `mumble rpc starttalking`. Releasing pops the stack and runs `stoptalking`. The target is then the new stack top, or the default.
3. **Toggle.** Pressing a `toggle` hotkey that is inactive pushes it. Pressing it again removes it from the stack, wherever it sits.
4. **Mute applies to late streams.** A capture stream that appears while a chat should be muted is muted within the same graph event, before it can carry audio.
5. **Target not running.** If the target chat has no matching streams (not running, or running but not in a voice channel), the other chats are **still muted**: nobody hears the user, rather than a different chat quietly taking the microphone. A rate-limited notification says the chat is not running, and if the user is then heard speaking, a low falling buzz ("bluut, buuur") plays and finding S16 is raised. A chat the profile leaves alone is never muted by this.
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
| Tray and notifications | Freedesktop notifications from the daemon. The tray icon lives in the **window process** (decided with the owner), as Qt's `SystemTrayIcon` (StatusNotifierItem on Plasma): left click shows or hides the window; the menu has Pause ducking, a profile list and Quit. Closing the window hides it to the tray by default; a Settings switch makes closing quit instead. With no tray available, closing always quits. Only one window runs per session: it claims the bus name `io.github.bevancoleman.PriorityAudioMixer.Window`, and a second launch calls its `Raise` method and exits. | Qt Labs Platform; zbus The window runs a `QApplication` (a small C++ shim, `crates/pam-gui/src/qapp.cpp`, since cxx-qt-lib only wraps `QGuiApplication`): Qt Labs Platform falls back to widgets for the tray, and a plain `QGuiApplication` aborts with "Cannot create a QWidget without QApplication" on a real desktop. Offscreen has no tray, so only a real session shows it. |

### Process rules

1. A systemd user unit (`pamd.service`) starts the daemon at login and restarts it on failure.
2. The daemon claims its D-Bus name on start. A second instance exits at once.
3. The GUI is started from the application menu or the tray. If the daemon is not running, the GUI shows a “Daemon not running” banner with a Start button that runs `systemctl --user start pamd.service`.
4. The engine has no PipeWire, D-Bus or portal types. It turns input events into commands. This lets every lifecycle scenario run as a plain unit test with a fake `Graph`.
5. Names are fixed by Decision 1. Renaming the project later is a search and replace.

## Tech stack

“Verified” means read in documentation or source during research. “Unverified” means plausible but not confirmed, so the first milestone must prove it with a spike (see Build plan).

| Area | Choice | Status | Notes |
| --- | --- | --- | --- |
| Language | Rust, stable toolchain | Verified | Daemon and GUI glue are both Rust. |
| Daemon runtime | `tokio` 1.54 | Assumed | Needed by `zbus` and `ashpd`; one runtime for D-Bus, portal and timers. |
| GUI toolkit | Qt 6 with Kirigami, QML UI | Verified | KDE’s own Kirigami plus Rust tutorial builds with CMake and Cargo, `QApplication` and `QQmlApplicationEngine`, default style `org.kde.desktop`. |
| Rust to Qt bridge | `cxx-qt` 0.10.0, `cxx-qt-lib` (`qt_full`), `cxx-qt-build` | Verified, risky | Its README says early development, API changes frequently. Pin exact versions with `=`; Dependabot bumps them in their own PR, never auto-merged. Keep the Rust side of the GUI thin: a D-Bus client model exposed to QML. |
| KDE integration crates | `cxx-kde-frameworks` | Verified, partial | Covers KCrash, KCoreAddons, KI18n only, from git, marked subject to change. Do not depend on it for core features. |
| Audio graph | `libpulse-binding` 2.30 (primary, see Decisions) or `pipewire` 0.10.1, behind a `Graph` trait | Verified, risky | The `pipewire` crate has had many breaking releases. Pin the version. Setting node `Props` volume and mute from this crate is **unverified**. |
| Audio fallback | `libpulse-binding` 2.30 (pipewire-pulse speaks the PulseAudio protocol) | Verified, spike M0.2 confirmed mute and read-back through this path | Per-stream mute works with `pactl set-source-output-mute`, per-stream volume with `set-sink-input-volume`. Implements the same `Graph` trait. |
| Hotkeys, primary | XDG GlobalShortcuts portal via `ashpd` 0.14 | Verified API, unverified behavior | The API has `receive_activated` and `receive_deactivated`. Whether Plasma delivers key release reliably on the target machine is **unverified**. The portal refuses a program with no app id, so the daemon registers as `io.github.bevancoleman.PriorityAudioMixer` (a hidden desktop file of that name is installed). |
| Hotkeys, fallback | Raw key events from `/dev/input` (evdev), needs the `input` group | Unverified crate choice | Same approach as the guide: `libinput debug-events` is known to work for this. The Rust `evdev` crate (0.13) is the choice. |
| Mumble control | Run `mumble rpc starttalking` and `stoptalking` as child processes | Verified | Mumble 1.3.0 and later. There is no rpc for whisper or shout, so those stay on Mumble’s own shortcut. |
| IPC | D-Bus session bus via `zbus` 6 | Assumed | Daemon exports a service. GUI and CLI are clients. |
| Tray | `ksni` 0.3 (StatusNotifierItem) | Verified | The StatusNotifierItem protocol is what Plasma uses. |
| Notifications | freedesktop `org.freedesktop.Notifications` through `zbus` | Assumed | Avoids a KNotification C++ shim. Plasma renders them natively. A shim is the later upgrade if actions or grouping are needed. |
| Config | TOML via `serde` and `toml` 1.x | Assumed | Hot-reloaded with `notify` 9 file watching. The GUI edits go through the daemon, not the file. |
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

### Requirements from testing the first window

1. **More visual, with drag and drop.** Rows become cards with the app icon, a live level meter that moves with the sound, and the ducked amount drawn as a bar that visibly shrinks. Priority is set by dragging: drag a chat card up or down to reorder voice priority; drag a stray app from "Other apps" onto a role (Voice, Game, Media) to assign it; drag a card to the Talk target to make it the default. Every drop applies live and offers Undo, like all other changes. Keyboard users get the same moves from a context menu (Move up, Move down, Make this a game).
2. **Apps that are set up but not shown.** An "All set-up apps" view lists every app in the config, including ones that are not running and ones that are not in the active profile, with where each is used (which profiles, which role, which priority) and a way to edit or remove it. Dimmed cards on the Now page are only the ones in the active profile.
3. **Profiles can be added, cloned, renamed and deleted** from the window and `pamctl`. The daemon owns this (D-Bus `CreateProfile`, `CloneProfile`, `RenameProfile`, `DeleteProfile`, edited with `toml_edit` so comments survive). It refuses to delete the last profile, and deleting the active one switches to another first. A clone copies priority, ducking and detection settings, and hotkeys that are specific to the profile.
4. **Detecting games** (see "Finding games" below).
5. **Real icons.** Cards show the app's own icon instead of a generic one: the icon named in the app's desktop entry or the stream's `application.icon_name`, and for a Steam game its library icon from Steam's local cache (`appcache/librarycache`). The daemon resolves the name and the GUI loads it from the icon theme or the file, falling back to the role icon, so a missing icon is never an error.

### Finding games

A game does not announce itself to PipeWire, so detection uses several signals, strongest first, and the first that fires gives the stream the `game` role:

1. **Steam**: the stream's process (or an ancestor) has `SteamAppId` or `STEAM_COMPAT_APP_ID` in its environment. Covers Helldivers 2 and any other Steam title, including under Proton, and gives the game's real name from Steam's app manifest.
2. **GameMode**: the process has registered with `gamemoded` (D-Bus `com.feralinteractive.GameMode`), which Lutris, Heroic, Steam launch options and many launchers do.
3. **Wine or Proton**: the stream's binary is `wine*-preloader` or ends in `.exe`. This catches Star Citizen from Lutris or the RSI launcher even when Steam is not involved.
4. **Gamescope**, or a desktop file with `Categories=Game`.
5. **Named rules** for the rest (Minecraft runs as `java`, so it needs a rule on the stream name or the window class, and a launcher such as Prism sets its own).

Real streams showed two things the list above did not cover, now handled. **Flatpak apps** (Minecraft is `com.mojang.Minecraft`) report the app id in `pipewire.access.portal.app_id` and a process id from *inside* the sandbox, which is not a host process. So a sandboxed program is recognised by its Flatpak id (an app made from one is matched by that, never by `java`), its name, icon and `Categories=Game` come from the exported `.desktop` file, and the stream's process id is not looked up. **GeForce NOW** is a Flatpak listed as a game, so it is suggested the same way once it has audio. A Steam app that is not a game (Beem) is still suggested, because Steam launched it, which is why the card says "launched by Steam" and only suggests.

Detection only suggests: a found game appears as a "New game found: Star Citizen. Treat as Game?" card, so a launcher or a browser is never ducked by mistake. What each of these games really reports is checked with the M0.7 spike before the rules are written.

### Window structure

A Kirigami `ApplicationWindow` with a sidebar (a non-modal drawer) that is always on screen and lists the pages: Mixer (the "Now" page of the mocks below), Speech detection, Ducking, Hotkeys, Settings, and Log when it is turned on. It collapses to icons, and the window remembers that. The pages are never hidden behind a menu button, which people did not find.

### Log view (optional)

Users sometimes need to see what the daemon is doing behind the scenes (who started speaking, what was ducked, why a hotkey did nothing). It is **off by default and not in the sidebar**: it appears only after the user turns on "Show the activity log" in Settings, and then as a sixth page, Log.

- The daemon keeps the last 1000 log lines in memory (the same lines it writes to the journal, with time, level and text) and serves them over D-Bus: `GetLog(min_level)` for what is already there, and a `LogLine` signal while a client has asked for it with `WatchLog(true)` (a lease like `WatchLevels`, so nothing is sent when no window shows the log). The GUI never reads the journal or the daemon's stderr, so it works the same for a systemd unit and a terminal run.
- The page is a monospace list that follows the newest line, with a level filter (Info, Warnings, Errors), a search box, Pause scrolling, Copy and Save as file, so a log can be attached to a bug report.
- Lines are plain sentences already (`mumble started speaking (level 0.214)`), which is the point of the existing log wording. Nothing in them is a secret, but the Save as file action says what it includes.
- `pamctl log [--follow] [--level warn]` uses the same calls, so the CLI and the GUI show the same thing.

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

**Voice detection (every number the user may need to tune is here, never only in the config file).** Found in manual testing: keyboard noise on a desk microphone ducked audio at the default thresholds, and fixing it meant editing the config and restarting. The Profiles page therefore has a "Voice detection" section:

```
|  Voice detection                                                   |
|  Mumble   [|||||||||.......|.....]  level while you talk           |
|           quiet ........ start ^ ... keep ^                        |
|  Sensitivity:   Picks up quiet voices [===o-----] Ignores noise    |
|  Ignore sounds shorter than   [ 0.25 s ]                           |
|  [ Tune it for me ]                                                |
```

- A live level meter per chat shows the same peak level the engine sees, with the start and keep thresholds drawn on it. Dragging a threshold applies at once, so the user watches their own voice and typing against the lines.
- **Sensitivity** is one slider that moves start and keep together, keeping their ratio. "Details" shows the two raw values for people who want them. The Ignore-shorter-than value is `speech_min_ms`.
- **Tune it for me** asks the user to stay quiet and type for 5 seconds, then speak for 5 seconds, and sets the thresholds between the two: start at the typing peak with margin, capped below the speech level, and it says so plainly if the two overlap ("your typing is as loud as your voice: move the microphone").
- All of these are per profile and use `SetProfileField`.
- The daemon only streams levels while a window is watching (`WatchLevels`), so there is no cost when the GUI is closed.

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
  Pause the mixer (restore volumes and microphones)
  Open window
  Setup check (1 warning)
  Quit (stop daemon)

Notifications (rate limited: same text at most once per 60 s)
  "Mumble is not running. F9 did nothing."
  "Microphone unplugged. Chat apps may be silent."
  "Audio service restarted. Volumes were restored."
```

Behavior: left click on the tray icon opens or focuses the window. The tray dot reflects the worst current finding. Pause the mixer restores every base volume and every microphone at once and stops the engine (no ducking, no microphone switching, no warnings) until toggled again. It is saved in the config (`paused = true`), so it is still paused after a restart, and the Now page shows a banner while it is.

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
| D2 | Hold F9 when Mumble is not running | Discord is muted anyway, so nobody hears you. Notification (rate limited). If you speak, the warning tone plays (repeating every 15 s while you keep going) and S16 appears. | Nobody is broadcast to by accident; the warning says why. |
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
| S5 | Each hotkey registered, the bound trigger equals the requested one, and events have been seen for it (a bound key that another app owns reports success but never fires, M0.1) | warn | Open the portal’s shortcut settings |
| S6 | Release events observed for hold-mode hotkeys (from the last Test or real use) | warn until proven. A key still down is given 60 s to send its release, so the first hold does not warn | Offer the evdev backend |
| S7 | evdev backend: user can read `/dev/input` (input group) | error only if a hotkey needs it | Show the one command and say a re-login is needed |
| S8 | Each app rule matches a stream: none (info if app not running, error if the app is running with audio but unmatched), one (ok), many (error) | as listed | Open the app’s Details |
| S9 | Mumble found, and `mumble rpc` works (Mumble must be running) | info if not running, warn if rpc fails | Show “Mumble 1.3.0 or newer needed” |
| S10 | Read-back matches the last write for each managed stream | warn after retry | Show the stream and the cause |
| S11 | No stuck state: ducked or muted with no active trigger for longer than hold plus release plus 5 s | warn | Restore now |
| S12 | Config is valid (ranges, duplicate keys, exactly one default chat, unique ranks, unknown app ids in hotkeys) | error, old config kept | Open the page with the error |
| S13 | Default microphone exists | warn | Open system sound settings |
| S14 | Another ducking tool is running (for example PipeDuck, EasyEffects sidechain) | info | Explain the clash |
| S16 | The talk target has no microphone stream (not in a voice channel), so every chat is muted, and the user has been heard speaking (about 0.6 s above the speech start level). The microphone is listened to only while that is the case, and a low falling warning tone plays at the same time (cues must be on) | warn | None. Join the channel or drag another chat onto the microphone card |
| S15 | A chat that should hear the microphone has had its microphone stream muted by something other than this app for more than 6 s, and the user has been heard speaking (about 0.6 s above the speech start level) since. The microphone is listened to only while such a mute lasts, so the desktop's microphone indicator shows only then | warn | Unmute it |
| S17 | One of our hotkeys is on a key that another app also has in Plasma's own list of global shortcuts (`~/.config/kglobalshortcutsrc`). Plasma gives a key to one app, so the one that asked second may never receive it (found in M0.1: Discord held F9). The shortcuts of this app's own section are left out. Keys are compared as chords, so `f9` and `F9` match and `Ctrl+F9` does not. Only Plasma's list is read: another app's own settings, such as Mumble's shortcuts, are not | warn | Open the shortcut settings |

**Manual checks.** Some things cannot be read from outside the apps. The page lists them as checkboxes the user ticks, stored in config: Mumble has push-to-talk enabled with the same key, Discord’s input mode is Voice Activity so the muted stream cannot be confused with its own Push to Talk, and the game’s own voice chat (if any) is disabled.

A check result must never block the engine. The engine keeps working unless a finding makes control impossible (S1).

## Daemon D-Bus interface

Bus name `io.github.bevancoleman.PriorityAudioMixer1` on the session bus. Object path `/io/github/bevancoleman/PriorityAudioMixer1`. Interface `io.github.bevancoleman.PriorityAudioMixer1.Control`. Property types use D-Bus signatures; complex values travel as `a{sv}` or JSON strings so the interface can grow without a version break. All writes take effect live and persist to config.

A second object, `/runner`, implements `org.kde.krunner1` (`Match`, `Actions`, `Run`) so Plasma's search can pause, resume and switch profile. `packaging/desktop/priority-audio-mixer-runner.desktop` tells KRunner where it is. The on-screen message is not on the interface: the daemon calls `org.kde.osdService.showText` on `org.kde.plasmashell` itself when the microphone's target changes, on a throwaway thread, so a missing Plasma costs nothing.

### Methods

| Method | Arguments | Returns | Purpose |
| --- | --- | --- | --- |
| `GetState` | none | `a{sv}` | Full snapshot: roles, streams, gains, active triggers, talk target, profile |
| `GetConfig` | none | `s` (TOML text) | Current config |
| `SetApp` | `s id, a{sv} fields` | none | Create or change an app: name, role, rank, match rules, default chat |
| `RemoveApp` | `s id` | none | Delete an app |
| `MoveApp` | `s id, s role, i position` | none | Drag and drop between lanes |
| `SetDefaultChat` | `s id` | none | Which chat receives voice by default |
| `AddHotkey` | `s form_json` | `s id` | Create a hotkey. The form is `{label, mode, trigger, kind, target, rpc}`; the id is made from the label. An empty `trigger` leaves it unbound |
| `EditHotkey` | `s id, s form_json` | none | Change a hotkey (same form). Refused for an unknown id or a key the daemon cannot parse. The keys are registered again at once |
| `RemoveHotkey` | `s id` | none | Delete a hotkey |
| `RebindHotkey` | `s id` | none | Open the portal’s chooser (not built: the window opens Plasma's shortcut settings instead) |
| `SetProfile` | `s name` | none | Switch the active profile |
| `SetVolume` | `s app, d volume` | none | Set the own volume (0 to 1) of every stream of an app, as a volume mixer would. A ducked app is written at that volume lowered. Nothing is saved. Refused for an app with no stream |
| `LeaveAlone` | `s profile, s app, b leave` | none | Make a profile never turn an app down (and, for a chat, not mute its microphone when the talk target changes). Only the mute-all key still mutes a chat. Refused for an unknown app or profile |
| `SetProfileField` | `s profile, s key, v value` | none | Change a duck depth, fade time or speech threshold (`speech_start`, `speech_keep`, `speech_min_ms`) |
| `WatchLevels` | `b on` | none | Start or stop the `Levels` signal; the daemon only measures for the GUI while it is on |
| `SetPaused` | `b paused` | none | Pause the mixer (no ducking, no microphone switching) and save it, or resume |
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
| `Levels` | `a(sd) peaks` | Peak level per chat, about 10 times a second, only while `WatchLevels(true)` |
| `HotkeyTestResult` | `s id, d pressed_at, d released_at` | During the Test |
| `Notification` | `s severity, s text` | Mirrors what the daemon sent to the desktop |

### Properties

`ActiveProfile` (s), `TalkTarget` (s), `Paused` (b), `Version` (s), `WorstSeverity` (s).

### Command line

A small CLI (`pamctl`) wraps the same interface for scripting and for testing without the GUI: `status`, `profile NAME`, `talk NAME`, `pause`, `resume`, `check`, `apps`, `set KEY VALUE`. Anything a user can do in the GUI must be doable from `pamctl`.

## Build plan

Several choices rest on unverified claims. Milestone M0 proves or disproves each one. Results are written to `docs/spikes.md` with exact versions of PipeWire, Plasma, Mumble and Discord.

**Gating (changed from the initial spec).** M1 touches no real audio, hotkeys or GUI, so it runs in parallel with M0. M2 to M5 do not start until the M0 spike they depend on is recorded: M2 needs M0.2 and M0.6, M3 needs M0.1, M0.4 and M0.5, M5 needs M0.3.

### M0: Spikes (throwaway code, one small program each, kept under `spikes/` and not built in CI)

| Spike | Question | Pass condition | If it fails |
| --- | --- | --- | --- |
| M0.1 Portal press and release | Does Plasma deliver `Activated` and `Deactivated` for F9 and F10 via `ashpd`, promptly, every time? Does the first-run dialog bind the requested key? | 100 of 100 hold cycles report both events, and the release arrives within 50 ms of the real release | Use the evdev backend for hold mode. Portal stays for toggles |
| M0.2 Per-stream volume and mute (**pass**, synthetic) | Can the `pipewire` crate set per-stream volume and mute and read it back? Do Discord and Mumble honor it? Which curve maps Pulse volume to PipeWire linear volume? | Writes visible in `wpctl` and audibly effective, read-back matches | libpulse is the primary backend (already the default) |
| M0.3 Kirigami plus cxx-qt (**pass**) | Does a Kirigami window with a Rust-backed model build and run on CachyOS with current packages? | A window with a live list, built from a clean checkout in one command | Pin older cxx-qt, or write the GUI shell in C++ and keep Rust for the model |
| M0.4 Mumble rpc | Latency and reliability of `mumble rpc starttalking` and `stoptalking` (Mumble 1.5.939 installed). Is a subprocess fast enough? | Median under 50 ms, no lost calls in 200 cycles | Use Mumble's D-Bus interface directly through `zbus` |
| M0.5 Shared key | Can Mumble's own F10 shout binding and this app's F10 hold detection both see the key at the same time? | Both fire | Use a different physical key for the daemon, or require evdev for that hotkey |
| M0.6 Speech detection | Can the app read stream levels (peak) cheaply enough to detect speech on playback streams? | Under 2% of one core at 20 Hz for 6 streams | Use the app's own talk-state where it exists, or a lower rate |
| M0.7 Real stream names | What properties do Discord and Mumble streams really carry (binary, name, media name)? Is `WEBRTC VoiceEngine` right? | Default match rules match exactly one playback and one capture stream per app | Fix the default rules |

Status at 2026-12-20: M0.2, M0.3 and M0.6 pass (M0.2 and M0.6 on synthetic streams), the rest open (see `docs/spikes.md`).

### Milestones

1. **M1 Engine and fake graph.** Pure Rust engine, `Graph` trait, in-memory fake, config model and validation. All scenarios A to F run as unit tests against the fake. No real audio yet.
2. **M2 Real graph.** The libpulse (or PipeWire) implementation, read-back, state file, fail-safe restore. `pamctl` for manual testing. Daemon runs under systemd.
3. **M3 Hotkeys.** Portal backend, evdev backend, hotkey stack, Mumble rpc, talk target. Works from `pamctl`.
4. **M4 D-Bus and setup check.** Full interface, all checks S1 to S14.
5. **M5 GUI.** Now, Apps, Hotkeys, Profiles, Setup check pages, tray, notifications, first-run wizard. Every control live with Undo.
6. **M6 Package and polish.** The pacman repository, translations hook, documentation, crash and soak tests. (The PKGBUILD, systemd unit and release pipeline exist from day one. The `.desktop` file, icon and AppStream metainfo arrive with the GUI in M5.)

### Test strategy

- **Unit tests** for the engine with the fake `Graph`: one test per scenario ID in the lifecycle tables (A1 to F2). The test names carry the ID.
- **Property tests** (`proptest`): for any sequence of stream add, remove, volume-change and hotkey events, the final state after all triggers end equals the base volumes and no mute set by the engine remains. Built: `pam-runtime/src/proptests.rs` runs random sequences of
  stream add and remove, user volume changes, speech, hotkeys and profile switches against `FakeGraph`, then checks every
  stream is back at its base volume and muted exactly as a fresh runtime at rest would have it. `pam-engine`'s `ducking.rs`
  checks `target_gain` (a gain is full or its role's duck level, the top chat is never ducked, an app left alone is never
  ducked, an extra trigger never raises a gain, game and media never trigger). Run more cases with `PROPTEST_CASES=20000 cargo test --release -p pam-runtime proptests`.
  A failing case is saved under `proptest-regressions/` and should be committed.
- **Integration tests** with virtual null sinks and a headless PipeWire in a container, to cover real node churn. Stream add and remove are driven by `pw-cat` or small test clients. They run last in CI; the one that opens a real microphone is run by hand. A failure there means a unit test is missing.
- **Fault injection:** kill the daemon, restart PipeWire, drop the D-Bus connection, and confirm the recovery rows C1 to C4.
- **GUI tests** using Qt Quick's test tools against a mock daemon service on a private session bus.
- **Manual checklist** with Discord and Mumble on a real CachyOS machine, run before each release.

### Definition of done for 1.0

A user who has Discord, Mumble and one game can: finish the wizard in under three minutes, hold F9 to talk to Mumble with Discord muted, hear Discord lowered when Mumble speaks, unplug and replug a USB headset without a restart, and kill any process (daemon, GUI, Mumble, Discord) without ending up with a muted or lowered app. Releases before this are `0.x`.

## Decisions

These resolve the open questions of the initial spec. Reopen any of them by changing this section in a PR.

| # | Topic | Decision |
| --- | --- | --- |
| 1 | Name and IDs | Repository `priority-audio-mixer`. Binaries `pamd`, `pam-gui`, `pamctl`. Application ID `io.github.bevancoleman.PriorityAudioMixer`; D-Bus name is that ID plus `1`. Rename later with one search and replace. |
| 2 | Key mapping | Shipped example: F9 talks to Mumble (command and control), F10 is Mumble's own shout with `rpc = false`. The first-run wizard asks and writes the user's choice. The mapping is data, not code. |
| 3 | Release events on Plasma | Portal is the primary backend. Hold mode is enabled for a hotkey only after release events have been observed (S6). Otherwise the evdev backend is offered. Decided by M0.1: release events arrived 100 of 100 times, median 0 ms behind evdev. |
| 4 | Shared F10 | Decided by M0.5: a portal-registered key is taken exclusively, so Mumble's own binding on it stopped working. The passive evdev reader left it working. Pass-through keys (`rpc = false`) use the evdev backend, and the setup check says so when evdev is not available (the `input` group). |
| 5 | First real Graph backend | **libpulse first.** Spike M0.2 showed mute and read-back work through pipewire-pulse. The `pipewire` crate backend is built only if the spike shows it is better (lower latency, native peak levels). Both sit behind `Graph`. |
| 6 | External changes | As in the Ducking rules: adopt an app's own volume change as the new base, leave external mutes alone. |
| 7 | Own speech as trigger | Only the talk hotkey. Microphone voice detection is out of 1.0. |
| 8 | Flatpak and Snap | Out of scope for 1.0. |
| 9 | Whisper and shout | The key stays with Mumble. The daemon only reacts. |
| 10 | Many chats | Any number, strict rank order, no ties. |
| 11 | Speech detection | Peak level with hysteresis and 150 ms minimum duration, tuned in M0.6. |
| 12 | Profile sharing | Later feature, not in 1.0. |
| 13 | Spike gating | M1 may run in parallel with M0. M2 onward waits for the spike it depends on. |
| 14 | License | `MIT OR Apache-2.0`. |
| 15 | Volume scale | Plasma slider (Pulse) scale in engine, config and GUI. Backends convert (cubic for PipeWire). |
| 16 | Platform | x86_64 Linux only for 1.0 (CachyOS and Arch). Arch packages are built from source by `makepkg`, so CachyOS's optimised flags apply on the user's machine. |

## Engineering

### Repository layout

```
Cargo.toml                 workspace, shared versions, lints, profiles
crates/pam-engine/         pure logic, no I/O (M1)
crates/pam-config/         config model, TOML, validation (M1)
crates/pam-graph/          Graph trait, fake, libpulse backend (M1, M2)
crates/pam-hotkeys/        portal and evdev backends (M3)
crates/pamd/               daemon binary
crates/pamctl/             CLI binary
gui/                       Kirigami and cxx-qt app, built by CMake (M5), not a default workspace member
spikes/                    throwaway M0 programs, not built in CI
packaging/                 PKGBUILD, systemd unit, .desktop, icon, metainfo
docs/                      design.md, spikes.md, history/
```

Crates are added when their milestone starts, not before. The first commit has `pam-engine`, `pamd` and `pamctl` as buildable stubs so the pipeline is real from day one.

### Rust conventions

- Edition 2024, stable toolchain, `rust-version` set in the workspace and checked in CI.
- Shared dependency versions live in `[workspace.dependencies]`. Crates inherit them.
- `unsafe_code = "forbid"` everywhere except the GUI bridge crate, where it is `deny` with documented exceptions.
- Clippy `all` and `pedantic` as warnings, warnings are errors in CI. `rustfmt` default style.
- `Cargo.lock` is committed. CI uses `--locked`.
- Errors: `thiserror` in libraries, `anyhow` only in binaries. Logging: `tracing`, journald-friendly output under systemd.

### Branching and commits

- `main` is protected by a ruleset: pull request required, the `ci-success` check must pass, linear history, no force push, no deletion. Squash merge only, branches deleted on merge.
- Conventional Commits (`feat:`, `fix:`, `docs:`, `chore:`, `feat!:` for breaking). The pull request title is checked, because the squash commit takes it. Release notes and versions come from these.

### Dependency and supply-chain policy

- **Dependabot** watches `cargo` and `github-actions`, weekly, grouped. Security updates are on.
- Patch and minor updates auto-merge once CI passes. Major updates need a human. `cxx-qt*` and `pipewire` crates are excluded from auto-merge because they break between minor releases.
- **GitHub Actions are pinned to full commit SHAs** with the version in a comment. Dependabot keeps them current. Workflow permissions default to read-only and are widened per job.
- `cargo-deny` checks advisories, licenses (allow-list compatible with `MIT OR Apache-2.0`), bans and sources on every PR and daily.
- CodeQL scans workflow files on pull requests and on `main`, and Rust on `main` and weekly (not `spikes/`). Secret scanning and push protection are on. Vulnerability reports go through GitHub private reporting (`SECURITY.md`).

### CI

`ci.yml` runs on pull requests and pushes to `main`, in three stages. A stage starts only if the one before it passed, so failures show early:

1. Quick checks: `fmt`, `quality`, `duplication`.
2. Unit tests and lint: `clippy`, `test`, `doc`, `deny`, `gui` (QML tests first, then the window and the daemon's tests on Arch).
3. Integration, always last: `pkgbuild` (builds the Arch package and a signed repository), `gui-integration` (opens every page of the built window) and `pipewire` (the daemon and its backend against a private audio server, `scripts/pipewire-tests.sh`). A failing integration test points at a gap in the unit tests, so it gets a unit test as well as a fix.

`ci-success` aggregates them and is the single required check. `pkgbuild` runs on a pull request only when packaging, dependency, build-script or workflow files change; it skips the package's tests, which stage 2 ran. The coverage jobs run on `main` only. Caches are saved only from `main`, so they fit the repository limit. `deny.yml` checks advisories daily. Jobs run on `ubuntu-latest`, and the Arch jobs in an `archlinux` container.

### Release pipeline

1. Merging conventional commits to `main` makes `release-please` open or update a release pull request that bumps the version in `Cargo.toml` and the PKGBUILD, and edits `CHANGELOG.md`. A follow-up job refreshes `Cargo.lock` on the release branch, because release-please cannot update workspace crates in it.
2. Merging that pull request creates the tag and GitHub release. In the same workflow run, build jobs produce: a source tarball, a statically described `x86_64` binary tarball of `pamd` and `pamctl`, and an Arch package built with `makepkg` in an `archlinux` container.
3. Every artifact gets a SHA-256 checksum file and a build provenance attestation (`gh attestation verify` works on them). The PKGBUILD attached to the release has its checksum filled in.
4. The packages are then signed and published as a pacman repository on a fixed GitHub release tagged `pacman-repo`, so `pacman -Syu` upgrades users ([packaging.md](packaging.md)).
5. Until the 1.0 definition of done is met, versions stay `0.x` and releases are marked pre-release.

Note on tokens: pull requests and tags created with the default `GITHUB_TOKEN` do not trigger other workflows. The release workflow therefore builds in the same run, and the release pull request needs CI. Set the repository secret `RELEASE_PLEASE_TOKEN` (a fine-grained token with contents and pull-request write) so CI runs on it. Without the secret the pipeline still works, but the release pull request must be merged by an admin bypassing the required check.

### Packaging

- `PKGBUILD` in `packaging/arch/`, building from the tagged source tarball, installing binaries, the systemd user unit and the license files (`.desktop`, icon and AppStream metainfo join in M5). Depends on `pipewire-pulse`, `libpulse`; optional depends `mumble`, `discord`.
- Systemd user unit `pamd.service` (`Type=notify` later, `Restart=on-failure`, `WantedBy=default.target`, ordered after `pipewire.service`). The package ships a preset-free unit; users run `systemctl --user enable --now pamd.service`.

## Sources

Researched while preparing this spec. Items marked unverified in the text were not confirmed from these pages.

- XDG Desktop Portal, GlobalShortcuts interface: https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html
- `ashpd` crate (GlobalShortcuts API, version 0.14): https://docs.rs/ashpd
- KDE bug 498575, BindShortcuts issues in the portal backend: https://bugs.kde.org/show\_bug.cgi?id=498575
- KDE developer tutorial, Kirigami with Rust: https://develop.kde.org/docs/getting-started/kirigami/
- `cxx-qt` (0.10, early development): https://github.com/KDAB/cxx-qt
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
