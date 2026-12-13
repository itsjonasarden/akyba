#!/bin/sh
# The agent test matrix: every scenario against real agents, driven the way the phone drives them.
# It spends real tokens (small prompts), so it isn't part of pnpm health. See AGENTS.md.
#   pnpm agents-test [claude|codex|antigravity|all]
set -e
cd "$(dirname "$0")/.."
cargo build -q -p akyba --features capture
cargo run -q -p akyba-phone --example agents_test -- target/debug/akyba "$@"
