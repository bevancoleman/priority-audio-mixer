# Manual test guide

What can be tried today with real apps. The automated tests cover the logic and the real
audio server with a throw-away null sink (`cargo test --workspace`, and
`cargo test -p pam-pulse -p pamd -- --ignored --test-threads=1` for the live ones). This guide
is for the parts only a person at the keyboard can check: real Mumble and Discord, real keys,
real devices.

Nothing here needs a GUI yet. The daemon is configured by a file and reports in its log.

## Setup

### 1. Build and run the daemon

```
cargo build --release
mkdir -p ~/.config/priority-audio-mixer
cp crates/pam-config/default.toml ~/.config/priority-audio-mixer/config.toml
./target/release/pamd --check          # validates the config and exits
RUST_LOG=info ./target/release/pamd    # runs in the foreground, Ctrl-C to stop
```

Edit `~/.config/priority-audio-mixer/config.toml` first:

- Set the **game** rule to your game's process name (`ps -e | less`), or leave it and ignore the
  game rows below.
- Set the **music** rule to a player you have (`vlc`, `spotify`, or `firefox` for a browser tab).
- The Mumble rule matches on the stream name `Mumble`. The Discord rule is a guess until M0.7.

**Heads up about the default target.** The default config sends your microphone to Discord
(`default_target = "discord"`). While a Discord call is active and matched, **Mumble's
microphone is muted** unless you hold F9, and the log says so. That is the feature, but expect
it. With no Discord call running nothing is muted. To test Mumble alone, set `default_target =
"mumble"` in the `ops` profile.

Stopping the daemon (Ctrl-C or `kill`) restores every volume and microphone. Edits to the config file apply
while it runs (the log says `config reloaded`). A broken edit is refused and the old config
keeps running. Changes to hotkeys still need a restart.

### 2. A local Mumble server (so nothing touches a real server)

```
sudo pacman -S mumble-server        # once
./scripts/dev-mumble-server.sh      # leave running; Ctrl-C to stop
```

In Mumble: Server > Connect > Add New, address `127.0.0.1`, port `64738`, any user name.

To hear Mumble speech **without a second person**, turn on Mumble's local loopback: Settings >
Audio Output > Loopback > **Local**, then talk. Your own voice comes back as a Mumble playback
stream, which is exactly what the daemon watches. (Turn it off afterwards.)

Set Mumble's transmit mode to **Push To Talk** for the hotkey tests, so `starttalking` has an
effect.

### 3. What you will see in the log

| Line | Meaning |
| --- | --- |
| ``` `mumble` started speaking ``` / ``` stopped speaking ``` | Speech detected on a chat's playback streams |
| ``` `music` ducked to 20% ``` / ``` `music` released to full ``` | The decision, before the fade |
| ``` talk target is now `mumble` ``` | A talk hotkey changed the target |
| ``` microphone of `discord` muted ``` / ``` unmuted ``` | Capture mute for the talk target |
| ``` `mumble` is not running ``` | You pressed a talk key for a chat with no microphone stream |
| `hotkeys registered portal=[...] evdev=[...]` | Which backend took which key, and what the portal says it bound |

`RUST_LOG=debug` adds detail.

## Tests

Tick each as you go. "Expected" is what should happen; anything else is a bug worth telling me
about, with the log.

### Ducking

| # | Do | Expected |
| --- | --- | --- |
| T1 | Play music. Start the daemon. Talk with Mumble loopback on. | Log shows `mumble started speaking` and `music ducked to 20%`. Music is clearly quieter within about a quarter of a second. |
| T2 | Stop talking. | About half a second of hold, then music fades back up over about 0.7 s. Log shows `stopped speaking` then `released to full`. No "flutter" if you pause briefly mid-sentence. |
| T3 | Make a short click or tap the desk near the mic. | No ducking (spike E6: clicks under 150 ms are ignored). |
| T4 | While music is ducked, move the music app's volume slider in Plasma. | The new slider value becomes the base. When the speech ends music returns to **that** value, not the old one (E3). |
| T5 | Play music at 50% in its own volume control, then talk. | Ducks to 20% **of 50%** (10% of full), and returns to 50% (base volume is remembered). |
| T6 | Two chats at once (Mumble loopback and a Discord call), if you can. | The higher-priority chat (Mumble in `ops`) stays full, Discord drops to 35%, music and game drop to the deeper level (E1). |

**If typing or room noise ducks your audio**, tune the speech detector in the profile
. The log shows the level that started each speech:

```
speech_start = 0.05    # raise (default 0.12) so only louder sounds count
speech_keep = 0.02     # raise (for example 0.05) so noise does not hold speech open; not above speech_start
speech_min_ms = 150    # raise (for example 300) to ignore longer noises such as keystrokes
```

### Stopping and crashing

| # | Do | Expected |
| --- | --- | --- |
| T7 | While music is ducked, press Ctrl-C (or `kill <pamd pid>`). | Music returns to full immediately. `~/.local/state/priority-audio-mixer/state.json` lists no lowered apps. |
| T8 | While music is ducked, `kill -9 <pamd pid>`. Music stays quiet. Start `pamd` again (with nobody talking). | Log says it is repairing a previous run. Music returns to its old base volume (A1, C4). |
| T9 | Close the music app while ducked, reopen it. | It comes back at its own volume, not stuck ducked (A7). |
| T10 | Quit Mumble while it is speaking (loopback on). | Music recovers after the hold and fade (A6). |

### Audio service and devices

| # | Do | Expected |
| --- | --- | --- |
| T11 | `systemctl --user restart pipewire pipewire-pulse wireplumber` with the daemon running. | The daemon stays up and ducking works again afterwards. Nothing is left quiet (C1). |
| T12 | Start the daemon with PipeWire stopped (`systemctl --user stop pipewire pipewire-pulse wireplumber`), then start PipeWire. | The daemon waits and starts working when PipeWire returns (C2). |
| T13 | Unplug and replug your headset while music plays. | No crash. After replugging, ducking works again (B1, B2). |

### Hotkeys

For these, connect Mumble to the local server. The default config has **F9 = talk to Mumble**
(portal). It also has "Talk to Mumble, with Mumble's own whisper key" with no key: for T14 and
T18 to T19 and T46, give it **F10** on the Hotkeys page first (evdev, so Mumble keeps the key, and
the daemon does not call rpc).

| # | Do | Expected |
| --- | --- | --- |
| T14 | Start the daemon and watch for `hotkeys registered`. Plasma may show a shortcut dialog the first time: accept it. | `portal=[...F9...]`, and `evdev=[...F10...]` once the whisper hotkey has F10, and `keyboards=` is 1 or more. |
| T15 | Hold F9 (Mumble in Push To Talk). | Log: `talk target is now mumble`. Mumble shows you transmitting (the talk icon lights, and a second client or the server log sees you). Release: it stops. |
| T16 | Hold F9 with a Discord call active (this needs the Discord microphone stream to match the rule, see M0.7: if it does not match, nothing is muted). | Discord's **microphone** is muted while held (check in Discord, or `pactl list source-outputs`) and unmuted on release. The log shows both. |
| T17 | Hold F9 with Mumble **not** running. | Log: `mumble is not running`. Discord is **not** muted (you keep a working microphone) (D2). |
| T18 | Set Mumble's Mute Self to F10 if it is not already. Tap F10 with the daemon running. | Mumble's mute still flips **and** the daemon logs the target change. Both see the key (M0.5, evdev route). |
| T19 | Hold F9 and F10 together, release F9. | The microphone stays routed to Mumble until F10 is also released (D4). |
| T20 | Hold F9 and stop the daemon (Ctrl-C) while held. | Discord's microphone is unmuted on exit (C3). |
| T22 | While the daemon runs and music is ducked, edit the config (for example change a duck depth) and save. | Log: `config reloaded`. The music returns to its volume, then ducks again at the new depth if you are still talking. |
| T23 | Save the config with a typo. | Log: `config not reloaded, still using the old one` with the line number. Ducking keeps working on the old settings. Fix the typo and save: `config reloaded`. |
| T21 | Bind F9 in another app (or leave your old Discord binding on F9), start the daemon, press F9. | Nothing happens, because Plasma gave the key to the other app. The setup check (Now page status, or `pamctl check`) warns "Discord also has F9 in Plasma", naming the app, within 30 s. Remove the binding there and the warning goes within 30 s, and F9 works. A key that only differs by a modifier (`Ctrl+F9`) is not flagged. |

### Control from the command line

With the daemon running, in another terminal:

| # | Do | Expected |
| --- | --- | --- |
| T24 | `pamctl status` | The profile, who has the microphone, ducking on, and a table of your apps with `connected` (a chat you are in), `streaming audio` (a game or media with audio open), `running, no audio yet`, `not running`, `speaking` or `lowered to N%`. |
| T25 | Talk (Mumble loopback) and run `pamctl status` while the music is ducked. | `mumble` shows `speaking`, and `music` shows `lowered to 20%`. |
| T26 | `pamctl profile casual`, then `pamctl status`. | The profile is `casual` and the duck depths change on the next speech. `pamctl profile nope` fails with `no profile`. |
| T27 | `pamctl pause` while the music is ducked. | The music returns to its volume and stays there while you talk. `pamctl resume` brings ducking back. |
| T28 | Start a second `pamd` while one is running. | It refuses: `pamd is already running`. |
| T29 | `pamctl status` with no daemon running. | `pamd is not running. Start it with pamd.` |
| T30 | `busctl --user introspect io.github.bevancoleman.PriorityAudioMixer1 /io/github/bevancoleman/PriorityAudioMixer1` | Lists the methods and the properties `ActiveProfile`, `TalkTarget`, `Paused`, `Version`. |

A profile switched with `pamctl` is saved to the config, so it is still the profile after a restart.

### Setup checks

| # | Do | Expected |
| --- | --- | --- |
| T41 | `pamctl check` with everything running. | Problems first, then what is fine. Chats that are not playing are `info`, not errors. The last line says whether anything needs fixing. Exit code 0 (1 for warnings, 2 for errors). |
| T42 | Before pressing any hotkey, run `pamctl check`. | Each hotkey says `Press F9 once to check it works`. Press it, run again: it says the key works. A key another app owns (leave Discord on F9 to see it) stays on that line forever: that is the check working. |
| T43 | Hold F9 and release, run `pamctl check`. | No complaint about releases. |
| T44 | Stop the audio server (`systemctl --user stop pipewire pipewire-pulse wireplumber`), wait, run `pamctl check`. | `ERROR S1 Cannot reach the audio server` with the command to start it, and `ERROR S2` for WirePlumber. Start them again and the errors clear within 30 seconds (or run `pamctl check`). |
| T45 | Put a typo in the config and save. | `pamctl check` shows `ERROR S12` saying the old settings are in use, with the line number. Fix it and it clears. |
| T46 | Remove yourself from the `input` group (or test on another account), with the F10 key on evdev. | `ERROR S7 Keyboards cannot be read` with the `usermod` command. |
| T47 | Run EasyEffects, then `pamctl check`. | `info S14 EasyEffects is also running`. |

`busctl --user get-property io.github.bevancoleman.PriorityAudioMixer1 /io/github/bevancoleman/PriorityAudioMixer1 io.github.bevancoleman.PriorityAudioMixer1.Control WorstSeverity`
gives `ok`, `info`, `warn` or `error`. Not built yet: S10 (read-back) and S11 (stuck state). Both
watch for the daemon's own mistakes, and the daemon already logs those.

### Tuning without editing the file

| # | Do | Expected |
| --- | --- | --- |
| T31 | `pamctl set speech_start 0.2`, then check `~/.config/priority-audio-mixer/config.toml`. | Log: `ops.speech_start = 0.2`. The file has the new number and all of your comments are still there. It applies at once, with no restart. |
| T32 | `pamctl set speech_keep 0.9` | Refused with `speech levels must satisfy ...`, and the file is unchanged. |
| T33 | `pamctl set duck.media 0.1 --profile casual` | Saved for that profile only. |
| T35 | Run `pamctl levels`, then speak, then type. | A live bar per chat. `:` marks where speech is held and `\|` where it starts. Your voice should reach well past `\|` (the line says `over start`), your typing should stay left of it. |
| T50 | `cd crates/pam-gui && cargo run` with `pamd` running. | A window opens on the Now page: your profile in a menu, a "Your voice" row (a meter for your own microphone), your hotkeys as labels in the footer above the status line, one row per app, chats first in priority order, then game and media. Each row shows a bar and `connected` or `streaming audio`, `speaking`, `ducked NN%` or `no audio yet` (dimmed: the app has no audio stream open, which for Discord is until you join a voice channel). Play music and talk on a chat and watch the rows change. |
| T51 | In the window, pick the other profile in the menu. Check with `pamctl status`. Then use Pause the mixer. | The profile changes in `pamctl status` too, and is still there after restarting pamd. Pause stops ducking and the button turns into Resume. |
| T52 | Stop `pamd` while the window is open, then start it again. | A banner says the daemon is not running and the rows vanish. Within a few seconds of starting it, the banner goes and the rows return, with no need to restart the window. |
| T53 | Edit the config so a check fails (for example set a hotkey the desktop already uses, or rename the microphone), save. | A warning banner with the problem appears on the Now page without clicking anything, and the Status line at the bottom counts it. "Run checks again" re-reads the system. |
| T48 | `pamctl tune`, then follow it: type for 5 seconds without talking, then talk for 5 seconds. Accept the suggestion. | It prints the loudest noise and the voice level it heard, suggests `speech_start`, `speech_keep` and `speech_min_ms`, and saves them on `Y`. Typing then does not duck and talking does. Compare with what you found by hand (0.12 / 0.06 / 250). |
| T49 | Run `pamctl tune` and type as loudly as you talk. | It refuses with `no level separates them`, and says to move the microphone away from the keyboard or lower its gain. Nothing is saved. |
| T54 | `pamctl profiles list`, then `pamctl profiles clone ops "Ops but quiet"`, `pamctl profile ops-but-quiet`, and `pamctl set duck.media 0.1`. | The clone is listed after the others, has the same priority as `ops`, and is the one in use. Only the clone has the new media level: switch back to `ops` and play music over a chat to hear the difference. |
| T55 | Switch to the clone, then `pamctl profiles delete ops-but-quiet`. | You are moved to another profile at once, and `~/.config/priority-audio-mixer/config.toml` has `active_profile` set to it and none of your comments gone. |
| T56 | `pamctl profiles delete casual` (the default config has a hotkey that switches to it), and delete your only profile. | Both are refused with a reason (hotkey names, or "the only profile"), and the file does not change. |
| T57 | `pamctl log`, then `pamctl log --follow` in a second terminal while you hold the talk key or run `pamctl profile casual`. | The first prints what the daemon logged (starting, hotkeys, speaking, ducked and released). The second prints new lines within about a second. Times are UTC. `--level warn` shows only problems. |
| T58 | Reorder priority from the terminal: `pamctl` has no command for it yet, so use `busctl --user call io.github.bevancoleman.PriorityAudioMixer1 /io/github/bevancoleman/PriorityAudioMixer1 io.github.bevancoleman.PriorityAudioMixer1.Control SetPriority sas ops 2 discord mumble`. | Priority changes at once, the comment after `priority = [...]` in your config file is still there, and a list that misses a chat is refused. |
| T59 | `cd crates/pam-gui && cargo run` with `pamd` running. Open the menu, then Settings, and turn on "Show the activity log". | A Log entry appears in the menu. Opening it lists the daemon's lines, newest at the bottom. Talk on a chat: new "started speaking" and "ducked" lines arrive within a second. Close and reopen the window: the Log entry is still there. |
| T60 | On the Log page: change the level box, type in the search box, scroll up by hand, press Copy, press Save. | The list filters as you change things. Scrolling up stops it following (the Follow button pops out). Copy puts the lines shown on the clipboard, and Save writes them to the file you pick. |
| T61 | Turn the log setting off again while the Log page is open. | The window goes back to the Now page and the menu entry goes. `pamctl log --follow` shows nothing is asked of the daemon once the page is gone (no growth in CPU, and the daemon stops sending after about 30 s). |
| T62 | On the Now page, drag a voice chat card by its grip (or anywhere on the card) above or below the other one, then let go. | The card settles in the new place, the labels say "Voice 1" and "Voice 2" in the new order, and `pamctl profiles list` shows the new priority. The comment after `priority = [...]` in your config file is still there. |
| T63 | On a voice chat card that says "Make default", click that button. | The button on that card becomes the checked "Default mic" and the other card's goes back to "Make default"; `pamctl status` agrees and the choice survives restarting `pamd`. Clicking the checked one does nothing. Holding a talk key for the other chat highlights that card and says "hears you" but does not move "Default mic". |
| T64 | Talk on a chat with the window open. | That chat card's border turns green, its Voice meter moves with your voice and crosses the tick mark when speech starts, and the Volume bars of the cards below go amber as they duck. |
| T65 | Join a Discord voice channel, then run `pamctl apps`. Leave the channel and run it again. | In the channel Discord shows streams and `connected`. After leaving it shows `running, no audio yet` (Discord is open) and, if you quit Discord, `not running`. |
| T66 | Start something no rule covers (a browser tab with sound, say) and run `pamctl apps`. Then `pamctl add-app "Firefox" media --binary firefox` with the binary shown. | The program is listed under "Making sound, but matching no app" with the exact flag to use. After `add-app` it appears as an app at once, no restart, and ducks like any media. Your config has a new `[[apps]]` entry and your comments are untouched. |
| T67 | Open the window while something plays sound that no rule covers. | Under "Other apps playing sound" it appears as a card with its own icon if it reported one, and the Voice chats, Games and Media sections are the places to drop it. Drag the card onto a section, or use "Add as…". The card turns into a normal app card within a second and your config gains an entry. |
| T68 | Look at the cards with Discord open but not in a call, then join a call. | Before: "running, no audio yet". In the call: its own Discord icon, and the state follows the audio. |
| T69 | In the window, Profiles menu: New profile…, Copy this profile…, Rename this profile…, then Delete this profile… on the one you made. | New and Copy create the profile and switch to it (the menu above shows it selected). Rename changes the name shown. Delete asks first, then moves you to another profile. Deleting the one a hotkey switches to (the default `casual`) shows the daemon's reason in a message and changes nothing. |
| T70 | Start Helldivers 2 from Steam, get to a menu with sound, then run `pamctl apps` (or open the window) before adding anything. | The game's process is listed under "Making sound, but matching no app" as "looks like a game (launched by Steam)", with the name Steam knows it by. In the window it has an "Add as game" button. Press it: from then on it is a Game card and ducks under chat. |
| T71 | Do the same with Star Citizen (Lutris or the RSI launcher), with the Flatpak Minecraft, and with GeForce NOW once it is streaming a game. | Star Citizen shows as a Windows program under Wine or Proton. Minecraft shows as "Minecraft Launcher" (a Flatpak app listed as a game) and is added by its Flatpak id, not by `java`, so another Java program is not caught. GeForce NOW shows the same way once it has audio. Send me the stream lines if a game is not suggested and should be. |
| T72 | Open the window with Discord and Mumble set up but closed, and a game set up but not running. | Discord, Mumble and your browser show their real application icons even when closed. Games and media that are not running are small cards, three to a row, below the running ones. A game keeps its icon only if it was added while running (Steam games) or has an `icon = "..."` line in its `[[apps]]` entry. |
| T73 | Hold F9, then release it. | The F9 chip in the footer fills while held and the Mumble card is highlighted and says `microphone`. |
| T74 | `pamctl remove-app game` (or the card's ⋮ menu, "Remove this app"). Then try `pamctl remove-app mumble`. | The app disappears at once and from `config.toml`, comments kept, and it leaves every profile's priority list if it was a chat. Mumble is refused, naming the hotkeys that talk to it, and nothing is written. The default config no longer lists a placeholder "Game". |
| T75 | Start GeForce NOW and get a game streaming, then `pamctl apps`. | "NVIDIA GeForce NOW" is listed under "Making sound, but matching no app" with `--flatpak com.nvidia.geforcenow` and "looks like a game". (Its stream says almost nothing itself, so the daemon reads its PipeWire client for the binary and Flatpak id.) |
| T76 | Run a Steam game you added before this version, with `pamd` running, then close it and restart `pamd`. | `config.toml` gains `icon = "steam_icon_<id>"` on the game's entry (the log says "kept the icon"), and the card keeps its icon while the game is closed and after the restart. |
| T77 | Open **Speech detection** in the menu with a chat playing (for Mumble, turn on local loopback) and talk. | A chart scrolls with the last ten seconds of the loudest chat's level, and says which chat that is. A green Start line and an amber Keep line cross it, each with a handle on the right. With no chat making sound it says so instead of showing a flat line. |
| T78 | Drag the Start handle down below the Keep line, then drag Keep above Start, then raise both. Check `pamctl config` or your config file after each. | The lines follow the mouse. Keep never goes above Start (dragging Start down pushes Keep down with it). Each release is saved to the active profile with your comments intact, and nothing is refused. Switch profile and the lines show that profile's values. |
| T79 | Change "A sound must last at least" and "Keep ducking after speech stops" with the number boxes, typing or using the arrows. | The values are saved to the active profile (`speech_min_ms`, `hold_ms`) and the boxes show what the daemon has if it is changed from elsewhere. |
| T80 | Press "Tune it for me…". Do step 1 (type, do not talk) and step 2 (talk), pressing "Start recording" each time. | Each step records five seconds with a progress bar. Then it says what it heard and suggests Start, Keep and a minimum length, with a warning if your voice is barely above the noise. "Apply" saves all three and the lines on the chart move. With no chat playing it explains that instead of failing quietly. Cancel works at every step. |
| T81 | On the Now page, open the ⋮ menu of a game, a media app and a chat and choose **Edit…**. | A dialog shows its name, what it is treated as, and what it is recognised by (program, Flatpak app id or stream name) with the current values filled in. An app whose rule is written by hand in the config (such as Mumble's default, which has two entries) says so and leaves that rule alone. |
| T82 | Rename an app, then change its role (a game to Media, a media app to a voice chat). Save. | The card moves to its new section at once, with the new name, and the config file keeps its comments. A game turned into a voice chat takes the last place in every profile's priority list, and a chat turned into something else leaves them. |
| T83 | Try to change the role of the chat your microphone goes to by default (or one a hotkey talks to). | A notice says why it is refused, and the config file is unchanged. Renaming that chat still works. |
| T84 | Run a Steam app that is not a game (Beem). | It is listed under "other apps" with its name and icon, but is not suggested as a game. Adding it as something else with **Add as…** still works. |
| T85 | `pamctl edit-app <id> --label "New name" --role media`, and `--flatpak`, `--binary` or `--name` to change how it is recognised. | `pamctl apps` shows the change at once. With nothing to change it says so. |
| T86 | Mute yourself inside Mumble (or mute its microphone in a volume mixer), with Mumble as the place your microphone goes. Stay silent for 20 seconds, then speak normally for a couple of seconds. | While silent: no warning (the card's red microphone icon and "Mumble has its microphone muted, so nobody hears you" show, and Plasma's microphone indicator does not). After speaking: a warning appears on the Now page and in `pamctl check`: `S15 Mumble's microphone is muted`, "You were speaking, but…", with an **Unmute** button (`pamctl unmute mumble`). Unmute inside Mumble and the warning clears, and the daemon stops listening to the microphone. (Mumble mutes its own stream when you self-mute, so this is the expected result.) |
| T87 | With Discord open but not in a voice channel (so it has no microphone stream), and Mumble's microphone open, look at the "Your voice" row. Then close Discord completely and look again. | The row says `Discord is open, but not in a voice channel, so Mumble hears you`. After closing Discord it says `Discord is not running, so Mumble hears you`. Mumble's card is highlighted and says "hears you". `pamctl status` agrees, and hovering Discord's microphone button says it is not in a voice channel or call. |
| T88 | Hover the microphone icon on each voice chat's card. | A tip says whether its microphone is open, muted by this app because another chat has the microphone, or muted by something else. |
| T89 | Open **Ducking** in the menu. Move the three sliders, then change *Lower over* and *Bring back over*. Look at `pamctl status`, or the config file. | Each slider saves when you let go of it, and the lowest it goes is 5% (ducking never mutes). The numbers match in the file. With the daemon stopped the sliders are disabled and a warning says why. |
| T90 | Play a game and join a voice chat, then drag **Lower games to** to 10% and speak. | The game drops to a tenth of its volume while you speak, and comes back over the *Bring back over* time. Dragging it back to 100% leaves the game alone. |
| T91 | Press and hold the Talk to Mumble key (F9), then let go. | A short beep plays when you press it and another when you let go. The first is the pitch of Mumble's place in the priority list, the second Discord's (the default). The chat higher in the list is the higher beep. |
| T92 | Edit `[cues]` in the config file by hand (`enabled = false`, or a lower `volume`) and save. | The beeps stop, or get quieter, without restarting the daemon. |
| T93 | While a beep plays, look at the **Add an app** list and the "Other sound" list. | The beep is not offered as a program to add, and is not ducked. |
| T94 | On the Ducking page, untick **Beep when the microphone moves to another chat**, then press F9. Tick it again and set **Beep volume** lower, then press F9. | No beep while it is unticked, and the volume slider is greyed out. After ticking it again the beep returns, quieter. The change is in `[cues]` in the config file and needs no restart. |
| T95 | Stop the daemon (`systemctl --user stop pamd`) and look at the Now page. Press **Start it**. | A warning says the daemon is not running, with a **Start it** button. After pressing it the warning goes away within a couple of seconds and the cards fill in. The window starts it only through the systemd unit and never runs a `pamd` itself. With the unit not installed, the warning says the service is not installed and points at the package, or `scripts/dev-systemd-unit.sh` for a source build. |
| T96 | Play a sound from a program you do not want listed (for example `spd-say hello` for text-to-speech). On the Now page, press the eye icon (**Ignore**) on its card under "Other apps playing sound". | The card disappears and stays gone, also after restarting the daemon. The program's key is in `ignored = [...]` at the top of the config file. |
| T97 | Open **Settings**, find **Ignored programs**, and press **List again** beside it. | It is listed under "Other apps playing sound" again the next time it plays. With nothing ignored the page says so. |
| T98 | Play a Steam game installed on a drive other than your home drive (for example under `/mnt/games/SteamLibrary`). Look at its card under "Other apps playing sound". | It is named after the game (from that library's `appmanifest`), not shown as a bare program name, and suggested as a game. |
| T99 | Check `pamctl check` with a microphone plugged in. Then unplug or disable every microphone (USB mic, webcam mic, and so on) and wait 10 seconds. | Nothing about a microphone while one exists. With none, `S13` warns that there is no microphone and the log says "there is no microphone to record from". Plugging one back in clears it and the log says "a microphone is available". |
| T100 | Build the Arch packages (`makepkg -si` in a copy of `packaging/arch`, or install the two `.pkg.tar.zst` files from a release). | Two packages: `priority-audio-mixer` (daemon, `pamctl`, the systemd unit) and `priority-audio-mixer-gui` (the window). After installing the second, **Priority Audio Mixer** appears in the application menu with its icon, and the window's task-bar entry shows that icon. |
| T101 | Start a program under GameMode: `gamemoderun <a game or any program that plays sound>`. Look under "Other apps playing sound". | It says "Looks like a game: running under GameMode" and offers **Add as game**. A program not started that way does not. |
| T102 | Start a game inside gamescope (a Steam launch option of `gamescope -- %command%`, or `gamescope -- <program>`). | It says "Looks like a game: running inside gamescope", for the game and anything its launcher starts under gamescope. |
| T103 | Run the live checks: `cargo test -p pamd -- --ignored live_ --test-threads=1`. | Three pass when GameMode and gamescope are installed (gamescope runs headless, no window); one that is not installed is skipped with a message. |
| T104 | Run `cargo test -p pam-pulse --test live -- --ignored live_microphone`. | It opens your microphone for under a second, reads a level, shows that its own stream is not reported as an app's microphone, and closes it (`pactl list source-outputs` shows no `pam-mic-level` afterwards). |
| T105 | Open **Hotkeys** in the window (or `pamctl hotkey list`). | Every hotkey is listed with its key, what it does (hold or press, which chat or profile), and where it is set: "Registered with Plasma", "Read straight from the keyboard", "No key yet", or "Plasma bound it to X, not Y" when the desktop gave another key. |
| T106 | **Edit** a hotkey: rename it, change the key by typing it or with **Press a key**, switch hold/toggle, change the chat. Save. | The card changes at once and the config file has the new values with its comments intact. The keys are registered again without restarting `pamd`; Plasma may ask you to confirm. |
| T107 | **Add a hotkey** with no key, then give it one. Then remove it. Try `pamctl hotkey edit ID --key Banana`. | It appears as "No key yet", then registered. Removing it deletes it. The made-up key is refused with a message and nothing changes. |
| T108 | Click **Plasma's shortcut settings**. | Plasma's Shortcuts page opens, where the key a hotkey really got can be changed. |
| T109 | Pick another profile and move a chat up or down in the priority list, then restart `pamd` (`systemctl --user restart pamd`) and reopen the window. | The same profile is selected and the chats are in the order you left them. (`cargo test -p pamd restart` covers this without a desktop.) |
| T110 | Close the window with its close button (Settings → "Keep running in the tray" on, the default). | The window disappears but a tray icon stays (the app's icon: a tall blue bar beside two shorter orange ones, the same as in the window's title bar and the taskbar, including from `cargo run`); the process is still running. Left click on the icon shows the window again, and clicking it while open hides it. |
| T111 | Right click the tray icon. | Menu: Show/Hide the window, Pause the mixer (ticked while paused), one Profile entry per profile with the active one ticked, Stop the background service (Start the background service while it is stopped), Quit. Pausing or switching a profile there is reflected in the window and `pamctl status`. **Quit** ends the window process; `pamd` keeps ducking. |
| T112 | Turn **Keep running in the tray** off in Settings, then close the window. | The tray icon goes away and closing the window quits it. Turn it on again and the icon returns. |
| T113 | Run it where there is no tray (a session with no status-notifier host). Close the window. | It quits rather than hiding where it cannot be reached. |
| T114 | Delete `firstRunDone` from `~/.config/priority-audio-mixer/gui.conf` (or set it to false) and start the window with `pamd` running. | The three-step **Set up Priority Audio Mixer** page opens first: your chats in priority order (move, "I do not use this", add another), the key you hold to talk (the existing one is filled in; **Press a key** captures it), then the speech tuning offer. **Skip setup** or **Finish** goes on to the Now page (or Speech detection if "Tune it for me" is ticked) and it does not appear again. |
| T115 | Settings → **Run the setup again**. | The same setup opens. Changing a key edits the existing hotkey for that chat rather than adding a second one. |
| T116 | With the window open (or hidden in the tray), start the app again from the application menu or with `pam-gui`. | No second window appears: the first one is shown and brought to the front, and the second process exits at once. After you quit the window, starting it again opens a window as normal. (Launches with options, such as `--page`, are not held to one window.) |
| T117 | Pick a game or media app and press the **Leave alone** button on its card (also **⋮ → Leave alone in this profile**). Do the same for a game that is not running (the padlock on its small tile). Then make a chat speak (or hold a talk key) so ducking happens. | That app keeps full volume while everything else is turned down, and its card says "left alone". Another profile still ducks it. `pamctl apps` shows "(left alone)". |
| T118 | Leave a **chat** alone, then press the key for a different chat. | The left-alone chat's microphone is not muted by the switch. Its own speech still turns the others down. The mute-all key still mutes it (it is a privacy key). Turning the option off puts the normal rules back. |
| T119 | `pamctl leave-alone music`, `pamctl leave-alone music --profile casual --off`, `pamctl leave-alone ghost`. | The first two change the profile named (the one in use when `--profile` is left out), saved in the config under `leave_alone` with comments intact. The last is refused: not an app. Removing an app takes it out of every list. |
| T120 | Put Discord first in the priority list (or make it the default mic) and leave it open but not in a voice channel, with Mumble in a channel. Look at the Now page. | The "Your voice" row says "Discord is open, but not in a voice channel, so nobody hears you". Mumble's microphone is muted: Mumble does not hear you. |
| T121 | In that state, speak for a couple of seconds. | A low falling buzz ("bluut, buuur"), clearly not the clean beep that names a chat. A warning "Nobody can hear you" appears. Keep talking: the buzz repeats about every 15 s. Join Discord's channel: the warning goes and Discord hears you. |
| T122 | Turn the sounds off in Settings and repeat T121. | The warning still appears, with no buzz. |
| T123 | Press Pause the mixer (window or tray). Quit and restart `pamd` and the window. | A banner says it is paused; every chat's microphone is open; nothing ducks. After the restart it is still paused until you press Resume. |
| T124 | Settings, **Background service**. With the daemon running press **Stop**. | No password or authentication prompt appears (it is a user service). Within about ten seconds the text says the daemon is not running, **Stop** greys out and **Start** is enabled. `systemctl --user is-active pamd` says `inactive`, and every volume and microphone is back as it was. |
| T125 | Press **Start**. | No prompt. Within a few seconds the text says it is running and the Now page fills in. |
| T126 | With the daemon stopped, use the tray item **Start the background service**, then **Stop the background service**. | Each does the same as the buttons, and the item's text follows the state. |
| T127 | Put a typo in the config (as in T40), then press **Start**. | After about four seconds the Settings page (and the Now page's banner, if you used **Start it** there) says the daemon started and then stopped with status 1, that the config probably has a mistake, and the `journalctl` command to read. It does not keep retrying. Fix the file and press **Start** again. |
| T128 | Hold a talk key (say F9 to Mumble), then let go. | A box like Plasma's volume box shows "Microphone: Mumble", then "Microphone: <your default chat>" on release, together with the beep. Nothing is shown when you start the daemon. |
| T129 | Ducking page: untick **On-screen message**. Repeat T128. | The beep still plays and no message shows. Untick the beep: the message tick box greys out and nothing shows. |
| T130 | Right-click the launcher entry in the application menu (or the pinned icon). | The menu lists Pause the mixer, Resume the mixer, Switch to Casual and Switch to Command and control. Choosing one does it (check with `pamctl status`). |
| T131 | Press Alt+Space and type `pause`, then Enter. Type `resume`. Type `casual`. | KRunner offers *Pause the mixer* first and runs it. While paused it offers *Resume*. `casual` offers *Switch to Casual* (the profile in use is not listed). If KRunner shows nothing, log out and in once: it reads new runner files at login. |
| T34 | Type, then speak, adjusting `speech_start` and `speech_min_ms` with `pamctl set` until typing is ignored and your voice is not. | Each change takes effect on the next sound. Keep `pamctl levels` open in a second terminal and the markers move as you `set`. |

Settings: `speech_start`, `speech_keep`, `speech_min_ms`, `attack_ms`, `hold_ms`, `release_ms`,
`duck.chat`, `duck.game`, `duck.media`. Levels are 0 to 1 and times are milliseconds.

### Running as a service

Build a release (`cargo build --release`), stop any `pamd` you started by hand, then:

```
scripts/dev-systemd-unit.sh          # installs a user service that runs this build, and starts it
journalctl --user -u pamd -f         # its log
scripts/dev-systemd-unit.sh --remove # undo all of it
```

With it installed, the window's start and stop buttons can be tested against the real unit, with no terminal and no password agent, as the window uses it:

```
cd crates/pam-gui && cargo test --locked -- --ignored the_real_user_unit
```

| # | Do | Expected |
| --- | --- | --- |
| T36 | Install it, then `systemctl --user status pamd`. | `active (running)`. `pamctl status` answers. |
| T37 | Duck some music by talking, then `systemctl --user stop pamd`. | The music returns to its volume (stop restores everything, like Ctrl-C). |
| T38 | `systemctl --user kill -s KILL pamd` while music is ducked. | systemd restarts it within about 2 seconds, and it repairs the lowered volume (the crash recovery from T8, now automatic). |
| T39 | Log out and back in (or reboot). | `pamd` is already running when you are back, and hotkeys work. |
| T40 | Break the config (typo), then `systemctl --user restart pamd`. | It stops with the error in the journal and does not restart in a loop. Fix the typo and start it again. |

### Things that do not work yet (do not report these)

- The GUI, the tray icon and notifications.
- Profile switching from a hotkey works, but there is no key bound to it by default.
- Discord match rules are unverified (M0.7).
- Setup checks S10, S11 and S13 (the rest work: see `pamctl check`).

### When you have a Discord call: M0.7

Join a call, play a sound, and run:

```
python3 spikes/m07-streams/m07.py
```

Paste the output. It shows the exact stream properties Discord uses, so the default Discord rule
can be made right.

## Reporting a problem

Run the daemon with `RUST_LOG=debug`, reproduce it, and paste the lines around it along with
`pactl list sink-inputs` and `pactl list source-outputs` taken at that moment.

## Automated coverage, and what it cannot reach

Measured with `cargo llvm-cov --workspace --summary-only --show-missing-lines` (CI runs it as a
report, not a gate). About 84% of lines are covered. Nearly everything with logic in it is above
95%: the engine, the config edits and checks, the runtime, and the daemon's own state machine.
What is left is code that only does something against a real machine:

| Gap | Why a unit test cannot reach it | What would |
|---|---|---|
| `pam-pulse` (`lib.rs`, `monitor.rs`) | Talks to PipeWire through pipewire-pulse | The existing `--ignored` live tests, run in a CI job with a headless PipeWire (`pipewire`, `pipewire-pulse`, `wireplumber` started in the job). Needs adding: microphone peak watching and muting a source output, which have no live test |
| `pamd/main.rs` | The event loop: signals, timers, the real graph, the bus name | The `--ignored` end-to-end test, extended to start the real binary, pause it over D-Bus, restart it and check it stays paused, and to check a shutdown signal restores volumes |
| `pamctl` command handlers | Each one calls the daemon over D-Bus | A test that starts `pamd` on a private bus and runs the `pamctl` binary against it (`pause`, `resume`, `status`, `profile`, `hotkeys`, `check`) |
| Hotkey backends (`portal.rs`, `evdev_backend.rs`) | The desktop portal and `/dev/input` | Not automatable in CI. The portal needs a Plasma session and a person pressing keys (T106, T108); evdev needs a virtual device (`uinput`), which is possible on a developer machine only |
| `pam-gui` | Measured by its own CI job (`gui-coverage`, shown in the job summary). `backend.rs` (the Qt properties) and `main.rs` have no tests | The Qt properties need a Qt event loop; the offscreen page gate and the QML tests (`tests/qml`) cover them indirectly |
| Tray, raising the window, warning sound on speakers | Needs a real desktop and ears | T110–T113, T116, T121, T123 above |
| `pamd/detect.rs` live tests | Need `gamemoderun` and `gamescope` | Already written and `--ignored`; run them by hand before a release |

Already covered end to end: every D-Bus method on a private bus (`pamd/src/dbus.rs` tests), the
whole config-editing surface, the saved pause state surviving a restart, the warning tone
reaching a player process (a stand-in `paplay`), and random event sequences against the fake
graph (`pam-runtime/src/proptests.rs`).

## The GUI's worker against a stand-in daemon

`crates/pam-gui/src/worker.rs` is the thread that polls the daemon, listens for signals and runs
what the window asks. Its tests start a private `dbus-daemon`, put a stand-in for the daemon on it
(it answers every call the worker makes and writes down what it was asked), and run the real
worker session against it. They check:

- the state and the findings are polled and handed to the window
- each of the 20 commands reaches the daemon with its arguments, in order
- a new or copied profile is switched to using the id the daemon made up
- a refusal reaches the window in the daemon's own words, without the D-Bus error name
- `Levels` and `MicLevel` signals are shown (sorted, clamped to 0 to 1000 thousandths), and a
  microphone level that goes quiet means "no reading"
- the log: backlog first, then only lines newer than what is held
- the session ends cleanly when the window closes, and fails with a reason when the daemon goes

The worker tells the window what to show through a small `View` trait, so a test records the
changes instead of drawing them. The real implementation sets the Qt properties. The tests skip
themselves where `dbus-daemon` is not installed.

## QML unit tests

`crates/pam-gui/tests/qml/run.sh` runs Qt's `qmltestrunner` offscreen over `tst_*.qml`. It takes
about a second and needs neither a build of the app nor a daemon. CI runs it in the `gui` job.

- `tst_format.qml` tests `Format.qml`, the wording and ordering functions every page uses.
- One `tst_<page>.qml` for each page (Now, Hotkeys, Ducking, Speech detection, Log, Settings,
  Setup). Each opens the real page inside `PageHost.qml`, a stand-in window, with
  `MockBackend.qml` where the Rust `Backend` would be. The mock has the same properties and
  methods and records every call, so a test can click a button and check what the page asked the
  daemon to do. The window also records notifications, and counts requests to show the setup or
  quit.
- `fixtures.js` builds the daemon's status; `tree.js` finds text and buttons on screen;
  `PageTestCase.qml` is the shared `open(status, backendProps)`.
- Warnings are fatal, so a binding error or a missing property in a page fails the run. When the
  daemon's reply gains a field a page reads (as `tight` did for the tuning result), add it to the
  fixture.

To test another page: add a `tst_<page>.qml` that is a `PageTestCase` with `pageFile` set, and give
the mock any property or method the page uses that it lacks.

Some page logic is tested by calling its functions (`page.save()`, `page.saveLevels()`) rather than
by clicking through a dialog, because a dialog's fields are not reachable from outside it.

What this cannot see: the Rust side of the `Backend` (the worker and its D-Bus calls), and how a
page looks. Appium with AT-SPI (KDE's tool) would drive the real app, and needs `Accessible.name`
on controls. Break a page on purpose now and then to check a test can fail.
