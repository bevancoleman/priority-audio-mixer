# Priority Audio Mixer

Automatic audio ducking for KDE Plasma on CachyOS and Arch. Hold a key to talk to one voice chat, and everything of lower priority ducks on its own: the game, your music and the other chat. Let go, and it all comes back.

> **Status: alpha (0.1).** It works end to end, with a Kirigami window, a tray icon, hotkeys and a command line tool. It has been tested mostly against stand-in apps, so expect rough edges with real Discord and Mumble. [The manual test guide](docs/testing.md) lists what has been checked on a real desktop and what has not.

![The Mixer page while Mumble is speaking: Discord, the game and the music are turned down, and the microphone is on Discord](docs/images/now-talking.png)

*The Mixer page while someone is speaking in Mumble, which ranks above Discord. Discord, the game and the music are turned down, each by its own amount. The screenshots use stand-in apps, not real ones.*

## What it does

- **Ducks by priority.** You rank your voice chats (for example Mumble above Discord). While a chat is speaking, everything that ranks below it is turned down: lower-ranked chats, then games, then media. Higher-ranked sound is never touched.
- **Routes your microphone to one chat at a time.** Hold a key to talk to a chat. The others are muted at the microphone, so nobody hears you by accident. Let go and the microphone goes back to your default chat.
- **Hears speech, not noise.** It listens to what each chat plays to you, and it only ducks when the sound is long and loud enough to be a voice. A "Tune it for me" button picks the levels from ten seconds of you typing and talking.
- **Never leaves anything muted or turned down.** Stop the daemon and every volume and microphone is put back. If it dies instead, the next start repairs what it left. Ducking never mutes: only the talk logic does.
- **Profiles.** Keep different priorities and duck levels for different situations, and switch with a hotkey or from the tray.
- **Tells you what is wrong.** A setup check watches PipeWire, hotkeys, app rules and your microphone, and says what to fix.
- **Everything is live.** Every change in the window applies at once and is saved to a plain config file that you can also edit by hand.

Target: KDE Plasma 6 on Wayland, PipeWire with WirePlumber and pipewire-pulse, and the native (not Flatpak) Discord and Mumble. Any other chat app that plays through PipeWire can be added by hand.

## How it works

Two programs run side by side. `pamd` is a background daemon. It reads PipeWire, works out each app's volume and each microphone's mute state, and applies them. `pam-gui` is the window. It only displays and edits, so closing it never stops the ducking.

```mermaid
flowchart LR
    keys[Hotkeys] --> pamd
    chats["Chat apps<br/>(what they play to you)"] -->|level meters| pamd
    pamd["pamd<br/>the daemon"] -->|"volume<br/>and mute"| pw[(PipeWire)]
    pw --- apps["Chats, game, music,<br/>your microphone"]
    pamd <-->|D-Bus| gui["pam-gui<br/>the window"]
    pamd <-->|D-Bus| ctl["pamctl<br/>the command line"]
```

The rules are short:

| Situation | Discord | Mumble | Game | Media | Your microphone |
| --- | --- | --- | --- | --- | --- |
| Nobody speaking | normal | normal | normal | normal | Discord (the default) |
| Someone speaks in Discord | normal | normal | 90% | 20% | unchanged |
| Someone speaks in Mumble | 75% | normal | 90% | 20% | unchanged |
| You hold the Mumble key | 75% | normal | 90% | 20% | Mumble, Discord muted |
| You let go | normal | normal | normal | normal | back to Discord |

The percentages are of your own volume for that app, and are the defaults of the `ops` profile (Mumble above Discord). Each one is a slider. [The design document](docs/design.md) has the full rules.

## Install

On Arch or CachyOS, add the project's pacman repository. Once, trust the key that signs it:

```sh
sudo pacman-key --recv-keys 7523567733DEA071E369FBB1B72F46DA907FE1BB --keyserver keyserver.ubuntu.com
sudo pacman-key --lsign-key 7523567733DEA071E369FBB1B72F46DA907FE1BB
```

If the keyserver cannot be reached, fetch the same key from this repository instead, then run the `--lsign-key` line above:

```sh
curl -fsSLO https://raw.githubusercontent.com/bevancoleman/priority-audio-mixer/main/packaging/pacman/priority-audio-mixer.asc
sudo pacman-key --add priority-audio-mixer.asc
```

Add this to the end of `/etc/pacman.conf`:

```ini
[priority-audio-mixer]
Server = https://github.com/bevancoleman/priority-audio-mixer/releases/download/pacman-repo
```

Then install, and turn the service on:

```sh
sudo pacman -Syu priority-audio-mixer-gui
systemctl --user enable --now pamd.service
```

You can also start it from the window: **Start it** on the Mixer page's warning, **Start** on the Settings page, or **Start the background service** in the tray icon's menu. These start it only until you log out, so run `enable` as above to have it start at every login.

New releases arrive with your normal `pacman -Syu`. Open **Priority Audio Mixer** from the application menu (or run `pam-gui`); the first time, it walks you through setup. **[Installing](docs/install.md)** has how to verify, upgrade, uninstall and build the packages yourself, and what to do on other distributions.

## Documentation

- **[Installing](docs/install.md):** add the pacman repository, verify, upgrade and uninstall.
- **[User guide](docs/guide.md):** a tour of the window, everyday use, profiles, tuning, the command line, and fixing problems.
- **[Setting up Discord and Mumble](docs/chat-setup.md):** the settings in each app that make this work best, and the ones that get in the way.
- [Design](docs/design.md): the rules, the architecture and the decisions behind them.
- [Ideas for later](docs/ideas.md): features that are not planned, such as smarter speech detection.
- [Testing](docs/testing.md): the automated tests, the manual test list, and what is not covered.
- [Packaging](docs/packaging.md): how the Arch packages and the pacman repository are made.

## A quick look around

The pages are listed in a sidebar on the left, which **Collapse** shrinks to icons. **Mixer** is the live view shown above.

| | |
| --- | --- |
| ![Hotkeys page](docs/images/hotkeys.png) | ![Speech detection page](docs/images/speech.png) |
| **Hotkeys.** Hold or toggle keys that talk to a chat, mute everything or switch profile. | **Speech detection.** A live chart with the two lines that decide when a chat counts as speaking. |
| ![Ducking page](docs/images/ducking.png) | ![First-run setup](docs/images/setup-1.png) |
| **Ducking.** How far each kind of sound is turned down, and how fast. | **First-run setup.** Which chats you use, their order and your talk key, in three steps. |

## Command line

Everything in the window can also be done from a terminal, which is handy for scripts and for a machine with no desktop:

```sh
pamctl status                    # profile, who has the microphone, what each app is doing
pamctl check                     # setup problems, with the fix under each
pamctl tune                      # picks the speech thresholds from 5 s of typing and 5 s of talking
pamctl levels                    # live level meter with the thresholds drawn on it
pamctl profile casual            # switch profile (saved)
pamctl pause                     # switch the mixer off, and put everything back
pamctl set duck.game 0.4         # change a setting; comments in your config are kept
```

The daemon reads `~/.config/priority-audio-mixer/config.toml` (the [default](crates/pam-config/default.toml) is built in) and applies edits while it runs. `pamd --check` validates a file.

## Build from source

```sh
git clone https://github.com/bevancoleman/priority-audio-mixer
cd priority-audio-mixer
cargo build --release --locked                        # the daemon and pamctl
cd crates/pam-gui && cargo build --release --locked   # the window: needs Qt 6 and Kirigami
```

Or build the package the way CI does: `cd packaging/arch && makepkg -si` (after a tagged release).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Pull request titles must follow [Conventional Commits](https://www.conventionalcommits.org/), because releases are generated from them.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option. Unless you state otherwise, any contribution you submit is dual licensed as above, with no additional terms.
