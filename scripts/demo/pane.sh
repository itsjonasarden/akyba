#!/bin/sh
# What the first five demo panes show, by `AKYBA_PANE_ID`: tests running, a question waiting for
# you, finished work, a build, a dev server. Made up, for `pnpm demo` and the screenshots.
g='\033[32m'; r='\033[31m'; y='\033[33m'; b='\033[34m'; c='\033[36m'; d='\033[2m'; B='\033[1m'; n='\033[0m'
# Another Mac's demo starts further down (`AKYBA_DEMO_PANES_FROM=8` shows 9, 10, 11 in its first three).
pane=$(( ${AKYBA_PANE_ID:-0} + ${AKYBA_DEMO_PANES_FROM:-0} ))
case "$pane" in
1)
printf "${d}\$${n} cargo test -p akyba-core tour\n"
printf "   ${g}Compiling${n} akyba-core v0.6.0\n"
printf "    ${g}Finished${n} test profile in 4.1s\n\n"
printf "running 7 tests\n"
printf "test tour::off_screen_is_skipped ... ${g}ok${n}\n"
printf "test tour::stops_keep_their_order ... ${g}ok${n}\n"
printf "test tour::simulator_needs_xcode ... ${g}ok${n}\n"
printf "test tour::keys_step_through ... ${y}running${n}\n"
;;
2)
printf "${d}\$${n} git log --oneline v0.6.0.. | wc -l\n"
printf "      23\n\n"
printf "${y}${B}?${n} ${B}Which notes go in 0.7?${n}\n\n"
printf "  ${c}❯ Other Macs, simulator${n}  ${d}5${n}\n"
printf "    All since 0.6.0         ${d}23${n}\n"
printf "    Only the fixes           ${d}9${n}\n\n"
printf "${d}  ↑↓ choose · enter confirm${n}\n"
;;
3)
printf "${d}\$${n} git diff --stat main\n"
printf " crates/akyba/src/simulator.rs   | ${g}48 +++${n}\n"
printf " crates/akyba/src/machines.rs    | ${g}22 +${n}${r}-${n}\n"
printf " crates/akyba-core/src/phone.rs  | ${g}14 +${n}${r}-${n}\n"
printf " 3 files changed, ${g}84 insertions(+)${n}, ${r}4 deletions(-)${n}\n\n"
printf "${g}●${n} Taps reach Studio's simulator,\n  scaled to points in ${b}simulator.rs${n}.\n\n"
printf "  ${g}✓${n} clippy  ${g}✓${n} test  ${g}✓${n} fmt\n"
;;
4)
printf "${d}\$${n} cargo clippy -p akyba -- -D warnings\n"
printf "    ${g}Checking${n} akyba-core v0.6.0\n"
printf "    ${g}Checking${n} akyba v0.6.0\n\n"
printf "${d}\$${n} pnpm health\n"
printf "  ${g}✓${n} fmt   ${g}✓${n} clippy\n"
printf "  ${y}…${n} cargo test ${d}(412 of 610)${n}\n"
;;
5)
printf '\033]0;Dev server\007'
printf "${d}\$${n} pnpm --dir ../akyba-site dev\n\n"
printf " ${B}astro${n}  v5.2.0 ${g}ready${n} in 312 ms\n\n"
printf " ┃ Local    ${c}http://localhost:4321/${n}\n"
printf " ┃ Network  ${d}use --host to expose${n}\n\n"
printf "${d}09:41:07${n} [200] / ${d}4ms${n}\n"
printf "${d}09:41:09${n} [200] /download ${d}6ms${n}\n"
;;
6)
printf "${d}\$${n} cargo test -p akyba-core onboarding\n"
printf "test onboarding::a_ready_agent_skips_its_step ... ${g}ok${n}\n"
printf "test onboarding::nothing_left_goes_to_the_tour ... ${y}running${n}\n"
;;
7)
printf "${d}\$${n} cargo test -p akyba hints\n"
printf "test hints::each_shows_once ... ${g}ok${n}\n"
printf "test hints::got_it_is_kept ... ${g}ok${n}\n\n"
printf "${g}●${n} A hint shows once; Got it is kept\n  in settings.\n"
;;
8)
printf "${d}\$${n} cargo test -p akyba machines\n"
printf "    ${g}Finished${n} test profile in 3.8s\n"
printf "test machines::lists_the_repos_prs ... ${y}running${n}\n"
;;
9)
printf "${d}\$${n} cargo run -p akyba-relay\n"
printf "    ${g}Finished${n} dev profile in 2.3s\n"
printf "     ${g}Running${n} target/debug/akyba-relay\n\n"
printf "relay on :7392\n"
printf "${d}09:40:12${n} phone linked  ${d}studio${n}\n"
printf "${d}09:40:58${n} mac asleep, holding 2 messages\n"
printf "${d}09:41:03${n} ${y}waking${n} studio …\n"
;;
10)
printf "${d}\$${n} cargo test -p akyba-relay pair\n"
printf "test pair::a_code_lets_in_once ... ${g}ok${n}\n"
printf "test pair::an_old_code_is_refused ... ${g}ok${n}\n\n"
printf "${g}●${n} A phone pairs by scanning the code\n  the Mac shows; each code works once.\n\n"
printf "  ${g}✓${n} clippy  ${g}✓${n} test  ${g}✓${n} fmt\n"
;;
11)
printf "${d}\$${n} pnpm --dir ../akyba-site build\n\n"
printf " ${B}astro${n}  building 6 pages\n"
printf "  ${g}✓${n} /index.html\n"
printf "  ${g}✓${n} /download/index.html\n"
printf "  ${y}…${n} /releases/0.6.0/index.html\n"
;;
esac
