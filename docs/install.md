# Installing from a GitHub release

Every release on the [releases page](https://github.com/bevancoleman/priority-audio-mixer/releases) has everything needed to install on Arch Linux and CachyOS, with no other repository and no account. This is the way to install until an AUR package is up (see [packaging.md](packaging.md)).

## What a release contains

| File | What it is |
| --- | --- |
| `priority-audio-mixer-VERSION-1-x86_64.pkg.tar.zst` | The daemon (`pamd`), the command line (`pamctl`) and the systemd user service. |
| `priority-audio-mixer-gui-VERSION-1-x86_64.pkg.tar.zst` | The window. It needs the package above. |
| `SHA256SUMS-pacman` | Checksums of the two packages (releases from 0.1.2). |
| `priority-audio-mixer-vVERSION-x86_64-linux.tar.gz` | The `pamd` and `pamctl` binaries only, for other distributions. |
| `priority-audio-mixer-vVERSION-source.tar.gz` | The source. |
| `SHA256SUMS` | Checksums of the two tarballs. |
| `PKGBUILD`, `.SRCINFO`, `priority-audio-mixer.install` | The package recipe, to build the packages yourself (the `.install` file from 0.1.2). |

Every `.tar.gz` and `.pkg.tar.zst` also has a build provenance attestation: a signed statement from GitHub that the file was built by this repository's release workflow from the tagged source.

## Install on Arch or CachyOS

Download the packages from the newest release. Both releases so far are marked "Pre-release", which hides them from GitHub's "latest" link, so this finds the newest by tag instead:

```sh
mkdir -p ~/pam && cd ~/pam
tag=$(gh release list -R bevancoleman/priority-audio-mixer --limit 1 --json tagName --jq '.[0].tagName')
gh release download "$tag" -R bevancoleman/priority-audio-mixer -p '*.pkg.tar.zst' -p 'SHA256SUMS*'
```

Without the `gh` command line tool, open the release in a browser and download the two `.pkg.tar.zst` files.

**Check them** (recommended):

```sh
sha256sum -c SHA256SUMS-pacman                  # from 0.1.2; lists both packages
for f in *.pkg.tar.zst; do gh attestation verify "$f" --repo bevancoleman/priority-audio-mixer; done
```

The checksum catches a damaged download. The attestation shows the file was built by this repository's release workflow, so it also catches a swapped file. `gh attestation verify` prints "Verification succeeded" on a terminal and exits 0; if it prints an error, or exits with anything else, do not install that file. (Tested against the real 0.1.1 packages: they pass, and a copy with one byte added fails.)

**Install both packages in one command**, so pacman sees that the window needs the daemon:

```sh
sudo pacman -U priority-audio-mixer-*.pkg.tar.zst
```

Only the daemon, with no window (a headless machine, or if you only want `pamctl`): install just the daemon file, `priority-audio-mixer-[0-9]*.pkg.tar.zst`.

The packages are not signed with a GPG key, which `pacman -U` accepts for a file on disk by default (`LocalFileSigLevel = Optional`). The checksum and the attestation are the checks.

### Turn the service on

The package installs the daemon as a systemd *user* service but does not turn it on: Arch packages do not enable services, and a package cannot do it for each user. Do it once:

```sh
systemctl --user enable --now pamd.service
```

That starts it now and on every login. No administrator password is asked for, because it is a user service. Then open **Priority Audio Mixer** from the application menu (or run `pam-gui`), and see the [user guide](guide.md). From 0.1.2, pacman prints this command at the end of the install.

If you skip `enable`, the window's **Start** button (Settings, or the banner on the Now page) starts the daemon until you next log out.

Reading hotkeys on Plasma goes through the desktop's shortcut service. Keys that a chat app also uses are read straight from the keyboard instead, which needs you in the `input` group: `sudo usermod -aG input $USER`, then log out and in. The window's setup check tells you if it applies.

## Upgrade

Releases are not in a repository, so there is nothing for `pacman -Syu` to pick up. Repeat the download and `pacman -U` steps for the new release. Your config (`~/.config/priority-audio-mixer/config.toml`) is kept. A running daemon keeps the old version until it is restarted:

```sh
systemctl --user restart pamd.service
```

To see which version you have: `pamd --version`, or `pacman -Q priority-audio-mixer`.

## Uninstall

```sh
systemctl --user disable --now pamd.service     # puts every volume and microphone back
sudo pacman -R priority-audio-mixer-gui priority-audio-mixer
```

That leaves your own files: the config in `~/.config/priority-audio-mixer/` and the daemon's state in `~/.local/state/priority-audio-mixer/`. Delete those directories for a clean slate.

## Build the packages yourself

To build from the recipe in a release, instead of using the prebuilt files (this also needs `base-devel`, `cargo`, `clang`, `qt6-base`, `qt6-declarative`, `qt6-svg`, `kirigami`, `qqc2-desktop-style` and `libpulse`):

```sh
mkdir -p ~/pam-build && cd ~/pam-build
tag=$(gh release list -R bevancoleman/priority-audio-mixer --limit 1 --json tagName --jq '.[0].tagName')
gh release download "$tag" -R bevancoleman/priority-audio-mixer -p PKGBUILD -p priority-audio-mixer.install
makepkg -si
```

`makepkg` downloads the source tarball for that tag and checks it. The release's `PKGBUILD` has the tarball's checksum filled in. (For 0.1.1 there is no `.install` file, and its `PKGBUILD` does not name one, so leave that `-p` off.)

## Other distributions

The `x86_64-linux` tarball has `pamd` and `pamctl` (the daemon and the command line) and the licences. Unpack it, put the two programs on your `PATH`, and copy [`packaging/systemd/pamd.service`](../packaging/systemd/pamd.service) to `~/.config/systemd/user/` (change its `ExecStart` to where you put `pamd`), then `systemctl --user daemon-reload` and `systemctl --user enable --now pamd.service`. It needs PipeWire with `pipewire-pulse` and WirePlumber.

The window needs Qt 6 and Kirigami, so there is no tarball for it. Build it from the source tarball (`cd crates/pam-gui && cargo build --release --locked`), or manage the daemon with `pamctl` alone. The window looks for the service through systemd and never starts a daemon of its own, so the unit above is needed for its Start and Stop buttons.
