#!/usr/bin/env bash
# One-off: makes the key that signs the pacman repository.
#
#   scripts/pacman-signing-key.sh BACKUP_FILE
#
# Writes the private key to BACKUP_FILE (keep it somewhere safe, outside this repository), stores
# it as the Actions secret PACMAN_SIGNING_KEY, and writes the public half to
# packaging/pacman/priority-audio-mixer.asc for you to commit. See docs/packaging.md.
set -euo pipefail

[ $# -eq 1 ] || { echo "usage: $0 BACKUP_FILE" >&2; exit 2; }
backup=$(realpath -m "$1")
cd "$(dirname "$0")/.."
public=packaging/pacman/priority-audio-mixer.asc

for file in "$backup" "$public"; do
	[ ! -e "$file" ] || { echo "$file already exists; not replacing a signing key" >&2; exit 1; }
done
case $backup in
"$PWD"/*) echo "keep the private key outside the repository" >&2; exit 1 ;;
esac
gh auth status >/dev/null

GNUPGHOME=$(mktemp -d)
export GNUPGHOME
trap 'gpgconf --kill all; rm -rf "$GNUPGHOME"' EXIT
gpg --batch --passphrase '' --quick-generate-key 'Priority Audio Mixer packages' ed25519 sign never
(umask 077 && gpg --armor --export-secret-keys >"$backup")
gh secret set PACMAN_SIGNING_KEY <"$backup"
gpg --armor --export >"$public"

echo
gpg --show-keys --fingerprint "$public"
echo "Private key: $backup"
echo "Now commit $public."
