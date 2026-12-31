#!/usr/bin/env bash
# Signs Arch packages and builds the pacman repository database for them.
#
#   scripts/pacman-repo.sh PACKAGE_DIR OUT_DIR
#
# Every *.pkg.tar.zst in PACKAGE_DIR goes into OUT_DIR, which ends up holding exactly the files to
# serve. The signing key is the only secret key in the gpg home (set GNUPGHOME), with no
# passphrase. Needs gpg and repo-add (from pacman). See docs/packaging.md.
set -euo pipefail

repo=priority-audio-mixer
[ $# -eq 2 ] || { echo "usage: $0 PACKAGE_DIR OUT_DIR" >&2; exit 2; }
packages=$1
out=$2

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp "$packages"/*.pkg.tar.zst "$work/"
for package in "$work"/*.pkg.tar.zst; do
	gpg --batch --yes --detach-sign --no-armor --output "$package.sig" "$package"
done
(cd "$work" && repo-add --sign "$repo.db.tar.gz" ./*.pkg.tar.zst)

mkdir -p "$out"
cp "$work"/*.pkg.tar.zst "$work"/*.pkg.tar.zst.sig "$out/"
# repo-add makes NAME.db a link to NAME.db.tar.gz. pacman asks for NAME.db, and a release asset
# cannot be a link, so copy what each link points to.
for file in "$repo.db" "$repo.files"; do
	cp -L "$work/$file" "$out/$file"
	cp -L "$work/$file.sig" "$out/$file.sig"
done
