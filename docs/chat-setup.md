# Setting up Discord and Mumble

Priority Audio Mixer works from outside the chat apps. It turns their volume up and down and mutes their microphone stream in PipeWire. So a few settings inside Discord and Mumble matter, and a few get in the way. This page lists them.

Both apps should be the **native** packages, not Flatpak. Version notes: Mumble 1.3.0 or newer is needed for hotkeys that talk to it, and the integration was tested against Mumble 1.5 and a native Discord 1.0.

The short version:

| | Discord | Mumble |
| --- | --- | --- |
| Input mode | **Voice Activity** | **Push To Talk** |
| Own keybinds | Remove any on the keys you give this app | Keep your Mute Self and whisper keys, and read them with the input group |
| Audio system | Default | PulseAudio or PipeWire, not ALSA directly |
| Appears in the app when | You join a voice channel | You start it |
| To tune speech detection | Have someone talk | Turn on **local loopback** |

## How the app tells your chats apart

It recognises an app by the program name or the stream's name that PipeWire shows. The built-in rules, checked on a real call:

- **Discord:** program `Discord` (or `vesktop`), and its voice streams are named "WEBRTC VoiceEngine". Matching ignores case.
- **Mumble:** its PipeWire streams have no program name, only the name `Mumble`.

Another chat app needs a rule of its own. In the window, drag it from **Other apps playing sound** onto **Voice chats**, or run `pamctl add-app "TeamSpeak" chat --binary ts3client_linux_amd64`.

## Discord

Discord **opens no audio streams until you join a voice channel**. Signed in and idle, it is invisible to PipeWire. So its card says it has no audio yet, and the "Your voice" row on the Now page says "Discord is open, but not in a voice channel, so nobody hears you" (when Discord is the chat that should hear you). That is correct, not a fault. Join a channel and it appears.

**1. Set the input mode to Voice Activity.** *User Settings → Voice & Video → Input Mode → Voice Activity.*
This app takes Discord off the air by muting its microphone stream, the way you would mute a microphone in a mixer. With Voice Activity, that stream is the only thing deciding whether Discord hears you, so the Now page shows exactly what is happening. With Push to Talk, Discord's own key would be a second switch that this app cannot see. It also means that with Discord as the default chat you can just talk, with no key.

**2. Remove Discord's keybinds from the keys you give this app.** *User Settings → Keybinds.*
On Plasma, the first app to register a global key gets it. If Discord registered F9 (for toggle mute, say) before this app did, the desktop reports the key as registered for this app but never delivers it. This showed up in testing: Discord held F9 and not one press arrived, until the Discord binding was removed. If a talk key does nothing, check Discord's keybinds and Plasma's *System Settings → Keyboard → Shortcuts* first.

The setup check looks for this for you. It reads Plasma's list of global shortcuts, and if another app has the same key as one of your hotkeys it warns, for example "Discord also has F9 in Plasma". It only sees what is in Plasma's list. It does not read Mumble's own shortcut settings, so check those yourself (see [Hotkeys that share a key with the chat app](#hotkeys-that-share-a-key-with-the-chat-app)).

**3. Do not mute yourself inside Discord.** To mute everything, add a hotkey of kind **Mute everything** instead. A mute this app makes (because you are talking to Mumble, say) is one it expects. A mute from Discord's own button, or from a volume mixer, is not. If you speak while Discord's microphone is muted by something else, the setup check warns "Discord's microphone is muted" and offers an **Unmute** button.

**4. Expect Discord's notification sounds to duck too.** Discord's notification and soundboard sounds come from a second playback stream that matches the same rule, so they are turned down with the voices when a higher chat speaks.

### Discord as the default chat

The built-in profiles send your microphone to Discord when no key is held, so your squad hears you with no key at all. If you would rather have Discord on a key, choose **Talk to this by default** in the **⋮** menu of the chat you want.

## Mumble

**1. Set the transmission mode to Push To Talk.** *Configure → Settings → Audio Input → Transmission mode → Push To Talk.*
The app starts and stops Mumble's transmission by running `mumble rpc starttalking` and `mumble rpc stoptalking` while your talk key is held. That only means something when Mumble is on Push To Talk. You do not have to bind a Push To Talk key inside Mumble for this: the app presses it for you. (If you also bind one, see [Hotkeys that share a key with the chat app](#hotkeys-that-share-a-key-with-the-chat-app).)

**2. Make sure Mumble can be reached.** Mumble 1.3 added `mumble rpc`, and it needs Mumble to be running. If it is not, the setup check says "Mumble is not running" and holding the key does nothing useful. It also needs the `mumble` program on your `PATH`, which the Arch package provides.

**3. Use the PulseAudio or PipeWire audio system.** *Settings → Audio Input and Audio Output → System.* This app sees Mumble through the PulseAudio layer of PipeWire. A Mumble set to talk to ALSA directly would not appear.

**4. Turn on local loopback to tune speech detection.** *Settings → Audio Output → Loopback → Local.*
This app listens to what each chat plays to you, which is other people talking. When it is only you in Mumble there is nothing to hear. Local loopback plays your voice back to you as a Mumble stream, which gives the **Tune it for me** button and the chart something to measure. **Turn it off afterwards.** With it on, your own voice ducks the game and Discord, because it looks like someone speaking in Mumble.

**5. Keep Mumble's own "Mute Self" if you like it.** See below.

### Hotkeys that share a key with the chat app

Mumble has its own global shortcuts: Mute Self, Whisper, Shout and the like. Plasma lets only one app own a key, so if this app also took that key through Plasma, Mumble would stop seeing it. When tested, Mumble's Mute Self on F10 stopped working the moment this app registered F10 with Plasma.

So a key that Mumble also uses is read **straight from the keyboard** instead. Both apps see it, and neither takes it from the other. To use it, give the hotkey called "Talk to Mumble, with Mumble's own whisper key" (it ships with no key) the same key as a whisper or shout in Mumble, for example F10. Then the app switches your microphone to Mumble, and Mumble does its own whisper. That route needs your user in the `input` group:

```sh
sudo usermod -aG input $USER     # then log out and in
```

If you would rather not, give Mumble keys that this app does not use. Mumble has no remote command for whisper or shout, so those stay on Mumble's own shortcuts.

The default talk key, F9, goes through Plasma, because only this app uses it.

## Using both together

With Mumble above Discord (the `ops` profile), and Discord as the default:

| You are | What happens |
| --- | --- |
| In a Discord call, nobody speaking | Discord has your microphone. Mumble's is muted. Nothing is ducked. |
| Hearing someone in Mumble | Discord, the game and your music are turned down, each to its own level. |
| Holding F9 | Mumble has your microphone, and Discord's is muted, so the squad can't hear what you say to command. Discord is turned down, since you are speaking to a higher chat. |
| Not in a Discord call, holding F9 | Mumble has it. Nothing else is muted. |
| Pressing F9 with Mumble closed | You are heard by **nobody**, rather than by a chat you did not mean. A warning tone plays if you speak. |

If your chats are of equal importance, or you want the opposite order, use the **Casual** profile, or make your own. See the [user guide](guide.md#profiles).

## Other chat apps

Any app that plays through PipeWire can be a chat. For a program with its own name, add it by program: `pamctl add-app "TeamSpeak" chat --binary ts3client_linux_amd64`. For one with no program name, use the stream's name (`--name`). For a Flatpak, `--flatpak com.example.App` is more reliable than the program name, which is often just `java` or `electron`.

Routing works by muting the chat's microphone stream, so no more is needed. Mumble's remote control (the start and stop talking commands) is the only chat-specific one built in.

## Checking it

Open a call or a Mumble server, then:

```sh
pamctl status    # who has the microphone; each chat should say "connected"
pamctl check     # setup problems, with the fix under each
```

Hold your talk key and watch the Now page: the microphone should move to that chat, and the others should show as muted. The window's **Hotkeys** page shows, for each key, whether it is registered and whether a press has been seen.
