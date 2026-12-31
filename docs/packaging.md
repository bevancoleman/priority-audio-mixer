# Packaging for Arch and CachyOS

To install, see [install.md](install.md). This page is about how the packages are built and published.

Each release, the release workflow:

1. Builds both packages (`priority-audio-mixer`, the daemon and `pamctl`, and
   `priority-audio-mixer-gui`, the window) from the tagged source with `packaging/arch/PKGBUILD`,
   attests them, and attaches them to the GitHub release.
2. Calls `.github/workflows/pacman-repo.yml`, which downloads those packages, checks their
   attestations, signs them, and publishes them as a pacman repository.

The `PKGBUILD` in the repo has `sha256sums=('SKIP')`. The release workflow fills in the real
checksum (`updpkgsums`), so the `PKGBUILD` attached to a release has it.

## The pacman repository

The repository is the set of assets on one fixed GitHub release, tagged `pacman-repo`, which the
workflow creates the first time. Its URL never changes. It holds the packages, their signatures,
and the database (`priority-audio-mixer.db` and `.files`) built by `scripts/pacman-repo.sh`. The
database lists only the newest version. Older package files stay as assets and can be deleted.

While assets are being replaced, a `pacman -Sy` can fail for a few seconds. Trying again fixes it.

## One-off setup: the signing key

Until this is done the `pacman-repo` job fails, and nothing unsigned is ever published.

1. Make the key. This needs `gpg` and a logged-in `gh`, and takes a path outside the repository
   for a copy of the private key:
   ```sh
   scripts/pacman-signing-key.sh ~/pam-signing-key.asc
   ```
   It sets the `PACMAN_SIGNING_KEY` Actions secret and writes the public key to
   `packaging/pacman/priority-audio-mixer.asc`.
2. Move the private key copy somewhere safe, such as a password manager. It has no passphrase.
3. Upload the public key to a keyserver, which is where users fetch it from. It cannot be
   removed afterwards:
   ```sh
   curl https://keyserver.ubuntu.com/pks/add --data-urlencode keytext@packaging/pacman/priority-audio-mixer.asc
   ```
4. Commit the public key, put its fingerprint in `README.md` and `install.md`, and merge.
5. To publish a release that already exists, without waiting for the next one:
   ```sh
   gh workflow run pacman-repo.yml -f tag=v0.1.5
   ```

The same command republishes after a failed run. Naming an older tag rolls the repository back to
it, though `pacman -Syu` does not downgrade anyone who already has the newer one.

If the key is lost or leaks, make a new one (delete the old public key file first). Every user then
has to trust the new key, as in [install.md](install.md).

## Notes

- The package installs the daemon's systemd user unit (`/usr/lib/systemd/user/pamd.service`) but
  does not enable it: Arch packages do not turn services on, and a package cannot do it for each
  user. So after installing, a person starts it once with
  `systemctl --user enable --now pamd.service`, and `priority-audio-mixer.install` prints that.
  Pressing **Start** in the window also starts it, until the next login. Reading keys from the
  keyboard (when the desktop portal cannot be used) needs membership of the `input` group.
- To get it into CachyOS's own repositories, file a
  [package request](https://wiki.cachyos.org/support/submitting_package_requests). CachyOS
  decides whether to take it.
