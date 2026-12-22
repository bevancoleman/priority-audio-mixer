# Priority Audio Mixer

Automatic audio ducking for KDE Plasma on CachyOS and Arch. Pick who you talk to with a hotkey, and everything of lower priority ducks on its own: game, background music and lower-ranked voice chats.

> **Status: alpha, command line only.** The daemon (`pamd`) ducks, routes the microphone, handles hotkeys, repairs itself after a crash and applies config edits live. `pamctl` controls and tunes it. The Kirigami GUI is not built yet. Expect rough edges: see [the manual test guide](docs/testing.md) for what has been checked and what has not.

## What it does

- Give every audio app a role: game, media or voice chat, and rank your voice chats (for example Mumble above Discord).
- Send your microphone to exactly one chat at a time, switched by a hold or toggle hotkey.
- Duck lower-priority audio while a higher-priority chat is speaking, and restore it afterwards.
- Never leave anything muted or turned down, even if the daemon, an app or PipeWire crashes.
- Show it all in a Kirigami GUI where every change is live, with a setup check that flags problems.

Target: KDE Plasma 6 on Wayland, PipeWire with WirePlumber and pipewire-pulse, native (not Flatpak) Discord and Mumble.

## Install

Releases publish an Arch package, a binary tarball and a source tarball, each with a SHA-256 checksum and a build provenance attestation:

```sh
gh attestation verify priority-audio-mixer-*.pkg.tar.zst --repo bevancoleman/priority-audio-mixer
sudo pacman -U priority-audio-mixer-*.pkg.tar.zst
systemctl --user enable --now pamd.service
```

An AUR package is planned (how it gets there: [docs/packaging.md](docs/packaging.md)).

## Quick start

```sh
cp crates/pam-config/default.toml ~/.config/priority-audio-mixer/config.toml   # then edit the app rules
pamd --check          # validates the config
pamd                  # or: systemctl --user enable --now pamd.service
pamctl status         # profile, who has the microphone, what each app is doing
pamctl check          # setup problems, with the fix under each
pamctl tune           # picks the speech thresholds from 5 s of typing and 5 s of talking
pamctl levels         # live level meter with the thresholds drawn on it
pamctl set speech_start 0.15      # change a setting; comments in your config are kept
pamctl profile casual             # switch profile (saved)
```

Edits to the config file apply while the daemon runs. Stopping the daemon puts every volume and microphone back, and if it dies instead, the next start repairs what it left.
## The window

The Kirigami window shows what is playing and what is ducked, and switches profile. It needs Qt 6 and Kirigami, so it is built separately: `cd crates/pam-gui && cargo run` while `pamd` runs. It is only the Now page so far.

## Build from source

```sh
git clone https://github.com/bevancoleman/priority-audio-mixer
cd priority-audio-mixer
cargo build --release --locked
```

Or build the package the way CI does: `cd packaging/arch && makepkg -si` (after a tagged release).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Pull request titles must follow [Conventional Commits](https://www.conventionalcommits.org/), because releases are generated from them.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option. Unless you state otherwise, any contribution you submit is dual licensed as above, with no additional terms.
