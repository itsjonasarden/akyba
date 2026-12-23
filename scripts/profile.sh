#!/bin/sh
# `pnpm profile [idle|busy|agents|interaction|all] [seconds]`: Akyba built with Tracy's zones (the
# `profiling` feature), run over the demo projects in a scripted spike while tracy-capture records it,
# then each run's zones exported with tracy-csvexport and summed up by scripts/profile-report.mjs.
#
#   idle         4 panes with made-up agents and nothing printing
#   busy         8 panes printing (scripts/profile-load.mjs: half redraw like an agent, half stream logs)
#   agents       8 panes like agents at work: a still screen and a spinner line that changes
#   interaction  4 busy panes while the script switches panes, types, scrolls, opens the editor, a
#                change's diff, the history and the assistants
#
# `pnpm profile samply busy` records the same run with samply instead (a CPU flame view, no Tracy),
# and `pnpm profile soak [idle|busy] [seconds]` runs a grid without Tracy and samples its CPU and
# memory every 30 s (600 s by default). Everything goes to target/profile/<date>/: <run>.tracy (open it in the Tracy app,
# 0.14 or newer), <run>.zones.csv, <run>.report.md.
#
# The window opens behind the others and never comes forward, with its own settings and a made-up
# HOME in a temporary folder. With `AKYBA_HIDDEN=1` (during a meeting) nothing shows at all, but a
# hidden window is drawn on a timer of its own, about 9 times a second, so its frame times hold and
# its frame rate doesn't. Needs tracy-capture and tracy-csvexport 0.14 on the PATH (or TRACY_CAPTURE and
# TRACY_CSVEXPORT), and samply for `samply` (or SAMPLY).
set -eu
cd "$(dirname "$0")/.."
repo="$PWD"

tool="tracy"
if [ "${1:-}" = samply ] || [ "${1:-}" = soak ]; then tool="$1"; shift; fi
scenario="${1:-all}"
seconds="${2:-45}"
[ "$tool" = soak ] && scenario="${1:-busy}" && seconds="${2:-600}"
capture="${TRACY_CAPTURE:-tracy-capture}"
csvexport="${TRACY_CSVEXPORT:-tracy-csvexport}"
target="${CARGO_TARGET_DIR:-target}"
out="$target/profile/$(date +%Y-%m-%d-%H%M%S)"
mkdir -p "$out"

if [ "$tool" = tracy ]; then
  for needed in "$capture" "$csvexport"; do
    command -v "$needed" >/dev/null || { echo "$needed isn't on the PATH (Tracy 0.14's capture and csvexport)" >&2; exit 1; }
  done
  cargo build --profile profiling -p akyba --features profiling
else
  samply="${SAMPLY:-samply}"
  [ "$tool" = samply ] && { command -v "$samply" >/dev/null || { echo "samply isn't on the PATH (or set SAMPLY)" >&2; exit 1; }; }
  # Without Tracy: what ships, with symbols.
  cargo build --profile profiling -p akyba
fi
bin="$target/profiling/akyba"

home=$(mktemp -d "${TMPDIR:-/tmp}/akyba-profile.XXXXXX")
trap 'rm -rf "$home"' EXIT
sh scripts/demo/make-project.sh "$home" >/dev/null
# A made-up HOME, so nothing reads or changes your agents' settings, and stand-ins for the tools
# that could reach your accounts or the Keychain.
mkdir -p "$home/home" "$home/bin"
for stand_in in gh claude codex agy security open; do
  printf '#!/bin/sh\nexit 1\n' >"$home/bin/$stand_in" && chmod +x "$home/bin/$stand_in"
done

load="node $repo/scripts/profile-load.mjs $((seconds + 30))"
# Steps a person would take, three times over: other panes, typing, the editor, history, the
# assistants, a maximised pane, bigger and smaller text (which redraws every pane).
round="run Next pane ;; type echo hello from the profiler ;; key enter ;; wait 1 ;; run Next pane ;; \
type ls ;; key enter ;; wait 1 ;; run Show or hide the editor ;; wait 2 ;; run Show or hide the editor ;; \
wait 1 ;; run History ;; wait 2 ;; key escape ;; run Assistants: they watch your sources and tell you what matters ;; \
wait 3 ;; key escape ;; run Maximise the pane ;; wait 1 ;; run Maximise the pane ;; \
run Bigger text in terminals and files ;; wait 1 ;; run Usual text size ;; wait 1"
steps="wait 5 ;; $round ;; $round ;; $round"

# One run: its settings, its projects, and the environment for what it shows.
run() {
  name="$1"
  shift
  rm -rf "$home/settings-$name"
  # Setup already seen, so the grid opens.
  mkdir -p "$home/settings-$name" &&
    echo '{"onboarding_seen": 1, "hints_seen": ["needs-you", "pull-request"]}' >"$home/settings-$name/settings.json"
  echo "== $name ($seconds s)"
  set -- env HOME="$home/home" PATH="$home/bin:$PATH" GIT_CONFIG_NOSYSTEM=1 SHELL="$repo/scripts/demo/shell.sh" \
    AKYBA_USER_DATA="$home/settings-$name" AKYBA_PROJECT="$home/akyba" \
    AKYBA_MORE_REPOS="$home/akyba-phone:$home/akyba-site" AKYBA_FAKE_AGENTS=1 \
    AKYBA_QUIT_AFTER=$((seconds + 8)) "$@"
  case "$tool" in
    tracy)
      "$@" "$bin" >"$out/$name.log" 2>&1 &
      app=$!
      # The client keeps what happens until the capture connects; it only has to be listening.
      until nc -z 127.0.0.1 8086 2>/dev/null; do sleep 0.1; done
      "$capture" -o "$out/$name.tracy" -f -s "$seconds" >"$out/$name.capture.log" 2>&1 || true
      wait "$app" || true
      "$csvexport" "$out/$name.tracy" >"$out/$name.zones.csv"
      "$csvexport" -e "$out/$name.tracy" >"$out/$name.self.csv"
      "$csvexport" -u -f "Window::" "$out/$name.tracy" >"$out/$name.events.csv"
      "$csvexport" -m "$out/$name.tracy" >"$out/$name.messages.csv"
      "$csvexport" -u -p "$out/$name.tracy" >"$out/$name.plots.csv" 2>/dev/null || true
      node scripts/profile-report.mjs "$out" "$name" "$seconds" >"$out/$name.report.md"
      cat "$out/$name.report.md"
      ;;
    samply)
      # samply starts Akyba itself: it can't follow it through a system binary such as env.
      "$@" "$samply" record --save-only --no-open --unstable-presymbolicate -o "$out/$name.samply.json.gz" -- "$bin" \
        >"$out/$name.log" 2>&1 || true
      echo "samply load $out/$name.samply.json.gz"
      ;;
    soak)
      "$@" "$bin" >"$out/$name.log" 2>&1 &
      pid=$!
      sleep 10
      # cpu_time is the CPU the app has used so far (minutes:seconds): its slope is the average load,
      # where ps's percent is a decaying estimate.
      echo "seconds,cpu_percent,rss_kb,cpu_time,footprint" >"$out/$name.soak.csv"
      started=$(date +%s)
      while kill -0 "$pid" 2>/dev/null; do
        sample=$(ps -o %cpu=,rss=,time= -p "$pid" 2>/dev/null | awk '{print $1","$2","$3}')
        footprint=$(footprint -p "$pid" 2>/dev/null | awk '/phys_footprint:/ {print $2 $3; exit}')
        [ -n "$sample" ] && echo "$(( $(date +%s) - started )),$sample,$footprint" >>"$out/$name.soak.csv"
        sleep 30
      done
      cat "$out/$name.soak.csv"
      ;;
  esac
}

case "$scenario" in idle | all) run idle AKYBA_PANES=4 ;; esac
case "$scenario" in busy | all) run busy AKYBA_PANES=8 AKYBA_COMMAND="$load" ;; esac
case "$scenario" in agents | all) run agents AKYBA_PANES=8 AKYBA_COMMAND="$load agent" ;; esac
case "$scenario" in
  interaction | all)
    run interaction AKYBA_PANES=4 AKYBA_COMMAND="$load" AKYBA_STEPS="$steps" AKYBA_WHEEL=900,600 \
      AKYBA_OPEN_FILE="$home/akyba/crates/akyba-core/src/tour.rs" AKYBA_REVIEW=1
    ;;
esac
echo "Captures in $out"
