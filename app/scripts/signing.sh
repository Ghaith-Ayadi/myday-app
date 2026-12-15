#!/usr/bin/env bash
# Looks after the maintainer's signing keys (see docs/signing.md). None of it is needed to build
# MyDay from source: scripts/install-mac.sh signs ad hoc when there are no keys.
#
#   scripts/signing.sh status              what exists, where the passwords are, when it was backed up
#   scripts/signing.sh to-keychain         move the two passwords from files beside the keys into the login Keychain
#   scripts/signing.sh backup [folder]     one encrypted disk image of everything needed to sign and update
#   scripts/signing.sh check-backup <dmg>  confirm a backup opens with its passphrase
#   scripts/signing.sh use self|developer-id   which identity signs releases
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=scripts/lib-signing.sh
source "$ROOT/scripts/lib-signing.sh"
SIGN="$(signing_dir)"
die() { echo "$*" >&2; exit 1; }
have() { [[ -e "$1" ]] && echo "yes" || echo "MISSING"; }

keychain_file() { ls "$SIGN"/*-signing.keychain-db 2>/dev/null | head -1; }

status() {
  echo "Signing folder: $SIGN"
  [[ -d "$SIGN" ]] || { echo "  not there: this Mac builds ad hoc, and cannot publish releases."; return 0; }
  echo "  updater key (updater.key):           $(have "$SIGN/updater.key")"
  echo "  updater public key (updater.key.pub): $(have "$SIGN/updater.key.pub")"
  echo "  self-signed identity (keychain file): $([[ -n "$(keychain_file)" ]] && echo yes || echo MISSING)"
  echo "  updater key password:                 $(signing_password_place "$UPDATER_PW_ITEM" "$SIGN/updater.pass")"
  echo "  signing keychain password:            $(signing_password_place "$KEYCHAIN_PW_ITEM" "$SIGN/p12.pass")"
  if [[ -f "$SIGN/.last-backup" ]]; then
    echo "  last backup:                          $(cat "$SIGN/.last-backup")"
  else
    echo "  last backup:                          NEVER"
  fi
  local dev
  dev="$(developer_id_name)"
  echo "  releases are signed with:             $(signing_identity_choice)"
  echo "  Developer ID in the keychain:         ${dev:-none}"
  if [[ -f "$SIGN/updater.key.pub" ]]; then
    local want have_key
    want=$(tr -d '\n' < "$SIGN/updater.key.pub")
    have_key=$(node -e 'console.log(require(process.argv[1]).plugins.updater.pubkey)' "$ROOT/src-tauri/tauri.conf.json" 2>/dev/null || true)
    if [[ "$want" == "$have_key" ]]; then
      echo "  app trusts this updater key:          yes"
    else
      echo "  app trusts this updater key:          NO (tauri.conf.json has another public key)"
    fi
  fi
  signing_backup_warning
}

# Moves one password: reads the file, stores it in the login Keychain, reads it back, and only then
# offers to delete the file.
move_one() { # <item> <file> <what it is>
  local item="$1" file="$2" what="$3" pw back answer
  if [[ ! -f "$file" ]]; then
    echo "  $what: $(signing_password_place "$item" "$file") (no file to move)"
    return 0
  fi
  pw=$(cat "$file")
  [[ -n "$pw" ]] || die "$file is empty"
  security add-generic-password -a "$USER" -s "$item" -l "MyDay: $what" -U -w "$pw"
  back=$(security find-generic-password -a "$USER" -s "$item" -w)
  [[ "$back" == "$pw" ]] || die "The Keychain did not give back the same password for $what. Nothing was deleted."
  echo "  $what: now in the login Keychain (item $item)."
  printf "  Delete %s? Only after you have a backup (scripts/signing.sh backup). [y/N] " "$file"
  read -r answer || answer=""
  if [[ "$answer" == "y" || "$answer" == "Y" ]]; then
    rm -f "$file"
    echo "  deleted."
  else
    echo "  kept. The Keychain copy is used first either way."
  fi
}

to_keychain() {
  [[ -d "$SIGN" ]] || die "No signing folder at $SIGN"
  move_one "$UPDATER_PW_ITEM" "$SIGN/updater.pass" "updater key password"
  move_one "$KEYCHAIN_PW_ITEM" "$SIGN/p12.pass" "signing keychain password"
}

# Reads the backup passphrase twice without showing it (or takes MYDAY_BACKUP_PASSPHRASE).
ask_passphrase() {
  if [[ -n "${MYDAY_BACKUP_PASSPHRASE:-}" ]]; then
    PASSPHRASE="$MYDAY_BACKUP_PASSPHRASE"
    return 0
  fi
  local again
  printf "Passphrase for the backup (keep it in your password manager, not on this Mac only): " >&2
  read -rs PASSPHRASE; echo >&2
  printf "Again: " >&2
  read -rs again; echo >&2
  [[ "$PASSPHRASE" == "$again" ]] || die "The two passphrases differ."
  [[ ${#PASSPHRASE} -ge 12 ]] || die "Use at least 12 characters."
}

backup() {
  [[ -d "$SIGN" ]] || die "No signing folder at $SIGN"
  local dest="${1:-$HOME/Documents}" stage out pw
  [[ -d "$dest" ]] || die "No folder $dest"
  out="$dest/MyDay-signing-$(date +%Y-%m-%d).dmg"
  [[ ! -e "$out" ]] || die "$out already exists. Move it away first."
  ask_passphrase
  stage=$(mktemp -d)
  chmod 700 "$stage"
  trap 'rm -rf "$stage"' EXIT
  mkdir "$stage/signing"
  # Everything in the folder: the updater key, the self-signed identity, the certificate.
  cp -Rp "$SIGN"/. "$stage/signing/"
  rm -f "$stage/signing/.last-backup"
  # The passwords too, wherever they live now: without them the keys in the image are useless.
  {
    echo "Passwords for the keys in this image. Made $(date +%Y-%m-%d) by scripts/signing.sh backup."
    if pw=$(signing_password "$UPDATER_PW_ITEM" "$SIGN/updater.pass"); then echo "updater key password: $pw"; else echo "updater key password: NOT FOUND"; fi
    if pw=$(signing_password "$KEYCHAIN_PW_ITEM" "$SIGN/p12.pass"); then echo "signing keychain password: $pw"; else echo "signing keychain password: NOT FOUND"; fi
  } > "$stage/signing/PASSWORDS.txt"
  cp "$ROOT/docs/signing.md" "$stage/signing/HOW-TO-RESTORE.md" 2>/dev/null || true
  printf '%s' "$PASSPHRASE" | hdiutil create -quiet -encryption AES-256 -stdinpass -volname "MyDay signing" -srcfolder "$stage/signing" -format UDZO "$out"
  rm -rf "$stage"
  trap - EXIT
  # Proof that it opens with the passphrase just typed.
  printf '%s' "$PASSPHRASE" | hdiutil imageinfo -stdinpass "$out" >/dev/null || die "The image was made but does not open with that passphrase: $out"
  date "+%Y-%m-%d %H:%M  $out" > "$SIGN/.last-backup"
  echo "Backup: $out"
  echo "Now put that file in two places that are not this Mac (your password manager's documents, an"
  echo "external drive), and the passphrase in your password manager. Then you may delete it from here."
}

check_backup() {
  local f="${1:?usage: scripts/signing.sh check-backup <dmg>}"
  [[ -f "$f" ]] || die "No file $f"
  if [[ -n "${MYDAY_BACKUP_PASSPHRASE:-}" ]]; then
    PASSPHRASE="$MYDAY_BACKUP_PASSPHRASE"
  else
    printf "Passphrase: " >&2
    read -rs PASSPHRASE; echo >&2
  fi
  printf '%s' "$PASSPHRASE" | hdiutil imageinfo -stdinpass "$f" >/dev/null || die "It does not open with that passphrase."
  echo "It opens. To restore: open it in Finder, copy the folder to ~/.myday-signing, read HOW-TO-RESTORE.md."
}

use_identity() {
  [[ -d "$SIGN" ]] || die "No signing folder at $SIGN"
  case "${1:-}" in
    self)
      rm -f "$SIGN/identity"
      echo "Releases are signed with the self-signed identity in $SIGN."
      ;;
    developer-id)
      [[ -n "$(developer_id_name)" ]] || die "No 'Developer ID Application' identity in the keychain yet. See docs/signing.md, Going public."
      xcrun notarytool history --keychain-profile "$(notary_profile)" >/dev/null 2>&1 || die "No notarytool profile '$(notary_profile)'. See docs/signing.md, Going public."
      echo "developer-id" > "$SIGN/identity"
      echo "Releases are now signed with: $(developer_id_name), and notarized."
      echo "The first release signed this way makes macOS ask each tester for their permissions once more."
      ;;
    *) die "usage: scripts/signing.sh use self|developer-id" ;;
  esac
}

case "${1:-status}" in
  status) status ;;
  to-keychain) to_keychain ;;
  backup) shift; backup "${1:-}" ;;
  check-backup) shift; check_backup "${1:-}" ;;
  use) shift; use_identity "${1:-}" ;;
  *) sed -n '2,10p' "$0"; exit 1 ;;
esac
