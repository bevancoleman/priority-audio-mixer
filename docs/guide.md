# User guide

How to use Priority Audio Mixer day to day. For the settings to change in Discord and Mumble themselves, see [Setting up Discord and Mumble](chat-setup.md). To install it, see the [README](../README.md#install).

The screenshots use stand-in apps called Mumble, Discord, Starfall (a game) and Background music, so that every state could be shown at once.

## The idea in one minute

You give each app that makes sound a role, and rank your voice chats:

| Role | What it is | Where it ranks |
| --- | --- | --- |
| **Voice chat** | Discord, Mumble, TeamSpeak | In the order you choose. First is highest. |
| **Game** | Anything you play | Below every chat |
| **Media** | Music, video, anything else you file there | Below games |

While a chat is **speaking** (the sound it plays to you rises above a threshold), everything ranking below it is turned down. When it stops, they come back. That is all ducking is. A chat never ducks one that ranks above it.

Separately, **your microphone goes to one chat at a time.** The default chat gets it. While you hold a talk key, that chat gets it instead and the others are muted. When you let go, it goes back.

Two programs do this. `pamd` is a background service that does the work. `pam-gui` is the window. You can close the window, or never open it, and the ducking carries on.

## First start

Make sure the daemon is running, then open the window:

```sh
systemctl --user enable --now pamd.service
pam-gui          # or open "Priority Audio Mixer" from the application menu
```

The first time, a three-step setup opens. Everything in it can be changed later, and **Skip setup** is always there.

![Setup step 1: put the chat you most want to hear first](images/setup-1.png)

1. **Which voice chats you use.** Put the chat you most want to hear first. Use the arrows to move one, the bin to remove one, or add another chat app by name and program. A chat that is running now says so.
2. **Which key you hold to talk.** Pick the chat, whether the key is held or toggled, and the key itself (type it, or press **Press a key**). You can leave it empty and add keys later.
3. **Teach it what speech sounds like.** Ticking "Tune it for me" opens the Speech detection page when you finish. See [Tuning speech detection](#tuning-speech-detection).

![Setup step 2: pick the talk key](images/setup-2.png)

Run it again whenever you like from **Settings → Run the setup again**.

## The window

The sidebar on the left lists the pages: **Mixer**, **Speech detection**, **Ducking**, **Hotkeys**, **Settings**, and **Log** if you turn it on. **Collapse** shrinks it to icons, and the window remembers that.

### Mixer

![The Mixer page, quiet: everything playing at full volume](images/now-quiet.png)

This is the page to leave open. From top to bottom:

- **The toolbar.** The profile picker, a **Profiles** menu (new, copy, rename and delete a profile), and **Pause the mixer**.
- **Your voice** is one row with a meter for your own microphone. It says nothing more while all is well. If the chat that should hear you is open but not in a voice channel, or the mixer is paused, it says who can hear you instead, because then it may not be who you expect.
- **Voice chats.** One card per chat. *Priority 1* is on top: when it speaks, everything below it is turned down. *Incoming voice* is the level of what the chat plays to you, with a tick marking the speech threshold. *Volume* is the app's volume right now, the same number your volume mixer shows, and you can [set it there](#volume-sliders). The status line says what it is doing: *connected*, *speaking*, or *ducked*. The button on each card is its microphone: the card marked **Default mic** hears you when no key is held, and a card that says *hears you* has your microphone open right now (holding a talk key moves that, not the default).
- **Games** and **Media.** The volume each is at now, the same number your volume mixer shows. A game you have at 60% reads 60%, and lower while it is ducked, when the bar also changes colour.

<a id="volume-sliders"></a>Each of these bars is a slider, so you need not open the system's volume settings. It sets the app's own volume, up to 100%. While the app is ducked, the handle stays at its own volume, which it goes back to, and the coloured part shows how loud it is now. A thin mark in the ducked colour shows where it would drop to when a higher chat speaks; the top chat and apps left alone have none. An app playing several streams has them all set together. The system remembers the volume, as it does for one set in its own mixer. An app that is not playing has nothing to set.
- **Other apps playing sound.** Anything playing that has no role yet. Drag it onto Voice chats, Games or Media, or use **Add as…**. The eye hides a program for good (text-to-speech, say). **Settings** lists what you have hidden and brings it back.
- **Your keys and the status.** At the bottom, your hotkeys as little labels (the one you are holding lights up), then the status: "all good", or the number of problems the setup check found.

![The Mixer page while Mumble is speaking](images/now-talking.png)

When Mumble speaks, its card turns green and says *speaking*. Discord, the game and the music turn orange and show how far they were turned down. Discord has the microphone (the highlighted card, with a green microphone beside its name), and Mumble's microphone is shown muted.

**Things you can do on a card:**

- **Drag a chat card** up or down to change the priority order, or use the **⋮** menu's *Move up* and *Move down*.
- **Click Make default** on a chat's card to change which chat has the microphone when no key is held. Priority (who turns whom down) and the default microphone are separate: Mumble can be priority 1 while Discord is the default microphone.
- **Leave alone** makes the profile never turn the app down. Games and media apps have it as a button on their card (only a padlock on a game that is not running). The padlock is closed while the app is left alone, and open while it can be turned down, and every app has it in the **⋮** menu as *Leave alone in this profile*. The app is not touched at all, not even by a small amount. For a chat it also stops this app muting that chat's microphone. Use it for a game whose own sound should never move, a game with its own voice chat, or a chat you never want touched.
- **Edit…** renames an app, changes its role or changes how it is recognised. **Remove this app** deletes it. The app refuses to remove a chat that a profile or a hotkey still points at.

### Speech detection

![The Speech detection page, with Mumble speaking](images/speech.png)

A chat counts as speaking when its sound rises above the **Start** line for long enough, and stops counting when it falls below the **Keep** line (and then only after a short hold). Two lines rather than one stops a voice from flickering on and off.

The chart shows the last ten seconds of each chat's incoming level. Voices should rise above the green line, and background noise should stay under it. Drag the lines, or type the numbers. The page also sets:

- **A sound must last at least** (default 250 ms). Longer ignores more keystrokes and coughs, but a very short word may be missed.
- **Keep ducking after speech stops** (default 500 ms). How long the game stays quiet in the gaps between sentences.

The page listens to **what the chat plays to you**, which is other people talking. It does not listen to your microphone. Your own voice appears there only if the chat plays it back to you, such as Mumble's local loopback.

### Ducking

![The Ducking page](images/ducking.png)

Three sliders say how far to turn things down while a higher chat speaks, as a share of the app's own volume. 100% leaves it alone, and the lowest, 5%, is barely audible.

- **Lower voice chats to:** a chat ranking below the one speaking.
- **Lower games to** and **Lower media to.**

Below them, **Lower over** is how fast sound drops when someone starts (default 80 ms; short is abrupt, long lets the first words through at full volume), and **Bring back over** is how gradually it returns (default 700 ms). **Microphone beep** is described in [Knowing where your microphone is](#knowing-where-your-microphone-is).

Ducking **never mutes**. The lowest level is a very quiet sound, so you can still hear that something is happening.

### Hotkeys

![The Hotkeys page](images/hotkeys.png)

Three kinds of key:

| Kind | What it does |
| --- | --- |
| **Talk to a chat** | While held (or toggled on), your microphone goes to that chat and the others are muted. If it is a hold key, letting go undoes it. |
| **Mute everything** | Mutes the microphone for every chat. |
| **Switch profile** | Makes a profile active. |

Each hotkey card shows its key, what it does and how it is registered. **Add a hotkey** and **Edit** open the form. **Plasma's shortcut settings** jumps to KDE's own list.

On Plasma, keys are registered through the desktop's global shortcuts service, and **Plasma decides which key you really get**. The card shows it. Keys that a chat app also uses for itself, such as Mumble's whisper key, are read straight from the keyboard instead. That needs your user to be in the `input` group:

```sh
sudo usermod -aG input $USER     # then log out and back in
```

The setup check tells you if this is needed. It is covered in more detail in [Setting up Discord and Mumble](chat-setup.md#hotkeys-that-share-a-key-with-the-chat-app).

### Settings

![The Settings page](images/settings.png)

- **Background service.** Says whether the daemon (`pamd`) is running, with **Start** and **Stop** buttons. The daemon runs as a systemd user service, and these buttons are `systemctl --user start` and `stop` on it, so no administrator password is asked for. Stopping it puts every volume and microphone back, and nothing is ducked until you start it again. The window never runs a copy of `pamd` of its own: if the service is not installed, it says so. If the daemon starts and then stops at once (usually a mistake in the config file), the page says so and where to read why.
- **Run the setup again.**
- **Keep running in the tray.** On (the default): closing the window hides it, and the tray icon brings it back. Off: closing the window quits it. Either way, the daemon keeps ducking.
- **Show the activity log.** Adds a **Log** page that lists what the daemon detects and decides: who started speaking, what was ducked. It is the first place to look when something does not behave as you expect.
- **Ignored programs.** The programs you hid from the Mixer page, with a button to list them again.

### From the launcher and the search box

On Plasma you do not need the window for the everyday switches.

- **Right-click the launcher entry** (the application menu, the task manager or a pinned icon) for **Pause the mixer**, **Resume the mixer**, **Switch to Casual** and **Switch to Command and control**. They run `pamctl`. The last two are for the profiles the app ships with: if you have renamed or deleted one, its entry does nothing.
- **Search** (Alt+Space, or whatever opens KRunner) and type `pause`, `resume`, or the name of a profile (`casual`, or `profile casual`). The answers are *Pause the mixer*, *Resume the mixer* and *Switch to ...* for each profile other than the one in use. Searching lists your own profiles, not only the two that ship. It needs the daemon running, and the search box only ever offers what makes sense now: *Resume* while paused, *Pause* while running.

### The tray icon

Left click shows or hides the window. Right click gives a menu with **Show the window**, **Pause the mixer**, one entry per profile (the active one ticked), **Stop the background service** (or **Start**, while it is stopped) and **Quit**. Quit closes the window only. `pamd` carries on. Launching the app a second time raises the window that is already open instead of opening another.

### Pause

![The Mixer page while paused](images/now-paused.png)

**Pause the mixer** (the toolbar, the tray, or `pamctl pause`) switches everything off and puts every volume and microphone back, so every chat can hear you and nothing is turned down. It is saved: it stays paused after a restart until you resume. It is for the moments you want the system to leave your audio alone, such as when a call goes wrong. Pausing is quicker and gentler than stopping the service (Settings → Background service), because the daemon keeps running and **Resume** is instant.

## Everyday use

**Playing a game with a squad on Discord and a command channel on Mumble.** Rank Mumble first and set Discord as the default. Nobody speaking: Discord has your microphone, so your squad hears you. A voice in Mumble: everything below it is turned down. You hold F9: Mumble has your microphone and Discord does not, and Discord is turned down because you are now "speaking" to a higher chat.

**Watching something while you chat.** Add the player under **Media**. Chat ducks it. It never ducks a chat.

**A profile for a different night.** Press **Profiles → Copy this profile…**, rename it, and change the order and the duck levels. Add a hotkey of kind *Switch profile*, or pick it from the toolbar or the tray. Each profile has its own priority order, default chat, duck levels and speech levels.

**Something you never want turned down.** Press **Leave alone** on its card (or choose it in the **⋮** menu). It applies to the active profile only, so another profile can still duck it. If a game only needs less ducking, not none, lower its role's slider instead: the Games slider sets how far every game is turned down.

**Adding a game.** Start it so that it is playing sound, then find it under **Other apps playing sound** and press **Add as game** (or drag it onto Games). Starting the game again later finds it. A program that is not obvious (such as Java) can be recognised by its Flatpak app id or the stream's name instead. Use **Edit…**, or `pamctl add-app --help`.

### Knowing where your microphone is

When the microphone moves to another chat, a short **beep** can say so, without you looking. Its pitch says which chat: highest for the first in the priority list, lower for the next. Turn it on, and set its volume, on the Ducking page. The volume cannot be zero. Switch the beep off instead.

On Plasma the same moment can also show a message on the screen, in the box Plasma uses for the volume: *Microphone: Mumble*. It needs no window and shows over a game. It follows the beep (turn the beep off and the message goes too), and has its own tick box on the Ducking page, **On-screen message**, in case you want the beep alone.

If you hold a key to talk to a chat that is not running, or is open but not in a voice channel, nobody can hear you. Rather than let a different chat quietly take the microphone, the app mutes all of them and tells you. If it then hears you speaking, a low falling warning tone plays, which is a different sound from the beep.

## Tuning speech detection

The defaults suit most setups. If a chat is ducking on keystrokes, or not ducking on quiet voices, tune it:

1. Open **Speech detection**. Make sure a chat is playing sound to you (join a voice channel and ask someone to talk). For Mumble on its own, turn on local loopback (see [Mumble](chat-setup.md#mumble)).
2. Press **Tune it for me…**. It listens for five seconds while you type and make the noises that should not duck anything, then five seconds while you talk, and puts the lines between the two. Nothing is changed until you accept it.
3. Watch the chart. If a cough crosses the green line, raise **A sound must last at least**. If the game pumps up and down between sentences, raise **Keep ducking after speech stops**.

From a terminal, `pamctl tune` does the same and `pamctl levels` shows a live meter.

## Profiles

A profile is a complete set of priorities and levels: the chat order, the default chat, how far to duck, whether holding a talk key also ducks the chats below, the speech levels, and which apps to leave alone. The built-in ones are:

| Profile | Chat order | Default chat | Chats / games / media duck to |
| --- | --- | --- | --- |
| **Command and control** (`ops`) | Mumble, then Discord | Discord | 75% / 90% / 20% |
| **Casual** | Discord, then Mumble | Discord | 50% / 50% / 35% |

Changes to a profile are saved at once. Switch from the toolbar, the tray, a hotkey, or `pamctl profile <id>`. `pamctl profiles` lists, adds, copies, renames and deletes them.

## The command line

`pamctl` talks to the daemon, so everything in the window has a command. The ones you will use:

| Command | What it does |
| --- | --- |
| `pamctl status` | The profile, who has the microphone, and what every app is doing. |
| `pamctl check` | The setup problems with the fix under each. Exits 0 when fine, 1 for warnings, 2 for errors. |
| `pamctl apps` | Every app and its role, plus anything playing that matches no rule. |
| `pamctl add-app "Name" game --binary name` | Add an app. Roles are `chat`, `game` and `media`. |
| `pamctl profile <id>` | Switch profile. |
| `pamctl set <setting> <value>` | Change a profile setting: `speech_start`, `speech_keep`, `speech_min_ms`, `attack_ms`, `hold_ms`, `release_ms`, `duck.chat`, `duck.game`, `duck.media`. |
| `pamctl hotkey list` / `add` / `edit` / `remove` | Manage hotkeys. |
| `pamctl leave-alone <app>` | Make the profile leave an app alone. |
| `pamctl unmute <chat>` | Unmute a chat's microphone, whoever muted it. |
| `pamctl pause` / `resume` | Switch the mixer off and on. |
| `pamctl log` | The daemon's recent log. |

The configuration is a plain file, `~/.config/priority-audio-mixer/config.toml`, which the daemon re-reads as you save it. A commented [default](../crates/pam-config/default.toml) is built in. `pamctl set` and the window both keep your comments when they change it.

## When something is wrong

The status line at the bottom of the Mixer page, and `pamctl check`, run the setup check. It reports in plain language and offers the fix. The most common ones:

| You see | What it means | What to do |
| --- | --- | --- |
| **Nobody can hear you**, or on the Mixer page "Discord is open, but not in a voice channel, so nobody hears you" | The chat that should hear you is not in a voice channel, so every chat is muted rather than a different one quietly taking your microphone. | Join the voice channel, or click **Make default** on another chat. |
| **Discord's microphone is muted** | You were speaking, but something other than this app muted it: the chat's own mute button, or a volume mixer. | Press the button, or run `pamctl unmute discord`. Avoid the chat's own mute while using this app. |
| **Discord also has F9 in Plasma** | Another app has the same key in Plasma's list of global shortcuts. Plasma gives a key to one app, so one of you never gets it. The app is named in the message. | Remove the key in that app's own keybinds, or in Plasma's shortcut settings (System Settings → Keyboard → Shortcuts), or choose another key here. Mumble's own shortcuts are not checked: see [chat-setup.md](chat-setup.md). |
| **Press F9 once to check it works** | A key that another app already owns is accepted but never arrives, so only a press proves it. | Press it. If nothing happens, change the key or free it in the other app (see [chat-setup.md](chat-setup.md)). |
| **… is on F12, not F9** | Plasma gave a different key than the one asked for. | Change the key, or free the one you wanted in Plasma's shortcut settings. |
| **Keyboards cannot be read** | Some hotkeys are read straight from the keyboard, which needs the `input` group. | `sudo usermod -aG input $USER`, then log out and in. |
| **A stream matches more than one app**, or **Nothing matches its rules right now** | An app's recognition rule is too wide, or the app is not running. | Open the app with **Edit…** and tighten the rule. |
| **Mumble did not accept the command** | Mumble is older than 1.3, or `mumble rpc` cannot reach it. | Update Mumble, and make sure it is running. |
| **Your config has a problem** | The file you edited is not valid. The previous settings stay in use. | Fix what it says, and save again. `pamd --check` also validates a file. |
| **No microphone is set up** | There is no default microphone, so there is nothing to route. | Choose one in Plasma's sound settings. |
| **Something else is also running** | Another tool that changes volumes. Two of them can undo each other. | Turn one off. |
| A volume stays turned down | The daemon died with something ducked. | Restart the daemon, which repairs it, or press **Pause the mixer**. |

The **Log** page (turn it on in Settings) shows each decision with its reason. That is the best thing to attach when you report a bug.
