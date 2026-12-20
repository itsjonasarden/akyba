#!/bin/sh
# Proves a change to the design code drew nothing differently: pictures the same set of screens,
# offscreen, in light and dark, with one build and then another, and counts the pixels that
# differ. A move or an extraction in chrome/ must count 0 everywhere. Not part of `pnpm health`:
# it runs real windows, about a minute and a half for each build.
#
#   pixel-check.sh shoot <binary> <folder>   pictures every screen into <folder>
#   pixel-check.sh diff <before> <after>     the pixels that differ, per picture; exits 1 if any do
#
# The binary is built with `--features capture`. Every run has its own settings, a made-up HOME and
# the demo projects (scripts/demo), so nothing real shows and nothing of yours is touched; its
# window opens behind the others and closes itself. PIXEL_CHECK_JOBS runs that many at once (3).
set -eu
here="$(cd "$(dirname "$0")/../.." && pwd)"

# Each screen: its name, then the variables that show it (spike.rs lists them all). Four panes or
# fewer, made-up agents, and nothing that waits on the network.
screens() {
  cat <<'EOF'
gallery AKYBA_GALLERY=1
grid AKYBA_PANES=2 AKYBA_FAKE_AGENTS=1 AKYBA_FAKE_STATES=working,needs-you
grid-empty AKYBA_PANES=0
confirm AKYBA_PANES=1 AKYBA_CONFIRM=close
menu-pane AKYBA_PANES=2 AKYBA_FAKE_AGENTS=1 AKYBA_MENU=pane
menu-repo AKYBA_PANES=1 AKYBA_REPO_MENU=1
help AKYBA_PANES=1 AKYBA_HELP=1
history AKYBA_PANES=1 AKYBA_HISTORY=1
changes AKYBA_PANES=1 AKYBA_SIDEBAR_TAB=changes
pull-requests AKYBA_PANES=1 AKYBA_FAKE_PULL_REQUESTS=1 AKYBA_PULL_REQUESTS_OPEN=1
new-agent AKYBA_PANES=1 AKYBA_TICKET_PICKER=1
ticket-filters AKYBA_PANES=1 AKYBA_TICKET_FILTERS=1
palette AKYBA_PANES=1 AKYBA_PALETTE=commands
editor AKYBA_PANES=1 AKYBA_OPEN_FILE=README.md
onboarding AKYBA_PANES=1 AKYBA_ONBOARDING=agents
automations AKYBA_PANES=1 AKYBA_AUTOMATIONS=1
dropdown AKYBA_PANES=1 AKYBA_OPEN_SETTINGS=1 AKYBA_SETTINGS_SECTION=appearance AKYBA_CHOICE_OPEN=appearance
settings-general AKYBA_PANES=1 AKYBA_OPEN_SETTINGS=1 AKYBA_SETTINGS_SECTION=general
settings-permissions AKYBA_PANES=1 AKYBA_OPEN_SETTINGS=1 AKYBA_SETTINGS_SECTION=permissions
settings-appearance AKYBA_PANES=1 AKYBA_OPEN_SETTINGS=1 AKYBA_SETTINGS_SECTION=appearance
settings-agents AKYBA_PANES=1 AKYBA_OPEN_SETTINGS=1 AKYBA_SETTINGS_SECTION=agents
settings-repositories AKYBA_PANES=1 AKYBA_OPEN_SETTINGS=1 AKYBA_SETTINGS_SECTION=repositories
settings-terminal AKYBA_PANES=1 AKYBA_OPEN_SETTINGS=1 AKYBA_SETTINGS_SECTION=terminal
settings-editor AKYBA_PANES=1 AKYBA_OPEN_SETTINGS=1 AKYBA_SETTINGS_SECTION=editor
settings-integrations AKYBA_PANES=1 AKYBA_OPEN_SETTINGS=1 AKYBA_SETTINGS_SECTION=integrations
settings-devices AKYBA_PANES=1 AKYBA_OPEN_SETTINGS=1 AKYBA_SETTINGS_SECTION=devices
settings-keyboard AKYBA_PANES=1 AKYBA_OPEN_SETTINGS=1 AKYBA_SETTINGS_SECTION=keyboard
EOF
}

shoot() {
  binary="$1"
  out="$(mkdir -p "$2" && cd "$2" && pwd)"
  world="$(mktemp -d "${TMPDIR:-/tmp}/pixel-check.XXXXXX")"
  sh "$here/scripts/demo/make-project.sh" "$world" >/dev/null 2>&1
  # Stand-ins for every tool that could reach an account, and a copy of the binary, so another
  # build landing in the target folder mid-run changes nothing.
  mkdir -p "$world/home" "$world/bin"
  for tool in gh claude codex agy security open; do
    printf '#!/bin/sh\nexit 1\n' >"$world/bin/$tool" && chmod +x "$world/bin/$tool"
  done
  cp "$binary" "$world/app"
  screens | while read -r name variables; do
    for look in light dark; do
      echo "$name $look $variables"
    done
  done | xargs -P "${PIXEL_CHECK_JOBS:-3}" -L 1 sh -c '
    world="$1"; out="$2"; here="$3"; name="$4"; look="$5"; shift 5
    user="$world/user-$name-$look"
    mkdir -p "$user"
    printf "{\"appearance\": \"%s\", \"onboarding_seen\": 999}\n" "$look" >"$user/settings.json"
    env HOME="$world/home" PATH="$world/bin:$PATH" GIT_CONFIG_NOSYSTEM=1 \
      SHELL="$here/scripts/demo/shell.sh" AKYBA_AGENTS=claude,codex,agy \
      AKYBA_USER_DATA="$user" AKYBA_PROJECT="$world/akyba" \
      AKYBA_SCREENSHOT="$out/$name-$look.png" AKYBA_SCREENSHOT_AFTER=6 AKYBA_QUIT_AFTER=8 \
      "$@" "$world/app" >"$user/run.log" 2>&1 || echo "$name $look: the run failed, see $user/run.log"
    [ -f "$out/$name-$look.png" ] || echo "$name $look: no picture"
  ' sh "$world" "$out" "$here"
  [ -n "${PIXEL_CHECK_KEEP:-}" ] || rm -rf "$world"
  echo "$(ls "$out" | grep -c '\.png$') pictures in $out"
}

case "${1:-}" in
  shoot) shoot "$2" "$3" ;;
  diff) uv run --quiet --script "$here/scripts/design/pixel-diff.py" "$2" "$3" ;;
  *)
    echo "usage: pixel-check.sh shoot <binary> <folder> | diff <before> <after>" >&2
    exit 2
    ;;
esac
