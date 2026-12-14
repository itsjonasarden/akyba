#!/bin/sh
# `pnpm demo`: Akyba on made-up copies of its own repos, to look around or show it off. Agents in
# every state, groups, issues in the side panel (made up, never sent anywhere), the history,
# uncommitted changes, and in akyba-site a database diagram and a type error for the language server.
#
# Nothing of yours is touched: the demo has its own settings folder and its own projects, in
# $TMPDIR/akyba-demo, made again on every run.
set -eu
cd "$(dirname "$0")/.."

home="${TMPDIR:-/tmp}/akyba-demo"
sh scripts/demo/make-project.sh "$home"
cargo build --release -p akyba
sh scripts/sign-local.sh target/release/akyba

SHELL="$PWD/scripts/demo/shell.sh" \
AKYBA_USER_DATA="$home/settings" \
AKYBA_PROJECT="$home/akyba" \
AKYBA_MORE_REPOS="$home/akyba-phone:$home/akyba-site" \
AKYBA_PANES=5 \
AKYBA_FAKE_AGENTS=1 \
AKYBA_FAKE_STATES=working,needs-you,your-turn,working,shell \
AKYBA_FAKE_GROUPS="Onboarding,Other Macs,Release 0.7" \
AKYBA_FAKE_TICKETS=1 \
AKYBA_FAKE_USAGE=1 \
AKYBA_OPEN_FILE="$home/akyba/crates/akyba-core/src/tour.rs" \
  exec target/release/akyba
