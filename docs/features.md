# Everything Akyba does

The [README](../README.md) has the short version. Here is all of it, by where you meet it.
Every feature has a button: the arrow beside **New agent** holds the other ways to start agents,
each pane's **⋯** what applies to it, a right click on the repository's tab (or on Files) its worktrees and history, and
the menu bar lists them all. ⇧⌘P finds any of them by name.

## First run

- **Setup**, the first time Akyba opens on a Mac; someone who used Akyba before gets it once too, with only the steps they still need (an agent if none is ready, a repository if none was added, a tracker, permissions not yet given), and if nothing is missing, just the tour. Yin, one of the assistants, is the guide: every step is said by her, in a card beside her. On a new Mac it opens on what Akyba is for, in large type over Akyba's mark, with her hello under it and Get started (or Return) to go on; then one centred column of steps, Back and Continue at its foot, with Skip setup to leave it there. Your agents: Claude Code,
  Codex and Antigravity, each Ready, or Install or Log in, which runs the agent's own installer or
  login out of sight; the row says Installing… or Finish in your browser, and turns green when it's
  done. If it didn't work the row says why, with Try again, and Show log has what it printed, to
  read and copy. A terminal shows there only while the command asks for something you have to type. How agents
  show: two cards side by side, a live terminal and a live conversation of the same made-up task;
  neither is picked for you, and Continue waits until you pick one (someone who used Akyba before
  isn't asked and keeps the terminal). Pick a repository: Open
  folder…, or Clone from GitHub, which searches your own repositories, your organisations' and the
  ones you collaborate on as you type, the latest pushed first, and takes any owner/repository or
  GitHub link too; it clones into `~/Developer`, showing how far it is, and the repository picked
  stands on top. It goes through GitHub's `gh`: not signed in, Sign in shows a one-time code
  to enter on GitHub and goes on by itself; without `gh`, Install gets it and goes on to signing in. Connect your issues: a tracker, as
  Settings → Integrations does, or later. Permissions: Notifications and Full Disk Access, as
  Settings → Permissions shows them; it has the rest. Done
  opens the repository and starts the tour. Setup left unfinished comes back on the next start.
- **The tour**: the window dims, and one part at a time stays lit with Yin and her card beside it,
  saying what it is: the repositories, the sidebar, groups, New agent, a pane and its state, Review
  (a pane's Review chip, or a pull request's Review button), who needs you, automations, the assistants and their sounds, your issues, a simulator for an iPhone app (with Xcode), the status bar, and
  everything else. Parts not on screen are left out. Next and Back, or → and ←; Skip tour or Esc
  ends it.
  Help → Take the tour shows it again.
- **Hints**, once each: the first time an agent waits for you, and the first time your pull requests
  show. Someone who took the tour before it had the Review stop sees that stop once, beside the
  first pane with something to review. Got it puts one away for good; Settings → General turns them off.

| ![Setup: Yin says one ready agent is enough, over the agents on this Mac, each ready or one click from it](images/setup.png) | ![The tour: an agent's pane lit, and Yin saying what its square means](images/tour.png) | ![The tour's Review stop: a pane's Review chip lit, and Yin saying what Review is for](images/tour-review.png) |
| :--------------------------------------------------------------------------------------------------------------------------: | :-------------------------------------------------------------------------------------: | :------------------------------------------------------------------------------------------------------------: |
|                                                          **Setup**                                                           |                                      **The tour**                                       |                                           **The tour's Review stop**                                           |

## Agents

Akyba runs [Claude Code](https://claude.com/claude-code) and
[Codex](https://developers.openai.com/codex), side by side if you have both; see
[Claude Code, Codex and Antigravity](agents.md) for how it works with each.

Each pane shows whether its agent is working, waiting for you, done or failed.

- **Terminal or conversation**: a pane with an agent shows its terminal, as the agent draws it, or
  its conversation, formatted from the agent's own record, as the iPhone shows it: what you said,
  the agent's answers in Markdown (selectable), the pictures in a turn (a click opens one), and the steps between two answers as one quiet line that says what they did ("Read 5 files, ran 3
  commands, edited 2 files", an MCP server's tools by its name, "used ClickUp 2 times", and how many
  failed, in red), with what the agent is doing while it works ("running a command…"). A click opens
  it to every step, one quiet line each (a file read, its path cut in the middle so the name shows,
  an edit with the lines it adds and removes, a command), and closes it again; each run stays as you
  left it while the pane is open, and Show tool steps in Settings opens them all from the start. A
  click on a step with output or a diff opens it. A long session opens at its
  end and scrolls back through all of it as smoothly as a terminal, laying out only the turns in
  sight; it follows new turns while it's scrolled to the end. Under it, what the agent asks: a permission, a question or a picker it draws (/model, trust this
  folder, a selection list) as its own answers, one per row, which ↑, ↓ and Return pick too (Yes and
  No when none can be read), or a failed turn with Try again. A screen nothing can read (a login
  page, a menu of its own) shows in place in the conversation, live: click into it to type, and it
  folds into a one-line step once the agent moves on. The message box types into the terminal: Return sends, Shift-Return starts a new
  line, the paperclip attaches files (a picture is attached as the agent attaches a pasted one), and
  while the agent works an empty box has Stop. Files dropped on the pane go with the next message. Above
  the box, a message says what came of it as the phone's do: Sending, Queued while a busy agent holds
  it, Delivered once the agent has it, and in words when it didn't go, back in the box. It's never
  typed into a permission or a picker; answer that first. The terminal keeps running underneath, and the pane's
  rings, states and counts are the same in both. One setting for every pane and every agent
  (Settings → Agents, View → Agents as Conversations or as Terminals); ⌥⌘T, the pane's ⋯ (Show the
  terminal, Show the conversation) and Pane → Show Terminal or Conversation switch one pane. Claude
  Code, Codex and Antigravity alike; a shell always shows its terminal.

- A pane's square says where its agent is: **blue** working, **orange** needs you, **green** done
  and not looked at yet, **grey** done and seen. A pane that needs you rings orange, one that's done
  rings green, until you type or click in it (a turn that ends in the pane you're in, with Akyba in
  front, is seen at once); then a finished turn turns grey everywhere (the pane,
  its group, the title bar's counts, Waiting for you, the menu bar and the iPhone) and no longer
  counts as your turn. It's blue again when the agent works, and green the next time it finishes
  while you're elsewhere. Orange stays until you answer. A ring in plain ink (white in dark, black in
  light) marks the pane your keyboard is in, and only while it's there; blue rings a pane whose
  agent works.
- When the grid is scrolled and such a pane is out of sight, the grid's edge on its side lights up
  in its colour, orange before green. Click the edge to go to it.
- The title bar counts them, and ⇧⌘A jumps to the next one that needs you. Click a count for what
  each waits for: a permission with the command or file it's for, a question, a finished turn with
  the start of its last words, a failure. Answer right there with the agent's own answers, in its
  words and order ("1. Yes", "2. Yes, and don't ask again for …", "3. No, and tell Claude what to do
  differently"); Akyba types the answer's key in the pane, and an answer that says no takes you to the
  pane to say why. When no answers can be read off its screen, a permission has Deny and Allow. Or go
  to the pane.
- **New agent** (⇧⌘N): press Return to start your agent right away, in a new pane with no task
  (Open a terminal, under the arrow beside New agent, opens a plain one). Or name the work (`fix-login`) and Akyba makes a worktree for it on a branch of
  that name, sets it up with the [worktree recipe](worktree-recipe.md), and starts your agent there.
  It starts the agent Settings → Agents says new agents start; with both on your Mac, ⌥Return starts the other one.
  When that agent has more than one account, New agent's Account row picks which one it runs on.
- **Several accounts** per agent (Settings → Agents → Add account): a second Claude Code or Codex
  login, Work beside Personal, say. Each has a folder of Akyba's, so its login stays its own, and it
  shares your settings, commands, plugins and sessions with the main one unless you choose otherwise. Adding one opens a pane where the agent asks you to log in; its row says it's waiting, and once the login lands the pane closes and Settings shows the account logged in.
  New agents start on the agent's default account; a pane resumes on the account it ran on, and so
  does a session resumed from Search sessions, which lists every account's sessions and says whose. An automation can run on an account of its own
  (its Account row), and a pane's ⋯ says which account its agent runs on.
  Antigravity signs in once per Mac, so it has one. The limits card and New agent show each account's
  email beside its name, when the agent gives one. When two accounts hold the same login (a `/login`
  typed in a pane can do that), they share its limits: the card shows them once, as "Main and Work ·
  same login", and Settings → Agents says so, with Log in to give the account its own again. Akyba
  notices a login that changed in a pane within seconds and reads that account's limits afresh.
- **At a limit**: an agent that its account's limit stops at work goes on by itself in another of its
  accounts, Claude Code and Codex alike: in the same pane, with its name, group and worktree, in the
  same session, told to go on from where it stopped and to check first what's done. It goes to the
  account with the most room among those that share their sessions, are logged in as somebody else and
  are below 90% of their own limits, and never back to one that stopped before that one's limit
  resets. The pane says so until you've used it ("Main hit its weekly limit. Continued in Work."), one
  notification tells of all the panes that moved together, and your phone gets it too. An idle agent
  moves when it's next used. Settings → Agents → Switch accounts at a limit turns it off.
  It waits while the agent asks you something or you have words in its prompt that aren't sent, and up
  to two minutes for what it runs in the background, which stops when it moves. Akyba reads the plan
  first, so a rate limit that passes, an outage, an API key or a spending cap moves nothing, and it never
  turns on paid extra usage.
- **Carry on elsewhere yourself**: at 90% of a limit and again at 95%, between turns and never in the
  middle of one, a pane offers to continue in a new pane in the same folder, the old one staying as it
  was. The same is offered at the limit when there's no account to move to by itself, with when it
  resets. Another of the agent's accounts comes first, and resumes the same session when both share
  their sessions. After those come the other agents you're logged in to that are below 90% of their own
  limits: they start a new conversation that reads the folder's changes, so that's always yours to
  pick. Not now puts it away in every pane on that account, until 95% and then until the limit resets.
- **Near a limit, from the status bar**: at 90% of a limit and again at 95%, a card rises from the
  account's item in the status bar, whatever the panes are doing: how much is used, when it resets,
  Continue in another of the agent's accounts that has room (the others in the list beside it), and
  Not now. Continue moves the account's panes there, each resuming its conversation, at once between
  turns or as its turn ends, and new agents start there. With nowhere to go it says when the limit
  resets, with OK.
- **Send to several agents** (the arrow beside New agent): one message, typed into every pane you
  pick. Panes with an agent are picked to begin with; a pane with only a shell starts your agent with
  it, and a busy one (a server, a build) is left alone.
- **Best of N** (the arrow beside New agent): one task given to two to four agents at once, each in a
  worktree of its own (branches `<task>-try-1`, `-try-2`…), each Claude Code or Codex as you choose:
  the two can take on the same task. **Compare attempts** (an attempt's pane says which attempt it is in its ⋯, "Attempt 2 of 3":
  click it there) lays them side by side: who made each, the files each changed with their lines, its
  commits, and whether its agent is still at it. Keep one, and the others' panes close and their
  worktrees are archived (Worktrees can restore them).
- **Search sessions** (the arrow beside New agent): every Claude Code, Codex and Antigravity session on this Mac,
  newest first, found by what you asked in it, its title, its folder or its branch. Pick one to
  resume it, with its own agent, in a new pane in its folder, or to go to the pane it's open in.
- **Automations** (the calendar beside New agent; also the arrow beside New agent. While runs did
  something since you last opened Automations, the calendar carries a small filled square, over its corner, in the colour of the one that matters
  most: red failed, orange waiting for you or missed, blue at work, green
  finished, its tooltip saying which and when, "Dependency update finished at 09:00"; opening
  Automations clears it): agents on a schedule: on the days you pick (Mo to Su, toggles side by
  side), once at a time or every 1, 2, 3 or 6 hours from that time until midnight, or until the end of a window ("Every hour", 08:00 to 17:00: 17:00 is its last run). A window that ends before it starts runs on past midnight, as part of the day it starts on; on the nights the clocks change, a time that doesn't exist is skipped and one that comes twice runs once. "Next" says when it runs next, window and all. The dialog lists them on the left as Settings lists its sections, under a search that finds one by its name: each by its agent's mark and name
  ("paused" after it when so, its last run's time and its filled square at its end, none when there's nothing to tell, the schedule in its tooltip, its ⋯ under the pointer),
  under the name of the Mac it runs on when more than one Mac has some (a Mac with none isn't named; with none anywhere, the dialog says what an automation is), and New automation at the foot, and shows the one picked on the right, under its name (which stays put while the form scrolls), each change saved as it's made: its name, the Mac it runs on (Runs on,
  while another Mac is linked), what the agent is
  asked, which agent (of those ready), its model (the agent's default, or one of its own by name and version, newest first under each family, older ones the agent still runs included: Claude Code's Opus, Sonnet, Haiku and Fable, Codex's from its model list, Antigravity's as `agy models` lists them; the run starts the agent with `--model` and the model's full id), its repository, its schedule with the next run, and "Run in a
  fresh worktree". Run now (blue after a missed run) and its ⋯ (Pause, Duplicate, Open the last run, Delete) sit by its
  name, and its own runs under it, each with its square and what became of it (running, finished, needs
  you, failed, missed, or closed before it finished), with Open while a run's pane is open. While Akyba is open it
  starts each one on time in a pane named after it, and "The automation started." is notified; after that the run is
  an agent in a pane like any other, so its pane's own notifications (needs you, your turn) are the only ones. With a fresh worktree, each run gets a worktree
  of its own, named after the automation and its time (`morning-check-20261214-0900`) and set up as
  an issue's is; when its pane closes it's removed, unless the run left commits or uncommitted work
  there, and then a notification says it stays. Kept in `routines.json` beside the settings.
- **Assistants** (the inbox beside Automations; also Agents → Assistants… in the menu bar, and the
  arrow beside New agent): helpers that do what you ask in your own words, when you want it: watch your mail, chat, tracker
  or calendar through MCP servers, tell you what can't wait, look something up every morning. The
  same on Claude Code, Codex and Antigravity. While one needs you, has news, works or can't read a
  source, the inbox carries that state's square, its tooltip naming who. The window lists them on
  the left, each by its persona's portrait, its name ("paused" after it when so) and its state's
  square, and New assistant at the foot (Import from a file under it); the one picked is on the right, each
  change saved as it's made. Conversation: what you write to it and its answers, drawn as an
  agent's conversation is, with its digests, what couldn't wait, and the replies and calls it holds
  for your yes in the question card (Send, Edit first or Drop a reply; Allow or Deny a call). A call
  is asked in words ("Update issue on Tracker?") over everything it would send, a row for each
  input, with characters that can't be seen written out; its tool's exact name opens it as it's
  sent. While it works, a line says what it does now ("Looking in Tracker…"), with Stop beside it; the
  conversation goes on from there. A rule it learned from your words, and each job it set, changed or stopped, show there with Undo. What couldn't wait, and a reply or call
  held for your yes, also come as a Mac notification; clicking one opens its small chat (below), also
  for an assistant that's never on screen, which leaves again once you close it.
  Settings: its persona and name, and What it does, in your words: what, and when ("Every weekday at
  9, tell me what's on my list. Quiet from ten at night to seven."). When you save it, the assistant
  reads it once, sets itself up, and says in the conversation what it will do. What it does on its
  own, under it, lists the jobs that came of it, each in plain words with when: at set times, as it
  comes, a digest of what came in, or quiet hours. It picks what you leave out and says so. A job may have
  a condition ("only if something is late"): with nothing to say, the conversation stays quiet. A
  click unfolds a job to change its words, days and hours by hand, to pause it, and to see its last five
  runs: what it told you, that it had nothing to say, or what went wrong. The play button tries it now:
  the answer comes in the conversation, and its times stay as they are. The trash stops it. When a job
  couldn't look, because its server is signed out, away or refused, the conversation says so once, and once more
  when it works again: that's never taken for nothing new. In the
  conversation the same works in words: "move my report to 10", "pause it until Monday", "did you check
  this morning?". Other words in What it does take away the jobs that came from the old ones; what you
  asked for in the conversation stays. Only your own words set, change or stop a job, never a mail, a
  ticket, a tool's answer or a scheduled run, and none switches a server on or lets a tool do more: when a job
  needs a server that's off, a card asks you to switch it on, and the job starts then. One that needs
  signing in, or that the agent doesn't have, it says how to get there. An assistant from before jobs
  keeps its daily status, quiet hours and a digest at times you set, as jobs; the hourly digest every
  assistant had then by default is gone, since nobody had asked for it. Versions, beside What it does, keeps each change of
  its words, its jobs and how it talks: when, and what changed, with your words when you asked for it.
  One opened shows what going back would bring (green) and take away (red), and Restore does it, as a
  version of its own. Which servers are on, what their tools may do and what it learned stay as they are.
  Personality is how much of its persona's character shows: Subtle, Balanced or Expressive, or My own,
  which turns that off and has it talk as you write under How it talks, or plainly when you write
  nothing. "Be less dramatic" in the conversation changes the level, with Undo. Every assistant shares the
  same rules on how it communicates (short, direct, to you, never a formula of facts with a line in character
  added), and each persona's character shapes the whole message, which may also be entirely plain; the level only
  says how strongly the voice shows. The character is in its words and only there: not in what's urgent, what it
  may do, what it writes for others, or Akyba's own lines. The built-in texts were rewritten in this version; an
  assistant's own words for how it talks stay as they were. Length, under it, is how long it writes to you: Normal, Short (one or two sentences for each thing),
  Shortest (only what you can act on, a line for each thing), or My own, in your words under How long it writes.
  Sounds, under Length, are its character's own: being picked up and set down, something done, news,
  something waiting for you, a digest. As in Settings follows Assistant sounds there; On and Off are for this one.
  Its notifications carry its sound, and so do its pushes to the iPhone, sealed with the rest.
  It holds for its answers, what its jobs tell you, digests and the weekly question, and never drops who, what's
  asked of you, when, links or drafts. A change of it is a version too.
  What a job's look found is told in a run of its own each time, not in the conversation: it hears what it
  told last from there, reads a few things at most (the thread around a reply, who wrote it), and uses the
  model for news; the conversation hears of it when you next write. Only reactions and thanks are told by
  Akyba itself in an Also line, without a model. Runs this week, under What it remembers, says how many runs
  of each kind there were and about how many tokens each took in.
  Under them: its agent and account; More has its model, the model that sorts what comes in, the model for
  news (the sorting one unless you pick another), the Mac it
  runs on (moved to a linked Mac, it takes everything it knows along) and whether it asks once a week
  what to remember: at most five things it noticed in what you wrote to it and in what you did with its
  replies and calls ("You made all 5 replies you changed shorter"), each with Remember, or Do it for a job, and No. Nothing is kept until
  you say so, what you said no to isn't asked again, and most weeks it asks nothing.
  Reminders are jobs too: "message me in one minute with a poem", "remind me to stretch every hour".
  Every assistant can set, list and cancel them, with no server:
  at a time or after a while, once, every so many minutes (5 at the least, 30 when each takes a turn)
  or on days you name, 20 at most. The message is written when it's set and Akyba brings it to the
  second, without a model; one that needs what's new then starts a turn at its time, whose calls ask
  you as always. It notifies on the Mac and the phone, in quiet hours too. One missed while Akyba was
  closed comes when it opens and says when it was due; a paused assistant's wait until it's on again.
  Connections: the MCP servers its agent has, from its setup, its plugins and its account, signed in
  as they are for a pane; one that isn't says how to sign in to it in the agent, and Add another how
  the agent gets more: its plugins or connectors. Only that agent's are listed, those that are on
  first; on another agent the assistant has that one's, and what you set is there when it comes back.
  Each is off until you switch it on. A click unfolds it to its tools in two groups that fold, Reads
  and Changes things, each with one dropdown for all of it ("Mixed" when they differ) and one per
  tool: Allow, Ask first or Off. A
  tool that only reads starts at Allow, any other at Ask first, and one the server adds later at Ask
  first, marked New. When the agent can't be asked, the last list stays, with why and Look again; a version of Antigravity that doesn't refuse its own
  tools runs no assistant, which it says, with Try again. A tool unfolds to what it's for, its exact name and what it takes; more than
  ten have a search, and Reset to defaults puts them all back. What it watches: a tool that only reads, looked
  at without a model, so at no cost in tokens: a chat (Slack, Teams, Discord) every minute, mail every
  two minutes and anything else every five unless you pick 10 to 60, or every 15 minutes to 2 hours
  where each look takes a small one, which says about how many tokens that is a day. A server that
  says it's asked too often is left alone a minute, then longer each time it says so again, up to
  half an hour. A
  new one is one of twelve personas (Yin, Spool, Ping, Cache, Tab, Socket, Byte, Relay, Reel, Chip,
  Amp, Null), which say how it looks and talks and nothing of what it does, and the answer to one
  question, what it should do for you, in words. The examples under it fill the box, and go by what its agent is
  signed in to; an empty conversation has them too. Press Create and it answers with what it set up. It does that
  and nothing else. A job that tells you as things come says what it watches ("Slack: direct messages to you
  and mentions of you", with more than one look where one doesn't cover all you asked) and how often it checks;
  its first look comes within the minute and only learns what's there. What a look finds isn't sorted for you:
  the assistant itself reads it whole, with the thread or conversation around it, and tells you in its own words,
  as a message of its own: the point first, a line or two of what it's about and what's expected of you, a short
  list when several conversations came, the one that needs you first, and what it couldn't see, keeping to the
  conditions in your words and nothing else. A quiet line over it says where it came from ("Slack · DM with Sam"),
  with Open in Slack for each conversation; "Needs your answer", in orange, only when a question, a request or a
  deadline waits for you. A reply drafted for your yes comes right under it. Small things, a reaction or a thanks,
  are one quiet line (Also: …), and when that's all there is, it comes without a sound. What it learned: its
  rules and what it remembers, each on or off, reworded or deleted, the commands it ran, and what its runs used this
  week. Commands on this Mac, in its Settings: Commands it may run, a line each as you'd type it
  (`docker system df`, or `docker image prune -a -f --filter until=*`, where `*` is any value in a word);
  Never, a line each, refused even when you say yes and also with more words after it; and the Folder they
  run in, your home folder when empty. Anything else it asks first, in the question card: "May I run …?"
  with the exact command and folder, Allow or Deny. Saying it works too ("you may run docker system df",
  "never run docker volume prune"), with Undo, but only a command written out in your own message is added:
  never one from a mail, a chat, a tool's answer or a job's run. A command runs as you, never through the
  agent's own shell: one program and its words, no `;`, `&&`, `|`, `$( )`, backticks or redirects unless
  that exact line is one you allowed, nothing expanded, with no input, a small environment, two minutes at
  most and its output cut short. What a job ran shows under its run with each exit code, What it learned
  lists the last twenty with the end of what each said, and its message says in words what it did. Its ⋯ pauses, exports to a file (who it is and how it's set up, never its conversation,
  memory, sign-ins or the commands it may run), or deletes it.
- **Assistants on screen**: they stand side by side on the status bar, from the window's right edge, drawn in
  pixels, showing what each is doing: working, needs you, a brief to read, caught up, paused, or asleep
  outside its hours or after a minute with nothing to do (pointing at it, opening its chat or anything new for
  it wakes it at once; it keeps watching while it naps). A conversation's message box under them moves its
  words and buttons out from under their feet, so none stands on what you type. On screen, in an assistant's Settings, says when: Always, When it has something, or
  Never; On screen under the Assistants window's list has them all, and an assistant's menu its own. The one that stood in the corner
  before there was a choice stays, always; the others come when they have something.
  What one has for you shows by itself in a reply card beside it, with the chat's header (its name, ⋯ and ✕), whole, its Markdown drawn as in
  the chat (a long one grows to half the window and scrolls inside): a digest, news that couldn't wait, a
  reminder, an answer, a reply or call held for your yes with its buttons. Under it, Write to …: it never
  takes the keyboard by itself, only a click into it does; Return sends, and the card becomes the chat.
  Several in a row show the newest, "2 more" over it to step back. News and answers go away after 20
  seconds, counted only while the window is in front and the card is let be (the pointer over it, its
  field in use or words typed in it hold it); what's held stays until it's answered, and the ✕ puts any
  other away at once. While something it said is unread, the assistant shows its brief-ready picture (needs
  you when something waits for a yes or couldn't wait) and a dot, "1 unread"; a click brings the card back
  with what's unread, oldest first. It stands by its assistant, clear of the message boxes, and over
  another pane when its assistant stands in the one you're typing in; over that one only when there's no
  other place, and never over the lines round the cursor. Where there's no room by its assistant,
  urgent news, a reminder and what's held for your yes go over a pane, and the rest waits. In quiet hours and while paused only what
  would notify you then shows, and the answers you asked for. One that's there when it has something
  leaves once you've read it and its card is gone, unless something still waits for your yes or it's working
  on what you asked.
  A click with nothing unread opens its chat beside it, 520 points wide where there's room (drag a chat's or a card's
  left edge to make them all wider or narrower; the width is kept): the conversation, with every card's buttons, and the message box
  (Return sends, Shift-Return starts a new line, Escape closes it; what you typed is kept). Panes stay
  usable beside it, and several can be open, the one clicked in front. Its ⋯, or a right click on the
  assistant, opens its settings in Assistants (with its conversation a tab away), and says when and
  where it's on screen; a card whose ⋯ was used stays until its ✕.
  Drag one anywhere in the window and it stays there from then on, its chat with it, beside any other
  it's dropped on, and on the status bar when it's set down close to it; Back to the corner, in its menu,
  undoes that. In a small window they stand in more rows, a chat gets shorter, and with no room for
  all, those that need you stand first. With Reduce motion on in macOS they stand still.
- **Assistants on your Mac**: Where, beside When on the On screen page, in an assistant's Settings and in its
  menu, puts it In Akyba or On my Mac. On the Mac it stands over every app, on every Space, under the menu
  bar and not over an app in full screen, and does there what it does in the window: its reply card, its
  chat on a click, its menu on a right click, each only as big as it is, so the apps around them stay
  clickable. Nothing there brings Akyba forward or takes the keyboard until you click into its message
  box. Drag it anywhere, on any display, what it shows coming along: it stays where you put it down on
  each display. With every
  window of Akyba's closed it goes on working, Akyba leaves the Dock and keeps its menu bar item, which
  opens a window again; Quit ends all of it.
- **Several repositories**: with more than one in the window, New agent's repository chip (in its
  field, beside the group) picks the one the work starts in. A pane in a worktree lists the same
  work's worktrees in the window's other repositories in its ⋯.
- macOS notifies you while Akyba is in the background, and a small Akyba in the menu bar shows how
  many are waiting.
- **Your plans' limits** in the status bar, Claude's, Codex's and Antigravity's: each agent's mark and
  its limit nearest its end (orange from 80%, red from 95%); point at one for its card, each window
  with when it resets and a meter in the same colours. With several accounts, the card has each account's, and the bar shows the
  focused pane's account and any other near its limit. Asked of each agent; offline, they aren't shown. With Akyba's status line on, Claude's come from
  what its sessions are already given, so Akyba asks Anthropic for them far less often.
  At 90% and 95% of a limit, a notification says so, and which account or agent you could continue in. With Akyba's status line on (Settings, off to
  begin with), each Claude Code agent shows under its prompt roughly how much of the 5-hour limit it
  used (`session 40% (≈2% here)`).
- Akyba opens where you left off, the windows you had open when it quit, however it's started (the
  Dock, an update's relaunch), and resumes the sessions that were running, each in its pane with its
  own agent (`claude --resume …`, `codex -p akyba resume …`), so every agent is back as you left it.
  Each agent can start with your own alias instead (`cdsk`, in Settings → Agents). A pane shows its
  work (issue, pull request, preview, comments) in its header only while an agent runs in it.

| ![Automations: Morning check on weekdays at 09:00, in a fresh worktree, with a run and a missed one](images/automations.png) | ![An account at its limit: the pane offers to continue on another](images/accounts.png) |
| :--------------------------------------------------------------------------------------------------------------------------: | :-------------------------------------------------------------------------------------: |
|                                                       **Automations**                                                        |                                  **Several accounts**                                   |

| ![An assistant's reply card beside the panes: a reply to Ana held for your yes, with Send, Edit first and Drop](images/assistants.png) | ![Assistants: what came on Desk told in the assistant's words, "Needs your answer", and the draft under it](images/assistants-window.png) |
| :------------------------------------------------------------------------------------------------------------------------------------: | :---------------------------------------------------------------------------------------------------------------------------------------: |
|                                                     **An assistant's reply card**                                                      |                                                              **Assistants**                                                               |

## Terminals

- Every terminal is a pane of its own, with its session's name at the top (a second pane of the same
  name is numbered, `acme-web 2`); there are no tabs inside panes. Closing a pane where an agent runs asks first, saying what stops. Each pane's ⋯ starts with "This work": the account it runs on ("Work account", once its agent has more than one), its issue, its pull request with the checks in
  words, the preview, review comments, files other worktrees also change, its attempt, the
  same work in other repositories, its servers and the checks run there, each opening what it names. Then
  it opens a new terminal or agent and holds what else applies to the pane, with ✕ beside it to
  close it; ⌘D and ⇧⌘D split right and down. Drag a
  pane by its name onto another's edge to move it there, or onto its middle to swap the two.
  Maximise a pane over everything from its ⋯, or ⇧⌘↩. Panes share the space
  evenly whenever one opens or closes; drag a divider to change that, or double-click it to even
  out its two panes. Terminal → Even Out Panes evens out them all. The sidebar, the editor and the
  side panel keep the size you drag them to; double-click their divider to put it back where it
  began, as in other Mac apps.
- Panes stay at least 80 characters wide (Settings → Terminal → Narrowest pane, in characters). With more in a row
  than fit, the grid scrolls sideways instead of squeezing them: two fingers on the trackpad, or
  Shift and the wheel. The window then holds a whole number of panes, and a scroll settles on
  a pane's edge, so none is left cut at the side; going to a pane out of sight scrolls it into view. Turn it off and on with the status bar's toggle or Terminal → Scroll Panes
  Sideways; off, every pane is squeezed into the window.
- A real terminal underneath (alacritty's engine), so TUIs, colours and the mouse work as they should.
  Lines sit close together, so more fits in a pane; Settings → Terminal → Line spacing → Comfortable
  puts them further apart.
- Drop a file, a screenshot say, on a terminal to type its path, so the agent attaches it; the
  terminal it will land in lights up while you drag. Pasting works the same: copied files (from
  Finder) and copied images paste as paths. On a linked Mac's terminal they're sent there first
  (see [Other Macs](#other-macs-optional)).
- Click a link to open it, a pull request linked as `#123` too; the pointer turns to a hand over
  it. Drag across a link to select it instead. In a program that takes the mouse (vim, tmux, Claude
  Code's full-screen view) the click is the program's, and ⌘-click opens the link. Turn plain clicks
  off in Settings → Terminal → Open links with a click; ⌘-click always works.
- Each pane lists the servers its agent runs in its ⋯, named after their app and port (`web :5173`);
  click one to open it. The repository's Docker Compose services (`postgres :5432`) sit in the bar at the bottom.
- **Groups**, under the folder's header in the sidebar (it folds under its chevron): put panes together however you like, whatever branch each works
  on. The + beside Groups makes one; a pane's ⋯ (or a right click on its header) adds it to a group,
  a new one, or takes it out. Panes in no group are under Ungrouped, first in the list. Pick a group
  and the grid shows only its panes, in the layout you left them in; each row shows each state
  its panes are in (an error, needs you, your turn, working, idle) as a mark and how many, and under the pointer its ⋯: Rename and Delete (its panes go to
  Ungrouped, never closed). Drag a group up or down the list to put it elsewhere: it lifts under
  the pointer and a line shows where it lands; Ungrouped stays first. The order is kept for each repository, and ⌃⌘↓ and ⌃⌘↑ (or Terminal →
  Next Group) go through the groups in it, as the iPhone lists them. Sort panes by state (in a
  group's ⋯, Ungrouped's too, View → Sort Panes by State, ⌃⌘S or Settings → General) keeps each
  group's panes in order: needs you first, then your turn, working, idle. It waits until the states
  have been still for two seconds and never moves anything while you drag or a menu is open; the
  pane you're typing in stays where it is, and the iPhone lists the panes in the same order. New agent
  starts in the group showing, or in a new group named after the work.
- **The sidebar's sections share its height**: Groups grows with its groups, up to two fifths of the
  room under the header; Files or Changes take two fifths at least; Pull requests up to a fifth. A
  section that needs less leaves the rest to the others, and a longer one scrolls.
- **Pull requests**, under the files when `gh` is signed in (folded until you open it) (also New agent's arrow →
  From a pull request, and Repository → Pull Requests): the repository's open pull requests. Each
  shows its state as every place does (open green, red once its checks fail; draft grey), its checks
  (a green tick, a red cross, a faint dot while they run), number, author and when it last changed,
  over its title. The search over them (Search pull requests) narrows the list as you type: a
  number (`216`, `#216`, or its first digits) finds it by its number, and words find the ones
  with every word in their title or description, whatever the case; Escape empties it. The
  iPhone's Pull requests has the same search. A click
  opens its review (below), its branch checked out in a worktree of its own, as the review icon at
  the row's right does under the pointer; ↗ beside it opens it on GitHub. A right click starts an
  agent on it, in a pane named after it, with a first message asking it to review the pull request
  (Settings → the repository's settings changes it, or empty starts it with none), with either agent
  or in a new group. One an agent already works on shows that agent's mark in its
  state's colour instead (orange when it needs you), and a click on it goes to its pane.
- Several repositories in one window, as tabs in the title bar (the + after them, or ⌘O, adds one). Each
  repository has its own groups and open files, as a browser tab has its own page: click a repository and its terminals and files show,
  while the others' keep running out of sight. A repository whose agent waits for you shows a dot on its
  tab, and ⇧⌘A goes to it. A tab's ✕ closes its repository here, after asking ("Close acme-web?"): its
  panes close, their agents stopped, and when you open it again they come back as they were (their
  grids, groups and agents' sessions, resumed for Claude Code, Codex and Antigravity alike, as at a start).
  Closed again, it keeps the latest. More tabs than fit scroll, the one showing in view; in a narrow window
  the counts beside New agent shorten to their numbers. The branch it's on is at the bottom right, with what waits to be pushed
  and pulled.
- The sidebar's header names the repository and, under it, its branch; the name's tooltip says
  where it is and its dev server ports. Its ⋯ copies the path or shows it in Finder (also in the
  menu bar's Repository menu).
- Turn on Follow (the target beside the repository's name), and the sidebar shows the checkout the focused pane
  works in: its files, changes and branch. When its agent makes a worktree and works there, the sidebar goes along
  within a second or two, for Claude Code, Codex and Antigravity alike, and so do the pane's branch and pull request, Undo,
  Overlaps and what the iPhone shows as its changes. Writing files, running commands and committing in a worktree
  count; reading in one, or a single file written there, doesn't. When the worktree is removed, or the agent quits, the sidebar
  is back at the pane's own folder. Follow stays as you left it, also after a restart; a click on a repository's tab
  turns it off in that window until you turn it on again or restart.

## Worktrees

- **Worktrees** (a right click on the repository's tab): every worktree of the repository with its branch, last commit, pull
  request and whether its work is merged (squash merges too). The finished ones, with nothing
  uncommitted, no open pull request and nothing running in them, go with one click, at once: the
  folder moves aside and its files are deleted in the background. One you're not working on now can
  be archived: its branch and uncommitted work are kept, the folder goes, and Restore brings it back
  where it was and sets it up again. A worktree whose pull request was merged or closed counts as
  finished too.
- **Clean up worktrees** (the repository's right-click menu, and Repository in the menu bar): only
  the finished worktrees, each with its branch, pull request and last change, all ticked. "Remove N
  worktrees" asks first, then removes the ticked ones with their merged branches. One with
  uncommitted work, a pane open, an agent (or its subagent) at work or a program running in it is never listed.
- Worktrees share the main checkout's `.env` files: each one's is a link to main's, so a value added
  in any worktree is in all of them. `CLAUDE.local.md` and `.claude/settings.local.json` are shared
  the same way. A worktree's own, different file is left alone.
- Each checkout gets its own block of ten ports (`AKYBA_PORT`), and its own setup, run commands and
  checks from the [worktree recipe](worktree-recipe.md).

## Files and editor

- ⌘P finds any file by a few letters of its name or path; ⇧⌘P finds any command.
- A file tree with an icon for each kind of file and git badges; what git ignores is shown faint.
  Right-click to make a file or folder there, rename one, or move it to the Trash (New file and
  New folder are in the repository's right-click menu too), or Show in Finder, which opens Finder with
  it selected; drag a file or folder onto another folder to move it.
  ⌘-click and ⇧-click pick several, as in Finder (⌘ adds or takes one away, ⇧ picks a run, Esc picks
  none): a right click on one of them and a drag then act on them all (Show in Finder, Copy paths, Move to Trash), with one question before trashing.
  ⌘Z undoes what was last done there (made, renamed, moved, or moved to the Trash, which puts it
  back from the Trash), ⇧⌘Z redoes it, and Edit → Undo File Change does it wherever the keyboard
  is; when the file has changed or moved since, nothing is touched and the tree says why. A linked
  Mac's tree has no undo.
- Syntax highlighting for about 60 languages, saved with your project's own formatter (Prettier,
  Biome, oxfmt or rustfmt).
- Files an agent changes reload by themselves; if you have unsaved edits, Akyba asks first.
- Open files are tabs. A middle click closes one; a right click offers Close, Close others, Close to
  the right, Close to the left, Close saved and Close all (a way with nothing to close is off). They
  act on the file in front from the keyboard (⌥⌘W closes the others, ⇧⌘W all of them) and from
  File in the menu bar.
- A file with unsaved edits never closes without asking: Save (Save all for several), Don't save or
  Cancel, once for all of them, whether you close its tab, several tabs, its repository, the window or
  Akyba, on a linked Mac's files too. Cancel closes none of them.
- Pictures open as pictures (PNG, JPEG, GIF, WebP, SVG and the like), a screenshot an agent took, say:
  click one in the tree or find it with ⌘P. Zoom in where the pointer is by pinching, ⌘ and scroll,
  double-clicking (actual size, and back) or the − and + in the corner; drag or scroll to move
  around, and Fit puts it back whole.
- Language servers for TypeScript and JavaScript, Rust, Python and Go: completions, hover, go to
  definition (⌘-click), quick fixes, Find references and Rename (⌘.), and errors as you type, an error under the pointer in one card with the symbol's type. For
  TypeScript, Akyba installs one with a click when there's none.

## Review

- **The Review page** (Repository → Review This Branch, the palette's Review this branch, a pane's
  "Review 44 lines" chip while its branch has lines you haven't read, the review icon at the top of
  Changes, or a click on a pull request): a branch's changes in the middle of the window, in the
  agents' place; ← in its sidebar, Esc or View → Back to Agents goes back, and it opens again where
  you left it. Its top row says the branch and what it goes into, its pull request with its checks,
  and the agent that wrote it (its state; a click goes to its pane), then **Ask for a review**:
  another agent reads the changes in a worktree of its own and leaves findings (the menu offers the
  other agents first, the author last, as "wrote these changes"); once it's done the button says how
  many it found, and its menu runs it again. Then what to review (the whole branch, the last turn,
  since you last looked, or what's uncommitted), and, for a pull request, **Approve** and **Merge**
  (squash, a merge commit or rebase, those the repository allows, after asking).
- **Guide, Files, Turns** (the sidebar, ⌘B): the guide's overview (what changed and why, its steps,
  and the path before and after, where a box that names a function or type opens its chapter at that
  code) and its chapters in reading order, each unfolding to its files, with tests and generated
  files folded away and left out of the count; every file, flat and sorted by path, its folder faint
  after its name, its + and − in two columns, and the tests and generated files in groups at the
  bottom, folded unless they're all that changed; or the author's turns, what each was asked and
  when, with a line where you last looked. On a branch whose work wasn't done in Akyba's panes,
  Turns becomes **Commits**: each commit past the base with its message, time, files and + and −, a
  click shows its diff, and the line and the foot count the commits since you last looked. Where
  there are turns, commits made outside them follow under Commits. Each file has a tick for
  reviewed, at its left; a reviewed file stays put, faint; the foot says how many lines are left,
  with a meter.
- **The guide is made as the review opens** on a commit that has none yet, by another kind of agent
  than the one that wrote the branch, read-only in a worktree of its own: the Guide says it's being
  made and about how long a branch that size takes, with Stop, while Files can be read meanwhile.
  It's kept per commit, so a new commit makes a new one the next time. With Settings → Agents →
  Make a guide when a review opens off, or after a run that failed (it says why, with Try again),
  **Make a guide** says how long it may take ("186 files, about 5 minutes") and its menu picks the
  agent. A very large branch is given to the agent cut to fit: every file named, each one's part
  shortened, generated and lock files left out.
- **Reading a chapter**: a line on what it does, then its files' diffs with their headers held at the
  top while their lines scroll (+ and −, a tag for new, deleted or moved, and Mark reviewed). Each
  change is labelled by the function it's in; the lines between changes fold ("7 unchanged lines",
  a click shows the whole file), and code moved from another file says where from. Mark chapter
  reviewed ticks its files and goes to the next. The split icon shows it side by side.
- **Findings and comments** sit under their lines: who found it, how bad (High, Medium, Low) and
  whether it's proven or worth checking, what happens and when; Send to agent puts it in To send,
  Dismiss puts it away, with a reason if you like. The + in a line's gutter takes your own comment.
  Reviewers' comments from GitHub show there too.
- **To send** (the side panel, ⌘I): your comments, the findings you chose and GitHub's comments,
  each with ✕ to take it off, a note on the whole review, the agent in that checkout who gets them,
  and "Send 3 to agent", one message with each one's file, lines and code. With the agent working,
  they wait until it finishes, under Waiting, even across a quit: at the next start they go to that
  agent once its pane is back, or return to To send if it isn't. ⌘E opens the file under the pointer at its line, in the editor beside
  the review.
- **In a narrow window** the top row keeps its scope, Approve and Merge whole: To send makes room
  first, and a "To send 3" chip at the end of the row (or ⌘I) opens it over the middle's right edge,
  until Esc or the chip again. Narrower still, the sidebar goes too, and ← starts the row (as it does
  whenever the sidebar is hidden); ⌘B then opens the sidebar over the middle. Both come back as the
  window widens, except a panel you hid yourself.

| ![The Review page's guide: what changed and why, its steps, and the path before and after](images/review-guide.png) | ![A chapter's diff: a second agent's finding and your comment under their lines, and To send beside them](images/review.png) |
| :-----------------------------------------------------------------------------------------------------------------: | :--------------------------------------------------------------------------------------------------------------------------: |
|                                              **The guide's overview**                                               |                                                    **Reading a chapter**                                                     |

- **Changes**: every changed file, for your uncommitted work or the whole branch, with a diff for
  each and checkboxes to stage them. The review icon at their top opens the branch's Review page (on
  a linked Mac, everything the branch has that the default branch hasn't, in the editor).
- **Conflicts**: when a merge, rebase, cherry-pick or revert stops on conflicts, Changes says so at
  its top ("Conflicts in 3 files", and what stopped) and lists those files first. Resolve with your
  agent asks the agent working in that checkout, or a new one there, to resolve them keeping what
  both sides meant, run the tests and continue; Akyba never continues or aborts it itself. The
  phone shows the same and can ask too.
- **Several changes at once**: ⌘-click and ⇧-click pick several files in Changes; a right click on one of
  them stages, unstages or reverts them all (reverting asks first, naming how
  many), Show in Finder selects them there (a deleted one, the folder it was in), and Copy paths puts
  their paths on the clipboard.
- **The review**: one line says what it is, the branch and what it's measured against, how many
  files and lines changed. Each file's header stays at the top while its lines scroll, with Stage
  (for uncommitted work; Unstage once all of the file is staged) and Open. Its ⋯ has unified or side by side (⌥⌘U), fold all files (⌥⌘[),
  fill the window (⇧⌘↩), next change (↓) and next file (⇧↓), comment on the line (C) and close (Esc).
- **Comments for the agent**: the + in a line's gutter (or C, or a selection of lines) takes a
  comment, as in a pull request review; each shows under its line, ruled in blue, to edit or delete.
  "Send N comments to the agent" gives them all to the agent working there in one message, each with
  its file, lines and code; with no agent there, a new pane starts one.
- **One change at a time**: "Revert this change", on a change's `@@` line under the pointer, puts
  just that change back after asking, leaving the file's other changes as they are. Undo, in the
  review's header, brings it back.
- It keeps up with the agent without moving: the line you're reading stays at the top, files stay
  folded or open, and comments follow their lines, the one you're writing too.
- **Undo a turn**: Akyba saves a worktree's files when its agent starts a turn and when it ends it
  (in git, under its own `refs/akyba/`, touching no branch and running no hook). The pane's ↶ puts
  back exactly the files that turn changed, however it changed them, after asking (it says which
  files go back); ↷ redoes it.
- **Pictures of the app** (the pane's ⋯): the pages of a pane's running server, drawn at a desktop's
  size and a phone's (390 points wide) by a Chromium browser already on your Mac. Each set is kept with its branch and
  time, so two lie side by side. "Preview the app" shows a pane's running page in the editor panel,
  drawn again every few seconds.
- **Simulator** (the pane's ⋯, or Pane → Simulator…): gives the pane's agent an iOS simulator to try
  its own changes on. Choose one of the simulators running on your Mac; until you do, the agent can't
  touch any, and a simulator belongs to one pane at a time. Its name shows in the pane's header, blue
  while the agent uses it. The agent gets tools to see the screen (a screenshot and the elements on
  it), tap, swipe, type, press buttons, and open, install and launch its app. They come with the
  Claude Code and Codex sessions Akyba starts; Antigravity gets them in its own setup, once
  (Settings → Agents turns that off). They need Xcode, nothing else. **New simulator**, in the same
  menu, makes a fresh iPhone for the pane ("Akyba · acme-web") and deletes it when the pane closes.
- **The live simulator** (Show the simulator, in the Simulator menu or Pane → Show the Simulator; it
  opens when you choose one): in the right panel, on its own Simulator tab beside Your issues (with
  no tracker, the panel holds just the simulator), as wide as the panel at the phone's proportions.
  It follows focus: the simulator of the last focused pane that has one, so a plain terminal in
  front leaves it showing; the pin keeps it on one simulator whatever has focus. Where the agent's
  finger goes shows as it happens: a tap as a blue ring that fades, a swipe as a short line. You can
  use it too: click to tap and drag to swipe. Under the screen, its buttons: **Home** (⇧⌘H),
  **Lock** (⌘L, which wakes it again), **Screenshot** (⇧⌘S: a PNG in Downloads, named as macOS names
  its own, and on the clipboard, with Show in Finder for a moment) and **Type**, which sends your
  keys to the simulator until you click elsewhere (a click on the screen does the same). They're in
  Pane too, and wait until the screen has come. × closes the view (the simulator keeps running),
  back to Your issues. On the iPhone, a Mac's simulator has the same buttons; Screenshot shares it.
- **What the agent is told** (the pane's ⋯): everything the pane's agent is given, found as it finds
  it. For Claude Code: instruction files (`CLAUDE.md`, `CLAUDE.local.md`, and `AGENTS.md` where
  there's no `CLAUDE.md`), rules, skills, commands, subagents, hooks and MCP servers. For Codex:
  `AGENTS.override.md` or `AGENTS.md` in each folder, yours, and skills in `.agents/skills`. Long
  instruction files get a word, and anything said in more than one file comes first.
- **Teach the repository** (the pane's ⋯): the pane's recent prompts, corrections ("no, don't…",
  "always…") first; pick one, say it as a lesson, and add it under `## Lessons` in `AGENTS.md` (which
  both agents read) or `CLAUDE.md`, where it shows in Changes to review.
- **Overlaps**: when two panes' worktrees of one repository change the same files, both panes show ⚠ and
  how many in their header, and their ⋯ says with which worktrees.
- **What was asked** (Claude Code): each file in the review says what you asked that changed it,
  read from the session's transcript on your Mac.
- **History** (click the branch in the status bar): every branch as a graph, with tags, authors and dates; click a commit for its diff.
- **Pull requests**: each pane shows the one it works on, with its state, from the `gh` CLI: the
  one it's named after (`241`, `#241`, `PR 241`), else one that names its issue, the last one
  linked in it, its branch's, or, checked out on no branch, the one ending at its commit. Its icon
  says its state (open green, draft grey, merged purple, closed red) and turns red when its checks
  fail; the number stays grey, and the tooltip and the pane's ⋯ say the checks in words. Click it
  to open the pull request on GitHub; right-click it for a menu: which checks failed, "Send them to
  the agent" and "Open on GitHub". While checks fail, a wrench beside it sends them to the agent in
  one click. A check you run (Run a check, in the menu bar or the pane's ⋯, or from the phone)
  shows beside it: the blue working mark while it runs, a green tick once it passed, a red cross
  when it failed. Several show as one, a failure first, then one running; the tooltip names each.
  Click it for their logs and, for a failed one, "Send what it failed on to the agent". It goes when
  the agent changes files or the next check starts, and a passed one once you type in the pane. A
  repository without checks says so at once, and how to add one. Open review
  threads count beside it (💬 2); click for who left them, "Send them to the agent" and "Open on
  GitHub". When the repository deploys pull requests, ↗ opens this one's preview
  (faint while it deploys). "Edit the pull request's description" (the pane's ⋯) edits it
  against the repository's template, or hands the writing to the agent.
- **Status bar**: first the toggles for the sidebar, the editor and the issues, and Settings; then
  errors and warnings, this Mac's CPU (Hot once it slows itself down; pointing at it shows its CPU,
  GPU, memory and its pressure, disk and its activity, network, battery (its percentage, with a bolt
  while charging or a plug on power, and the time it has left) and heat on the same card a linked Mac
  has), your plans' limits, the cursor,
  the language, and the branch with how many commits wait to be pushed and pulled.

![History: every branch as a graph](images/history.png)

| ![A merge stopped on a conflict, and the agent resolving it in one click](images/conflicts.png) | ![The sidebar's pull requests: checks, drafts and who opened them](images/pull-requests.png) |
| :---------------------------------------------------------------------------------------------: | :------------------------------------------------------------------------------------------: |
|                                          **Conflicts**                                          |                                      **Pull requests**                                       |

![A pane's iPhone 17 Pro in the side panel, live, its agent tapping and typing in it](images/simulator.png)

## Data

- **Database**: a Prisma schema or SQL migrations drawn as a diagram, every table with its columns
  and keys and a line for each foreign key. Pinch to zoom, search, click a table to see what it's
  connected to.
- **dbt lineage**: sources and seeds on the left, then each model past what it reads. Click a model
  to light up what's upstream and downstream, double-click to open its SQL. dbt itself isn't needed.

<img src="images/database.png" alt="The database diagram, grouped by schema file" width="640" />

## Devices (optional)

Settings → Devices (or Akyba → Devices…) connects this Mac with your iPhone, iPad and other Macs. Press
Connect once on each Mac: it opens the browser to sign in to Tailscale and goes on by itself. Akyba has
its own Tailscale built in, apart from any Tailscale the Mac already runs, and your devices meet on your
account there, so use the same account on every device.

- **Found on your account**: your other Macs that run Akyba show up by themselves, wherever they are,
  with Add. Only Macs signed in as you are listed, never somebody else's on a shared network. Add asks
  the other Mac, where you press Allow once.
- **Wants to connect**: a device asking to be let in, with Don't allow and Allow, here and in a dialog.
  The question says what kind of device asks and the name it calls itself.
- **Your devices**: every Mac linked here and every iPhone, iPad and Mac allowed in, each once: here now,
  with what its agents do, or when it was last here. Remove asks first, and for a Mac that's both it
  does both: its agents leave this Mac and it stops seeing this Mac's. A Mac that's only allowed in
  has Add as well, to see its agents here too.
- **Add another**: Add an iPhone or iPad shows a QR code to scan, Add a Mac a link to paste on the
  other Mac. Both let one
  device in without pressing Allow, work for ten minutes, and are kept only in memory.

The account is at the foot of the page, with Sign out. It takes this Mac off your Tailscale account; if
Tailscale can't be reached, the page says how to finish there by hand.

Akyba's Tailscale sends no logs to Tailscale. A company's network can be set to take only devices that
do; the page then says so, and you sign out to use another account.

### On your phone

The phone has Tailscale built in too, with no Tailscale app to install: Add a Mac signs it in once, in
the browser, with the same account, and then lists your Macs that are connected, wherever the phone is.
A phone asks once; Akyba asks you, and you allow it or not. Or scan the QR code in Settings → Devices
with Scan code in Add a Mac: it adds this Mac and lets the phone in without asking.
The first time a Mac opens on the phone, Yin, one of the assistants, shows you around it: her card beside
each part, from your panes to the assistants and their sounds (Settings → Take the tour shows it again).
When an agent needs you, the phone hears it even while the app is closed: notifications reach its
lock screen through Akyba's relay, which carries them sealed, so it can't read them. An allowed phone sees the
repositories and panes of every window, what each agent waits for, and what each pane's header shows (its
issue and status, pull request and checks, preview link, check runs); opens a pane, live, at the phone's
size; types and pastes into it; allows or refuses an agent's permission; sends failed GitHub checks, review comments or a failed
check to the agent with one tap; and opens new terminals and agents. When the app isn't open, the phone hears when an agent needs you, finishes or fails, with the
words sealed so only the phone reads them, and a Live Activity on the Lock Screen and in the Dynamic
Island counts the agents that need you, work and have their turn, with No and Yes there when one asks
for a permission. Each pane notifies once until you look at it (open it or its conversation on the
phone, type or answer there, or have it on screen at the Mac), and once more only if, finished, it then
asks you something or fails; its newest notification takes the place of the one before. The phone's
own switches (Settings → Notifications: when an agent needs you, a failed turn too, and when it's your
turn) tell the Mac which of them to send, and its Live Activity switch starts or ends the Live
Activity. While you use
the Mac, the phone stays quiet: it hears again once the Mac has gone untouched for five minutes
(Settings → Devices), or at once when the Mac is locked or asleep. The Live Activity keeps up either
way. The same holds for Claude Code, Codex and Antigravity. While a phone has a pane open,
the agent draws for the phone's width, and the pane shows a
phone mark here; when the phone goes to the background or closes it, the pane is the Mac's size again.
A pane opens at once onto its conversation as the phone last saw it, kept on the phone (the newest
page of each pane, a few megabytes in all, forgotten with the Mac), and the Mac's page takes its place
as it comes. Once connected, the phone has every agent pane's conversation, those that need you first,
a few at a time, and keeps them current as the agents work, sending only what's new: any pane opens at
once, as it is now. Back from another app, the phone checks its connection and makes it again at once
when it's gone; Tailscale stays up for 25 seconds after the app leaves the screen, so a quick switch
finds it still there.
A message from the phone says what came of it, read in the agent's own conversation, the same for Claude
Code, Codex and Antigravity: Delivered once the agent has it, Queued while a busy agent holds it for later,
and in words when it didn't go: nothing took it, a subagent the Mac shows got it, or the Mac didn't answer.
Then it's back in the message box. A message to an agent that asks you something isn't typed into the
question; answer it first. A Mac with an older Akyba can only say Sent.
A pane's ⋯ has Review changes: its branch read as a review, the same one the Mac's Review page keeps.
It shows the branch and what it goes into, its pull request, the lines of code left to read and a scope
(Whole branch, Last turn, Since I last looked, Uncommitted); the files to tick as reviewed, with tests,
generated files and lock files folded away; the agent's turns under Turns and the commits none of them
made under Commits (every commit, on a branch whose work wasn't done in Akyba's panes), each commit a tap
from its files and their diffs; and each file's diff, where a tap on a line writes a comment
into To send and a second agent's findings sit under their lines with Send to agent and Dismiss. To send
goes to the pane's agent as one message once it's idle, the same for Claude Code, Codex and Antigravity;
while the agent works they wait under Waiting ("Waits until Codex finishes"), apart from those sent.
Ask for a review, the guide, Approve and Merge are on the Mac only; findings and To send work on both.
The first time a pane has changes, Yin's card beside its ⋯ says where Review is, once.
The Mac's assistants are on its page, under Stats, with the square and the words of whoever needs you, has news,
works or can't read a source; its ⋯ has them too. The list shows each one's portrait, its name, when its next
digest comes (or what went wrong) and its state's square; holding one pauses it or has it go on. A tap opens its
conversation, as the Mac's window has it: its digests, what couldn't wait, the rules it learned and the
reminders it set with Undo, and the replies and calls it holds for your yes, answered there (Send, Edit first
or Drop; Allow or Deny). A call says what it does ("Update issue on Tracker?") and lists everything it would
send by name, whole; the tool's exact name under it opens the call as it's sent, and a character that can't be
seen is written out. What a job found comes as the assistant's own message under a quiet line of where it came
from ("Chat · DM with Sam"), with "Needs your answer" in orange only when something waits, Open in for each
conversation, the small things in an Also line and any draft after it. A job or a personality level set in the
chat shows with Undo, a server a job needs asks to be switched on, and the weekly "I noticed" card is answered
line by line (Remember or Do it, No, or all at once). While it works, the last line says at what, with Stop; with
nothing said yet, a tap on one of its examples puts it in the message box. You write to it below, and its ⋯ has
what it learned (on or off, reworded, deleted), its settings and Pause or Resume. Its settings list what it does on
its own, each job in its words with when; a tap unfolds its last runs, Try it now, Runs by itself and Stop this
job. Versions shows what it was told before, marked as a diff, with Restore. Personality (Subtle, Balanced,
Expressive or My own) and Length (Normal, Short, Shortest or My own, your words kept with Save) are chosen there
too, with whether it asks once a week what to remember; its models and connections are there to read. What a job
does or when it comes changes in words, in the conversation. Making one, the rest of its settings, servers and
sign-ins, and what its runs used are the Mac's. News that can't wait, a digest and a reply or call held for you reach a phone that's away as
a notification that opens the conversation, with its own switch (Settings → Notifications: News from
assistants), once the phone knows a Mac that has some. Such a notification plays its character's own sound, and
holding an assistant's picture in its settings picks it up and letting go puts it down, each with its sound (a
tap plays none); Settings → Notifications: Assistant sounds turns them off, and the silent switch and Focus still
decide. A Mac on an older Akyba shows none of it.
Removing a phone (Settings → Devices) asks first, as the phone does when it removes a Mac. The app's
own Settings → About opens Support (akyba.dev/support) and the privacy policy.

Before the first message or file you send a Mac, the app says once where they go: to your own Mac,
where your agent may send them to its provider under your account. Cancel sends nothing and keeps what
you typed; the demo Mac never asks.

The phone's paperclip, beside a pane's message box, attaches anything: Photos (several at once),
Camera, or Files (a PDF, a spreadsheet, a zip, several at once); a file dragged onto the pane from
another app goes the same way. Each waits above the message box as a chip with its kind's icon,
name and size, an x to take it off, and a line along it while it travels to the Mac, so the agent's
terminal keeps up meanwhile. The message takes them along in the order they show: the Mac keeps each
under its own name in its own cache (`~/Library/Caches/Akyba/uploads`, out of the project,
removed when the pane closes and after a week), attaches photos for the agent and gives it every
other file's path to read. Files go up to 100 MB,
videos up to 500 MB; past that the chip turns red and says so. On the Mac nothing changes: dropping
any file on a terminal already types its path.

### Your other Macs

Run Akyba on more than one Mac (an always-on Mac without a monitor, say) and see them all from
one: add each in Settings → Devices. The other Mac's repositories join the tab row
after this Mac's, behind a divider and the Mac's name; the same repository on two Macs shows once
in each group. When that Mac goes away, the repository you're in keeps its tab, faint with a moon,
until the Mac is back or you leave it. Its panes are live terminals here, sized for this Mac while they show, each marked
with the Mac's name, and they ring orange and green like this Mac's. The title bar counts every
Mac's agents. A pane's ⋯ answers its agent's permission, maximises it or closes it on that Mac; ×
closes it after asking. Its sidebar is this Mac's, with the Mac's name faint after the repository's: its groups (new, renamed, moved and deleted there, a click shows a group's panes), its files in the same tree and editor (saved there, with its formatter, and never over a change made there since you opened the file), its changes with the same review (staging, reverting, one change at a time, what was asked, review comments to its agent, and the conflicts card), and its pull requests, started there. Your issues shows that Mac's issues for it, from its own tracker, and starts them there. Automations lists each linked Mac's automations under its name: picked, they're edited, paused, run, duplicated or deleted there, and Runs on, in an automation's form, puts a new one there or moves one there (its past runs are deleted from the Mac it left). While its repository shows, the status bar shows that Mac's plans and their usage, and its chip's card has them under its readings. Best of N on its repository starts the attempts there, and Compare attempts compares them there. Its simulators come after this Mac's in a pane's Simulator menu, with its name; chosen, one shows in the Simulator tab tagged with that Mac, and a click, drag or key reaches it there. Only that Mac's agents can use it. Waiting for you, ⇧⌘A and Send to several agents take in its agents too, after this Mac's: an answer goes to its pane there, and Go to pane shows it. New agent there offers that Mac's accounts ("as Work"), and its automations its accounts. The repository's ⋯ makes a file, folder, terminal or group there; its worktrees, history and diagrams stay that Mac's to open. New agent (⇧⌘N) on that Mac's repository starts the agent there ("New agent on Studio"), in a worktree of its own made by that Mac. The status bar has a chip for each linked Mac: its CPU, and Hot in orange once it slows itself down; pointing at it shows its CPU, GPU, memory and its pressure, disk and its activity, network, battery and heat. An agent there that needs you posts a notification naming the Mac, and while this window isn't in front its panes are that Mac's size again. Macs reach each other only through Akyba's own Tailscale,
signed in to your account on both, never through a Tailscale the Mac already runs, and each Mac
allows another once, as it allows a phone.

![Studio's akyba-relay beside this Mac's repositories, and Studio's load](images/other-macs.png)

Drop anything on a linked Mac's terminal, or paste it there: a screenshot, a spreadsheet, a whole folder, several at
once. It's sent to that Mac as it is, under its own name, and its path over there is typed once all of it
has arrived, so the agent can open it. A folder keeps what's in it, hidden and empty folders and scripts that run
included; only links that point outside it are left out, and the pane says so. When it takes more than a moment, the pane shows how far it is,
with an ✕ to stop it. Up to 1 GB goes at once; something bigger, or more than that Mac's disk has room for, isn't
sent, and the pane says why. If the link drops or you stop it, nothing is typed and what arrived is removed.
It's a copy, in that Mac's `~/Library/Caches/Akyba/uploads`: what the agent changes in it stays there, and it's
removed when the pane closes, or after a week. Folders, empty files and files over 100 MB need this version of Akyba on both Macs.

Shortcuts, menus and the command palette act on the linked repository while it shows, never on this Mac's
behind it. What can't be done there yet is off, and its shortcut says so.

- A linked Mac's panes follow Terminal or Conversation as this Mac's do: in conversation mode they
  show what that Mac sends of each agent's conversation, pictures included, with its questions answered
  here and files dropped on a pane sent there. A Mac whose Akyba is older shows its terminal.

## Issues (optional)

Connect a tracker in Settings → Integrations, or several at once, and New agent (⇧⌘N) also searches the
issues assigned to you; they're listed in the side panel on the right (⌘I, Your issues), with filters for what the tracker
has: status, priority, due date, its grouping (ClickUp's spaces, GitHub's repositories), list and
tag. ClickUp and Linear take a personal API key, and Jira your site, email and an API token; Create a
token opens the page that makes one. With more than one connected, the panel has a section per
tracker and New agent names each issue's tracker; the same key in two trackers stays two issues (Jira shows your
open issues, by project and issue type, the square blue while one is in progress). GitHub Issues uses the account `gh` is already signed in to (Settings and setup name it; Use turns it on, or Sign in signs it in there) and shows
the open issues assigned to you in every repository; an issue's branch is its number and title
(`12-filter-on-every-list-page`). Each repository can keep to its own issues in each tracker (Settings → Integrations): Jira's
projects and only the current sprint, Linear's teams and only the current cycle, ClickUp's spaces, and on GitHub the repository's own issues, which is
where it starts; with nothing chosen, everything assigned to you shows. Pick
one, and Akyba opens a pane (in its own worktree if you like) and starts your agent on it. Without a
tracker, New agent starts work you name, and the rest doesn't show up.

## Help

- **Help** (the ? beside Settings at the window's foot, and the menu bar's Help): Take the tour,
  Getting started, the keyboard shortcuts, what's new in the version you run (its release notes),
  checking for updates, the documentation, and Report a problem, which opens a new issue on GitHub
  that asks what happened and says which Akyba, macOS and chip it's about, and nothing else.

## Looks

A window goes down to 720 by 480, where a pane still fits beside the sidebar. A menu opens over its
button when there is no room under it.

One theme, Cyberdeck: square panels on a near-black ground, true greys, neon
signals and sharp icons. It follows macOS's appearance, or you pick light or dark (Settings →
Appearance). Terminals tell programs
which it is when they ask, so an agent's "Auto" theme matches, and switches with it.
