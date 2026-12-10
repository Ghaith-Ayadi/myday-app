# Shared by release.sh, install-mac.sh and signing.sh. Sourced, never run.
# See docs/signing.md for what each key is and how to back it up.

# Where the maintainer's keys live. Never in the repo.
signing_dir() {
  local d="${MYDAY_SIGNING_DIR:-${UPTIME_SIGNING_DIR:-$HOME/.myday-signing}}"
  [[ -d "$d" ]] || d="$HOME/.uptime-signing"
  printf '%s' "$d"
}

# The two passwords, as items in the login Keychain (account: this user).
KEYCHAIN_PW_ITEM="myday-signing-keychain-password"   # unlocks <dir>/*-signing.keychain-db
UPDATER_PW_ITEM="myday-updater-key-password"         # decrypts <dir>/updater.key

# Prints a password: from the login Keychain, else from the old file beside the keys (until
# `scripts/signing.sh to-keychain` has moved it). Fails when it is in neither.
#   signing_password <keychain item> <old file>
signing_password() {
  local pw
  if pw=$(security find-generic-password -a "$USER" -s "$1" -w 2>/dev/null) && [[ -n "$pw" ]]; then
    printf '%s' "$pw"
    return 0
  fi
  if [[ -f "$2" ]]; then
    pw=$(cat "$2")
    printf '%s' "$pw"
    return 0
  fi
  return 1
}

# Where a password is kept now: "keychain", "file" or "missing".
signing_password_place() {
  if security find-generic-password -a "$USER" -s "$1" >/dev/null 2>&1; then
    printf 'keychain'
  elif [[ -f "$2" ]]; then
    printf 'file'
  else
    printf 'missing'
  fi
}

# Which identity signs releases: "self" (the self-signed one in the signing folder, the default)
# or "developer-id" (Apple's, with notarization). It is a deliberate choice, kept in
# <dir>/identity, because changing it makes macOS ask every tester for their permissions again.
signing_identity_choice() {
  local f
  f="$(signing_dir)/identity"
  if [[ -f "$f" ]] && [[ "$(tr -d '[:space:]' < "$f")" == "developer-id" ]]; then
    printf 'developer-id'
  else
    printf 'self'
  fi
}

# The Developer ID Application identity in the keychain, by name, or nothing.
developer_id_name() {
  security find-identity -v -p codesigning 2>/dev/null | awk -F'"' '/Developer ID Application/ { print $2; exit }'
}

# The notarytool profile (made once with `xcrun notarytool store-credentials`).
notary_profile() {
  printf '%s' "${MYDAY_NOTARY_PROFILE:-myday-notary}"
}

# Warns when the keys have no backup, or changed since the last one.
signing_backup_warning() {
  local d marker f
  d="$(signing_dir)"
  marker="$d/.last-backup"
  if [[ ! -f "$marker" ]]; then
    echo "  WARNING: the signing keys have never been backed up. Run: scripts/signing.sh backup" >&2
    return 0
  fi
  for f in "$d/updater.key" "$d"/*-signing.keychain-db "$d/signing.p12"; do
    if [[ -f "$f" && "$f" -nt "$marker" ]]; then
      echo "  WARNING: $(basename "$f") changed since the last backup. Run: scripts/signing.sh backup" >&2
      return 0
    fi
  done
}
