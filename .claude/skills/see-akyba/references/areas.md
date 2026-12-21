# Reaching each area

The variables a spike needs to show each part of Akyba. Every one is read in
`crates/akyba/src/spike.rs`, whose header is the full list; when that header and this page disagree,
the header is right, and this page is fixed in the same commit.

| Area                          | Variables                                                                                                       |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Every component, each state   | `AKYBA_GALLERY=1`                                                                                               |
| The grid, agents in states    | `AKYBA_PANES=4 AKYBA_FAKE_AGENTS=1 AKYBA_FAKE_STATES=working,needs-you,your-turn,shell`                         |
| Groups                        | `AKYBA_FAKE_GROUPS=Onboarding:1+4,Release 0.7:2 AKYBA_SHOW_GROUP=Onboarding`                                    |
| A maximised pane              | `AKYBA_MAXIMIZE_PANE=1`                                                                                         |
| Conversation mode             | `AKYBA_FAKE_CONVERSATION=<transcript.jsonl>` (`codex:` and `antigravity:` prefixes for the others)              |
| The editor                    | `AKYBA_OPEN_FILE=<path in the demo project>`                                                                    |
| Changes and review            | `AKYBA_REVIEW=1`, with `AKYBA_REVIEW_COMMENT`, `_PICK`, `_MENU`, `_SELECT`                                      |
| The sidebar                   | `AKYBA_SIDEBAR_TAB=changes`, `AKYBA_PICK=a,b`, `AKYBA_PICK_MENU=1`, `AKYBA_REPO_MENU=1`                         |
| Follow, into a worktree       | `AKYBA_FAKE_CONVERSATION` with sessions that work in one; `AKYBA_STEPS`' `sidebar` prints it                    |
| Several repos                 | `AKYBA_MORE_REPOS=$home/akyba-phone:$home/akyba-site AKYBA_SHOW_REPO=akyba-site`                                |
| Pull requests                 | `AKYBA_FAKE_PULL_REQUESTS=1 AKYBA_PULL_REQUESTS_OPEN=1`, `AKYBA_PR_MENU=<number>`                               |
| History                       | `AKYBA_HISTORY=1`                                                                                               |
| Palettes                      | `AKYBA_PALETTE=files` or `commands`, `AKYBA_PALETTE_QUERY=<text>`                                               |
| New agent                     | `AKYBA_TICKET_PICKER=1`, `AKYBA_NEW_AGENT_QUERY`, `AKYBA_GROUP_CHIP=1`, `AKYBA_ACCOUNT_CHIP=1`                  |
| Settings                      | `AKYBA_OPEN_SETTINGS=1 AKYBA_SETTINGS_SECTION=<id>`, `AKYBA_SETTINGS_SCROLL=1`, `AKYBA_SETTINGS_SEARCH`         |
| A dropdown open               | `AKYBA_CHOICE_OPEN=<id>` (`appearance`, `automation-agent`)                                                     |
| Devices (the phone, Mac side) | `AKYBA_FAKE_DEVICES=<moment>`, `AKYBA_DEVICES_CODE=1`                                                           |
| Setup                         | `AKYBA_ONBOARDING=<step>`, or a user data folder without `onboarding_seen`                                      |
| Automations                   | `AKYBA_AUTOMATIONS=1`, `AKYBA_AUTOMATION_MENU=1`                                                                |
| Assistants                    | `AKYBA_ASSISTANTS=1 AKYBA_ASSISTANTS_OPEN=1`, `AKYBA_ASSISTANT_TAB=connections` with `_SERVER`, `_TOOL`         |
| Assistants on screen          | `AKYBA_ASSISTANTS=1 AKYBA_IN_FRONT=1` (they move), choices in `assistants-on-screen.json`, step `notified <id>` |
| Usage                         | `AKYBA_USAGE_POPOVER=1`, `AKYBA_FAKE_USAGE=1`                                                                   |
| Linked Macs                   | Two spikes, the second with `AKYBA_LINK=[::1]:<first's port>`; `AKYBA_MACHINE_CARD=1`                           |
| Hover, click, drag            | `AKYBA_HOVER=x,y`, `AKYBA_CLICK=x,y@seconds`, `AKYBA_DRAG=from:to` (window points)                              |
| A confirmation                | `AKYBA_CONFIRM=close` or `undo`                                                                                 |

Hover and pressed states are only seen with `AKYBA_HOVER` or `AKYBA_CLICK`: a check of a row's hover
fill reaching the card's edges needs one.
