# Packaging for Arch and CachyOS

To install from a release without the AUR, see [install.md](install.md).

The release workflow already builds both packages (`priority-audio-mixer`, the daemon and
`pamctl`, and `priority-audio-mixer-gui`, the window) from the tagged source, attests them, and
attaches them to the GitHub release with a `PKGBUILD` and `.SRCINFO`. This page is about getting
the same `PKGBUILD` onto the AUR, so that `paru -S priority-audio-mixer-gui` works on Arch and
CachyOS (CachyOS ships `paru` and `yay`).

The `PKGBUILD` in the repo has `sha256sums=('SKIP')`, which the AUR does not want for a release
tarball. The release workflow fills in the real checksum (`updpkgsums`). So push the one from
the release, or let the `aur` job do it.

## One-off setup

1. Make an account at <https://aur.archlinux.org>.
2. Make a key used only for the AUR, and add its public half under *My Account → SSH Public Key*:
   ```sh
   ssh-keygen -t ed25519 -f ~/.ssh/aur -C "aur"
   cat ~/.ssh/aur.pub
   ```
3. Check the package in a clean chroot before the first push (`devtools` provides `pkgctl`):
   ```sh
   tag=$(gh release list --limit 1 --json tagName --jq '.[0].tagName')
   gh release download "$tag" -p PKGBUILD -p .SRCINFO -p priority-audio-mixer.install -D /tmp/pam-aur
   cd /tmp/pam-aur && pkgctl build        # or: makepkg -si
   namcap PKGBUILD *.pkg.tar.zst           # from the `namcap` package
   ```
4. Push the first version. The AUR creates the repository on the first push, and the branch must
   be `master`:
   ```sh
   git clone ssh://aur@aur.archlinux.org/priority-audio-mixer.git
   cd priority-audio-mixer
   cp /tmp/pam-aur/PKGBUILD /tmp/pam-aur/.SRCINFO /tmp/pam-aur/priority-audio-mixer.install .
   # Add your name and email to the "# Maintainer:" line first.
   git add PKGBUILD .SRCINFO priority-audio-mixer.install
   git commit -m "Initial import"
   git push origin HEAD:master
   ```
   One repository serves both packages: the AUR shows a page for `priority-audio-mixer` and one
   for `priority-audio-mixer-gui`.

## Automatic updates on each release

After that, the `aur` job in `.github/workflows/release.yml` pushes every new release. It stays
off until you turn it on:

```sh
gh secret set AUR_SSH_PRIVATE_KEY < ~/.ssh/aur          # the private key from step 2
gh variable set AUR_COMMIT_NAME  --body "Your Name"     # shown in the AUR's public history
gh variable set AUR_COMMIT_EMAIL --body "you@example.com"
gh variable set AUR_PUBLISH      --body true
```

The commit name and email are public on the AUR, so they are variables you set, not values in the
repository. The job runs only after the package has built in the `arch-package` job, so a release
that does not build is never pushed. To pause publishing, set `AUR_PUBLISH` to anything else.

## After it is on the AUR

- Update the README's Install section (it says "An AUR package is planned").
- To get it into CachyOS's own repositories (not needed for `paru -S` to work), file a package
  request with a link to the AUR page: <https://wiki.cachyos.org/support/submitting_package_requests>.
  CachyOS decides whether to take it.
- The package installs the daemon's systemd user unit (`/usr/lib/systemd/user/pamd.service`) but
  does not enable it: Arch packages do not turn services on, and a package cannot do it for each
  user. So after installing, a person starts it once with
  `systemctl --user enable --now pamd.service`, and `priority-audio-mixer.install` prints that
  after `pacman -S` and after a build from the AUR. Pressing **Start** in the window also starts
  it, until the next login. Reading keys from the keyboard (when the desktop portal cannot be
  used) needs membership of the `input` group.
- The `.install` file travels with the `PKGBUILD`: it is a release asset, and the `aur` job pushes
  it to the AUR repository with `assets:`.
