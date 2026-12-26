#!/usr/bin/env bash
# Installs, updates and uninstalls Paralign for real, checking each step. It changes the user's
# PATH and Start menu, so it only runs on a throwaway machine such as GitHub's.
#
#   CI=true scripts/test-windows-installer.sh path/to/setup.exe
set -euo pipefail
[ "${CI:-}" = true ] || { echo "This changes your PATH and Start menu. It's meant for CI." >&2; exit 1; }
# Keep Git Bash from reading /OPTIONS as paths, so taskkill and reg take single slashes here.
export MSYS2_ARG_CONV_EXCL='*'

setup=$1
app="$(cygpath -u "$LOCALAPPDATA")/Programs/Paralign"
data="$(cygpath -u "$APPDATA")/Paralign"
link="$(cygpath -u "$APPDATA")/Microsoft/Windows/Start Menu/Programs/Paralign.lnk"
desktop="$(cygpath -u "$(powershell -NoProfile -Command "[Environment]::GetFolderPath('Desktop')" | tr -d '\r')")/Paralign.lnk"
log="$(cygpath -u "$RUNNER_TEMP")/setup.log"
settings="$(cygpath -u "$RUNNER_TEMP")/sessions-before.json"
window_works=no
app_ran=no

fail() { echo "::error::$*"; cat "$log" 2>/dev/null || true; exit 1; }
user_path() { reg query 'HKCU\Environment' /v Path | tr -d '\r' | sed -nE 's/^ +Path +REG_[A-Z_]+ +//p'; }
# Without /SUPPRESSMSGBOXES a failing setup would wait here for a click.
run_setup() { timeout 120 "$setup" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART "/LOG=$(cygpath -w "$log")" "$@"; }
install() { run_setup "$@" || fail "setup ended with $?"; }

running() { tasklist /FI "IMAGENAME eq paralign.exe" | grep -qi '^paralign.exe'; }
# There is no unsaved work in CI, so Paralign is simply ended.
stop_app() {
  taskkill /F /IM paralign.exe > /dev/null 2>&1 || true
  for _ in $(seq 10); do running || break; sleep 1; done
  if running; then fail "paralign.exe didn't end"; fi
}
# Setup opened Paralign, or tried to: the second argument is what its log then says.
opened() {
  if [ "$window_works" = yes ]; then
    for _ in $(seq 20); do running && break; sleep 1; done
    running || fail "$1"
    app_ran=yes
    stop_app
  else
    tr -d '\r' < "$log" | grep -A 3 -e "$2" | grep -qiF "$(cygpath -w "$app/paralign.exe")" || fail "$1"
  fi
}

# Keeps a file open until release. Shared for reading only, it can't be renamed, replaced or
# deleted. With "Read, Delete" it can be renamed, as a running program can, but also deleted, which a running one can't.
held=$(cygpath -u "$RUNNER_TEMP")/held
hold() {
  rm -f "$held"
  powershell -NoProfile -WindowStyle Hidden -Command "
    \$file = [IO.File]::Open('$(cygpath -w "$1")', 'Open', 'Read', '${2:-Read}')
    New-Item '$(cygpath -w "$held")' | Out-Null
    while (Test-Path '$(cygpath -w "$held")') { Start-Sleep -Milliseconds 200 }
    \$file.Close()" & holder=$!
  for _ in $(seq 30); do [ -e "$held" ] && return; sleep 1; done
  fail "couldn't hold $1 open"
}
release() { rm -f "$held"; wait "$holder" || true; }

# Paralign writes its own sessions.json once it has run, so then only our choice is compared.
kept() {
  if [ "$app_ran" = yes ]; then
    grep -qE '"no_update_check": *true' "$data/sessions.json" || fail "a setting was changed"
  else
    cmp "$data/sessions.json" "$settings" || fail "the settings were changed"
  fi
  [ ! -e "$desktop" ] || fail "a desktop shortcut nobody asked for was added"
}

reg add 'HKCU\Environment' /v Path /t REG_EXPAND_SZ /d '%USERPROFILE%\keep me;C:\Also Keep' /f > /dev/null
before=$(user_path)

echo "== Install"
install
[ -f "$app/paralign.exe" ] && [ -f "$app/LICENSE.txt" ] || fail "the files are missing"
[ -f "$link" ] || fail "the Start menu entry is missing"
[ "$(user_path)" = "$before;$(cygpath -w "$app")" ] || fail "PATH didn't gain the folder once: $(user_path)"
[ ! -e "$desktop" ] || fail "a desktop shortcut nobody asked for was added"

# A setting of our own, to see it survive every update. It also keeps Paralign from looking online.
mkdir -p "$data"
echo '{"no_update_check":true}' > "$data/sessions.json"
cp "$data/sessions.json" "$settings"

"$app/paralign.exe" & window=$!
sleep 5
if kill -0 "$window" 2>/dev/null && running; then
  echo "paralign is running"
  window_works=yes
  app_ran=yes
  stop_app
else
  echo "paralign can't open a window on this machine, so a held file stands in for a running copy"
fi

echo "== Update, with Paralign running"
# Extra bytes at the end tell the old program from the new, and don't stop it running.
printf old >> "$app/paralign.exe"
if [ "$window_works" = yes ]; then
  "$app/paralign.exe" & window=$!
  sleep 5
  running || fail "paralign didn't start"
else
  hold "$app/paralign.exe" 'Read, Delete'
fi
echo old > "$app/LICENSE.txt"
install
if [ "$window_works" = yes ]; then
  kill -0 "$window" 2>/dev/null || fail "the running paralign was closed, but should keep going"
else
  kill -0 "$holder" 2>/dev/null || fail "the held paralign.exe was let go"
fi
[ -f "$app/paralign.exe" ] || fail "the new paralign.exe isn't in place"
# The held file can't be written, so a new one in its place means the old one was moved aside.
if tail -c 3 "$app/paralign.exe" | grep -q old; then fail "paralign.exe wasn't replaced"; fi
# Setup deletes the moved-aside file when it can. A running program can't be deleted, but the held file can.
if [ "$window_works" = yes ]; then
  [ -f "$app/paralign.exe.old" ] || fail "the running paralign.exe wasn't moved aside"
fi
[ "$(head -c 3 "$app/LICENSE.txt")" != old ] || fail "the files weren't replaced"
[ "$(user_path)" = "$before;$(cygpath -w "$app")" ] || fail "PATH changed on update: $(user_path)"
kept
if [ "$window_works" = yes ]; then stop_app; else release; fi
sleep 2

echo "== Update again, once that copy has stopped"
install
[ ! -e "$app/paralign.exe.old" ] || fail "the old paralign.exe wasn't cleaned up"
kept

echo "== Update from inside Paralign, which opens it again"
install /REOPEN=1
opened "paralign wasn't opened again" '-- Run entry --'
kept

echo "== An update that fails while copying, started from inside Paralign"
printf old >> "$app/paralign.exe"
hold "$app/LICENSE.txt"
if run_setup /REOPEN=1; then fail "setup said it worked, with LICENSE.txt held open"; fi
[ -f "$app/paralign.exe" ] || fail "paralign.exe is missing after a failed update"
tail -c 3 "$app/paralign.exe" | grep -q old || fail "paralign.exe isn't the old one after a failed update"
[ ! -e "$app/paralign.exe.old" ] || fail "paralign.exe.old was left behind by a failed update"
[ "$(user_path)" = "$before;$(cygpath -w "$app")" ] || fail "PATH changed on a failed update: $(user_path)"
opened "the old paralign wasn't opened again" 'Opening the old'
kept
release

echo "== Update again, now that nothing is in the way"
install
if tail -c 3 "$app/paralign.exe" | grep -q old; then fail "paralign.exe wasn't replaced"; fi
[ ! -e "$app/paralign.exe.old" ] || fail "paralign.exe.old wasn't cleaned up"
kept

echo "== Uninstall"
# The right-click entries, as src/explorer.rs writes them once the person switches them on.
keys=(
  'HKCU\Software\Classes\*\shell\Paralign.1.Pick'
  'HKCU\Software\Classes\*\shell\Paralign.2.Compare'
  'HKCU\Software\Classes\Directory\shell\Paralign.1.Pick'
  'HKCU\Software\Classes\Directory\shell\Paralign.2.Compare'
)
exe_w=$(cygpath -w "$app/paralign.exe")
for key in "${keys[@]}"; do
  reg add "$key" /v MUIVerb /d 'Paralign' /f > /dev/null
  reg add "$key\command" /ve /d "\"$exe_w\" --pick-left \"%1\"" /f > /dev/null
done
reg add 'HKCU\Software\Paralign' /v LeftToCompare /d 'C:\left.txt' /f > /dev/null
keys+=('HKCU\Software\Paralign')

timeout 120 "$app/unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART || fail "uninstall ended with $?"
for _ in $(seq 30); do [ -e "$app" ] || break; sleep 1; done
[ ! -e "$app" ] || fail "files were left behind: $(ls "$app")"
[ ! -e "$link" ] || fail "the Start menu entry was left behind"
[ "$(user_path)" = "$before" ] || fail "PATH wasn't restored: $(user_path)"
for key in "${keys[@]}"; do
  if reg query "$key" > /dev/null 2>&1; then fail "$key was left behind"; fi
done
[ -f "$data/sessions.json" ] || fail "the settings were deleted"
echo "All good"
