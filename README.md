# Priority Audio Mixer

Automatic audio ducking for KDE Plasma on CachyOS and Arch. Pick who you talk to with a hotkey, and everything of lower priority ducks on its own: game, background music and lower-ranked voice chats.

> **Status: pre-alpha.** The design is final, the code is being built milestone by milestone. Nothing here controls audio yet. See [`docs/design.md`](docs/design.md) and the [spike results](docs/spikes.md).

## What it will do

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

An AUR package is planned.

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
