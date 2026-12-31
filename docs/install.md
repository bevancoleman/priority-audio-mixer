# Installing

On Arch Linux and CachyOS, install from the project's own pacman repository, so that `pacman -Syu` upgrades the mixer along with everything else. The repository is served from the project's GitHub releases, and needs no account.

## Add the repository

**1. Trust the signing key** (once). The packages and the repository database are signed, and pacman refuses them until you trust the key:

```sh
sudo pacman-key --recv-keys 7523567733DEA071E369FBB1B72F46DA907FE1BB --keyserver keyserver.ubuntu.com
sudo pacman-key --lsign-key 7523567733DEA071E369FBB1B72F46DA907FE1BB
```

If the keyserver cannot be reached, fetch the same key from this repository instead, then run the `--lsign-key` line above:

```sh
curl -fsSLO https://raw.githubusercontent.com/bevancoleman/priority-audio-mixer/main/packaging/pacman/priority-audio-mixer.asc
sudo pacman-key --add priority-audio-mixer.asc
```

**2. Add the repository** to the end of `/etc/pacman.conf`:

```ini
[priority-audio-mixer]
Server = https://github.com/bevancoleman/priority-audio-mixer/releases/download/pacman-repo
```

**3. Install:**

```sh
sudo pacman -Syu priority-audio-mixer-gui       # the window, which brings the daemon with it
```

Only the daemon, with no window (a headless machine, or if you only want `pamctl`): `sudo pacman -Syu priority-audio-mixer`.

If you installed the packages by hand before, the same command moves you to the repository. Your config is kept.

### Turn the service on

The package installs the daemon as a systemd *user* service but does not turn it on: Arch packages do not enable services, and a package cannot do it for each user. Do it once:

```sh
systemctl --user enable --now pamd.service
```

That starts it now and on every login. No administrator password is asked for, because it is a user service. Then open **Priority Audio Mixer** from the application menu (or run `pam-gui`), and see the [user guide](guide.md). From 0.1.2, pacman prints this command at the end of the install.

You can also start it from the window: **Start it** on the Mixer page's warning, **Start** on the Settings page, or **Start the background service** in the tray icon's menu. These start it only until you log out, so run `enable` as above to have it start at every login.

Reading hotkeys on Plasma goes through the desktop's shortcut service. Keys that a chat app also uses are read straight from the keyboard instead, which needs you in the `input` group: `sudo usermod -aG input $USER`, then log out and in. The window's setup check tells you if it applies.

## Upgrade

`sudo pacman -Syu` picks up new releases. A running daemon keeps the old version until it is restarted:

```sh
systemctl --user restart pamd.service
```

To see which version you have: `pamd --version`, or `pacman -Q priority-audio-mixer`.

## Uninstall

```sh
systemctl --user disable --now pamd.service     # puts every volume and microphone back
sudo pacman -R priority-audio-mixer-gui priority-audio-mixer
```

To remove the repository too, delete its two lines from `/etc/pacman.conf`, and remove the key with `sudo pacman-key --delete 7523567733DEA071E369FBB1B72F46DA907FE1BB`.

That leaves your own files: the config in `~/.config/priority-audio-mixer/` and the daemon's state in `~/.local/state/priority-audio-mixer/`. Delete those directories for a clean slate.

## Download a release by hand

Every version on the [releases page](https://github.com/bevancoleman/priority-audio-mixer/releases) also has its own files, for installing one version or checking where it came from. (The `pacman repository` entry there is the repository itself.)

| File | What it is |
| --- | --- |
| `priority-audio-mixer-VERSION-1-x86_64.pkg.tar.zst` | The daemon (`pamd`), the command line (`pamctl`) and the systemd user service. |
| `priority-audio-mixer-gui-VERSION-1-x86_64.pkg.tar.zst` | The window. It needs the package above. |
| `SHA256SUMS-pacman` | Checksums of the two packages (releases from 0.1.2). |
| `priority-audio-mixer-vVERSION-x86_64-linux.tar.gz` | The `pamd` and `pamctl` binaries only, for other distributions. |
| `priority-audio-mixer-vVERSION-source.tar.gz` | The source. |
| `SHA256SUMS` | Checksums of the two tarballs. |
| `PKGBUILD`, `priority-audio-mixer.install` | The package recipe, to build the packages yourself (the `.install` file from 0.1.2). |

Every `.tar.gz` and `.pkg.tar.zst` also has a build provenance attestation: a signed statement from GitHub that the file was built by this repository's release workflow from the tagged source.

```sh
mkdir -p ~/pam && cd ~/pam
tag=$(gh release list -R bevancoleman/priority-audio-mixer --json tagName --jq 'map(select(.tagName | startswith("v")))[0].tagName')
gh release download "$tag" -R bevancoleman/priority-audio-mixer -p '*.pkg.tar.zst' -p 'SHA256SUMS*'
sha256sum -c SHA256SUMS-pacman
for f in *.pkg.tar.zst; do gh attestation verify "$f" --repo bevancoleman/priority-audio-mixer; done
sudo pacman -U priority-audio-mixer-*.pkg.tar.zst
```

Do not install a file that fails either check. The release files have no GPG signature beside them, which `pacman -U` accepts for a file on disk by default (`LocalFileSigLevel = Optional`).

## Build the packages yourself

To build from the recipe in a release, instead of using the prebuilt files (this also needs `base-devel`, `cargo`, `clang`, `qt6-base`, `qt6-declarative`, `qt6-svg`, `kirigami`, `qqc2-desktop-style` and `libpulse`):

```sh
mkdir -p ~/pam-build && cd ~/pam-build
tag=$(gh release list -R bevancoleman/priority-audio-mixer --json tagName --jq 'map(select(.tagName | startswith("v")))[0].tagName')
gh release download "$tag" -R bevancoleman/priority-audio-mixer -p PKGBUILD -p priority-audio-mixer.install
makepkg -si
```

`makepkg` downloads the source tarball for that tag and checks it. The release's `PKGBUILD` has the tarball's checksum filled in. (For 0.1.1 there is no `.install` file, and its `PKGBUILD` does not name one, so leave that `-p` off.)

## Other distributions

The `x86_64-linux` tarball has `pamd` and `pamctl` (the daemon and the command line) and the licences. Unpack it, put the two programs on your `PATH`, and copy [`packaging/systemd/pamd.service`](../packaging/systemd/pamd.service) to `~/.config/systemd/user/` (change its `ExecStart` to where you put `pamd`), copy [`packaging/desktop/io.github.bevancoleman.PriorityAudioMixer.desktop`](../packaging/desktop/io.github.bevancoleman.PriorityAudioMixer.desktop) to `~/.local/share/applications/` (change its `Exec` to match; without it the desktop portal refuses global shortcuts), then `systemctl --user daemon-reload` and `systemctl --user enable --now pamd.service`. It needs PipeWire with `pipewire-pulse` and WirePlumber.

The window needs Qt 6 and Kirigami, so there is no tarball for it. Build it from the source tarball (`cd crates/pam-gui && cargo build --release --locked`), or manage the daemon with `pamctl` alone. The window looks for the service through systemd and never starts a daemon of its own, so the unit above is needed for its Start and Stop buttons.
