//! Conversation mode's pane: the agent's conversation drawn from its own record (Claude Code's
//! transcript, a Codex rollout, an Antigravity conversation) rather than its terminal, as the phone
//! draws it: what you said, the agent's answers in Markdown, its steps as quiet one-line rows. Under
//! it, what the agent asks of you, answered with buttons, and a message box that types into the
//! terminal, which keeps running underneath. Whatever can't be answered here says so and shows
//! the terminal.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use akyba_core::agents::Agent;
use akyba_core::agents::conversation::{self as shape, Ask, GroupKind};
use akyba_core::agents::state::AgentState;
use akyba_core::agents::steps;
use akyba_core::assistants::places;
use akyba_core::grid::layout::TabId;
use akyba_core::phone::conversation::{self, Turn};
use akyba_core::phone::delivery::{Showing, State, Tone};
use akyba_core::phone::protocol;
use akyba_design::{color, icon, radius, shadow, space, text, tone};
use akyba_terminal::view::{TerminalView, TerminalViewEvent};
use gpui_kit::component::input::{Enter, InputEvent, MoveDown, MoveUp, Textarea, TextareaState};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, Focusable, FollowMode, InteractiveElement as _,
    IntoElement, ListAlignment, ListState, ParentElement as _, PathPromptOptions, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, WeakEntity, Window, div, list,
    prelude::FluentBuilder as _, px,
};

use gpui_kit::StyledImage as _;
use gpui_kit::component::Sizable as _;

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::workspace::{SessionFile, Workspace};

/// How long a linked Mac has to send a pane's conversation before its pane shows the terminal.
const LINKED_ANSWERS_WITHIN: Duration = Duration::from_secs(6);
/// How often a followed conversation's file is looked at, as the phone follows one.
const FOLLOW_EVERY: Duration = Duration::from_millis(500);
/// How many of the last turns have their pictures read as the conversation opens.
const PICTURES_AHEAD: usize = 240;
/// How far past the turns in sight the list lays turns out, so they don't pop in while scrolling.
const OVERDRAW: f32 = 800.; // off-scale: about a screen
/// How long a picture's paste takes to settle before the next, as the phone waits: an agent still
/// attaching a picture drops what's typed meanwhile.
const PICTURE_SETTLES: Duration = Duration::from_millis(1200);
const PASTE_SETTLES: Duration = Duration::from_millis(200);
/// How long a linked Mac has to say a message reached its pane before it's taken as lost.
const NO_ANSWER_WITHIN: Duration = Duration::from_secs(10);

/// What a pane in conversation mode shows, or onboarding's sample of it.
pub struct ConversationView {
    /// The pane, its terminal and its window; none for a sample.
    pane: Option<(TabId, Entity<TerminalView>, WeakEntity<Workspace>)>,
    /// A linked Mac's pane instead (by the Mac's key and the pane's id there), and the window it
    /// shows in, told when that Mac turns out not to send conversations.
    there: Option<(u64, String, WeakEntity<Workspace>)>,
    /// That Mac didn't send the conversation: an older Akyba, whose pane shows its terminal.
    unsupported: bool,
    /// Waits a while for that Mac's first answer.
    checking: Option<Task<()>>,
    turns: Vec<Turn>,
    /// The conversation's file has been looked at once: until then it's being read.
    read: bool,
    /// Runs of steps opened or closed by hand, by their first step's id, kept while the pane lives;
    /// the rest show as the setting says (`steps_shown`, as last read).
    chosen_runs: HashMap<String, bool>,
    steps_shown: steps::Shown,
    /// Steps showing their output or diff, by id.
    expanded: HashSet<String>,
    /// The turns as a list that lays out only what's in sight (a long session has hundreds of
    /// answers, and laying them all out each frame made scrolling slow), and its rows, each with
    /// what it shows summed up, so a row is measured again only when that changes.
    list: ListState,
    rows: Vec<(Row, u64)>,
    composer: Entity<TextareaState>,
    /// Files to send with the next message, in the order they were added.
    attached: Vec<PathBuf>,
    /// The conversation's file, as last found, which its pictures are read from.
    file: Option<(PathBuf, Agent)>,
    /// The pictures in its turns, by id, as far as they've been read.
    pictures: HashMap<String, Shown>,
    /// The agent's screen shown in place, while it waits on one nothing here can read: its first
    /// line, which names the step once it folds.
    screen: Option<String>,
    /// How many of the screen's lines it shows: the most it has used since it appeared, so the card
    /// never shrinks under the lines it shows (a shorter terminal would push them out of sight).
    screen_lines: usize,
    /// How tall that is, as last laid out: a change keeps the conversation's end in sight.
    screen_px: gpui_kit::Pixels,
    /// Screens shown in place before, folded into one line each after the turns they came after.
    folded: Vec<(usize, String)>,
    /// The answers offered now, and the one the arrow keys are on.
    offered: Vec<protocol::Choice>,
    highlight: usize,
    /// The whole view's: a click anywhere in it, or the keyboard anywhere in it, is the pane's.
    focus: FocusHandle,
    following: Option<Task<()>>,
    /// The last message sent from here while it's shown above the message box: on its way, then
    /// what came of it, as the phone shows it.
    sent: Option<Sent>,
    /// Words to put back in the message box, as it's drawn next: a message that didn't go.
    restore: Option<String>,
    /// Takes the last word about a message away once it has been read.
    forgetting: Option<Task<()>>,
    /// Where the message box was last laid out, in the window, so its words stay clear of the
    /// assistants standing over it.
    box_at: std::rc::Rc<std::cell::Cell<Option<places::Rect>>>,
    _composer: Subscription,
}

impl ConversationView {
    /// The conversation of `tab`'s agent, followed while the view lives.
    pub fn new(
        tab: TabId,
        terminal: Entity<TerminalView>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let follow = Self::follow(tab, workspace.clone(), cx);
        let mut view = Self::with(Vec::new(), window, cx);
        view.pane = Some((tab, terminal, workspace));
        view.following = Some(follow);
        view
    }

    /// The conversation of a linked Mac's pane, as that Mac sends it over the link (the phone's
    /// protocol). A Mac that sends none within a few seconds is an older Akyba: its pane shows its
    /// terminal, with nothing said.
    pub fn linked(
        key: u64,
        pane: String,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let heard = crate::machines::follow_chat(key, &pane, cx);
        let mut view = Self::with(Vec::new(), window, cx);
        view.there = Some((key, pane, workspace.clone()));
        view.following = Some(cx.spawn(async move |this, cx| {
            while let Ok(news) = heard.recv().await {
                let alive = if let crate::machines::ChatNews::Picture { id, mime, data } = news {
                    let named = id.clone();
                    let saved = cx
                        .background_spawn(async move {
                            let picture =
                                mime.zip(data).map(|(mime, data)| conversation::Picture::Inline { mime, data });
                            picture.and_then(|picture| picture.saved_in(&pictures_folder(), &named))
                        })
                        .await;
                    this.update(cx, |this, cx| {
                        this.pictures.insert(id, saved.map_or(Shown::Missing, Shown::Ready));
                        cx.notify();
                    })
                } else {
                    this.update(cx, |this, cx| this.heard_there(news, cx))
                };
                if alive.is_err() {
                    break;
                }
            }
        }));
        view.checking = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LINKED_ANSWERS_WITHIN).await;
            let _ = this.update(cx, |this, cx| {
                if !this.read {
                    this.unsupported = true;
                    let _ = workspace.update(cx, |_, cx| cx.notify());
                }
            });
        }));
        view
    }

    /// What a linked Mac said about its pane's conversation: its newest turns, or ones new or changed.
    fn heard_there(&mut self, news: crate::machines::ChatNews, cx: &mut Context<Self>) {
        match news {
            crate::machines::ChatNews::Turns(turns) => self.took(turns, cx),
            crate::machines::ChatNews::Update(changed) => {
                let mut turns = self.turns.clone();
                for turn in changed {
                    match turns.iter_mut().find(|kept| kept.id == turn.id) {
                        Some(kept) => *kept = turn,
                        None => turns.push(turn),
                    }
                }
                self.took(turns, cx);
            }
            crate::machines::ChatNews::Delivery { id, state } => self.heard_sent(&id, Showing::Is(state), cx),
            crate::machines::ChatNews::Picture { .. } => {}
        }
    }

    /// A conversation that's only shown, with made-up `turns`: onboarding's picture of the mode.
    pub fn sample(turns: Vec<Turn>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self::with(turns, window, cx);
        view.read = true;
        // Its end shows, as a followed conversation's does.
        view.show_end();
        view
    }

    fn with(turns: Vec<Turn>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder("Write to the agent").auto_grow(1, 6).submit_on_enter(true)
        });
        // Return sends; Shift-Return starts a new line. Writing here is using the pane, as typing in
        // its terminal is: a finished turn is seen, and its ring goes.
        let subscription = cx.subscribe_in(&composer, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { shift: false, .. } => this.send(window, cx),
            InputEvent::Focus => this.used(cx),
            _ => {}
        });
        // A spike can fill the message box and attach a file (`AKYBA_CONVERSATION_TEXT`,
        // `AKYBA_CONVERSATION_ATTACH`), for pictures of it.
        if let Ok(typed) = std::env::var("AKYBA_CONVERSATION_TEXT") {
            composer.update(cx, |composer, cx| composer.set_value(typed, window, cx));
        }
        let attached = std::env::var_os("AKYBA_CONVERSATION_ATTACH").map(PathBuf::from).into_iter().collect();
        // And show what came of a message (`AKYBA_CONVERSATION_DELIVERY`: a state's protocol word,
        // `sending` or `unreached`).
        let sent = std::env::var("AKYBA_CONVERSATION_DELIVERY").ok().and_then(|named| {
            let showing = match named.as_str() {
                "sending" => Showing::Sending,
                "unreached" => Showing::Unreached,
                named => Showing::Is(State::named(named)?),
            };
            Some(Sent { id: String::new(), words: String::new(), showing })
        });
        // Bottom up, as a chat is, following its end while it's scrolled there.
        let list = ListState::new(0, ListAlignment::Bottom, px(OVERDRAW));
        list.set_follow_mode(FollowMode::Tail);
        Self {
            pane: None,
            there: None,
            unsupported: false,
            checking: None,
            turns,
            read: false,
            chosen_runs: HashMap::new(),
            steps_shown: steps::Shown::default(),
            expanded: HashSet::new(),
            list,
            rows: Vec::new(),
            composer,
            attached,
            file: None,
            pictures: HashMap::new(),
            screen: None,
            screen_lines: 0,
            screen_px: px(0.),
            folded: Vec::new(),
            offered: Vec::new(),
            highlight: 0,
            focus: cx.focus_handle(),
            following: None,
            sent,
            restore: None,
            forgetting: None,
            box_at: std::rc::Rc::default(),
            _composer: subscription,
        }
    }

    /// Reads the conversation's file whenever it changes, off the main thread: a Claude session
    /// only from where it was last read, so a long one isn't read whole again on every turn.
    fn follow(tab: TabId, workspace: WeakEntity<Workspace>, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut reader = Reader::default();
            loop {
                let Ok(session) = workspace.read_with(cx, |workspace, cx| workspace.phone_reading(tab, cx).1) else {
                    break;
                };
                let (found, back) = cx
                    .background_spawn(async move {
                        let found = reader.look(session.as_ref());
                        (found, reader)
                    })
                    .await;
                reader = back;
                let file = reader.file.clone();
                let alive = this.update(cx, |this, cx| {
                    this.file = file;
                    if let Some(turns) = found {
                        this.took(turns, cx);
                    } else if !this.read {
                        this.read = true;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
                cx.background_executor().timer(FOLLOW_EVERY).await;
            }
        })
    }

    /// New turns: shown, and followed when the conversation was scrolled to its end (the list
    /// follows its end by itself while it's there).
    #[profiling::function]
    fn took(&mut self, turns: Vec<Turn>, cx: &mut Context<Self>) {
        if !self.read {
            self.show_end();
        }
        self.turns = turns;
        self.read = true;
        cx.notify();
    }

    /// The message box, for focusing: conversation mode gives it the keys when the pane has focus.
    /// Moves between the answers offered, or picks the one the keys are on: while answers are
    /// offered and the message box is empty, wherever the keyboard is in the view. False when it
    /// isn't for the answers, so the key goes on to what it was for.
    fn pick(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.offered.is_empty() || !self.composer.read(cx).value().is_empty() {
            return false;
        }
        let last = self.offered.len() - 1;
        match pick {
            Pick::Up => self.highlight = self.highlight.saturating_sub(1),
            Pick::Down => self.highlight = (self.highlight + 1).min(last),
            Pick::This => {
                let choice = self.offered[self.highlight.min(last)].clone();
                let saying_no = choice.label.to_lowercase().starts_with("no");
                self.answer(Some(&choice.key), !saying_no, window, cx);
            }
        }
        cx.notify();
        true
    }

    /// Whether the keyboard is anywhere in the view: its message box, a selection in its turns, or
    /// the view itself.
    pub fn holds_focus(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        self.focus.contains_focused(window, cx)
    }

    pub fn composer_focus(&self, cx: &gpui_kit::App) -> FocusHandle {
        self.composer.read(cx).focus_handle(cx)
    }

    /// Whether the agent's screen shows in place, taking the keys it's given.
    pub fn shows_screen(&self) -> bool {
        self.screen.is_some()
    }

    /// Keeps up with what's asked: the answers the arrow keys move through, and a screen shown in
    /// place, which takes the keys as it appears and folds into a step when the agent moves on.
    fn follow_ask(&mut self, ask: &Ask, window: &mut Window, cx: &mut Context<Self>) {
        let offered = match ask {
            Ask::Permission { choices, .. } | Ask::Question { choices, .. } => choices.clone(),
            _ => Vec::new(),
        };
        if offered != self.offered {
            self.offered = offered;
            self.highlight = 0;
        }
        let Some(terminal) = self.terminal(cx) else { return };
        if *ask == Ask::Terminal {
            let first = terminal
                .read(cx)
                .terminal()
                .screen_text()
                .into_iter()
                .map(|line| line.trim().to_owned())
                .find(|line| !line.is_empty())
                .unwrap_or_default();
            if self.screen.is_none() {
                self.show_end();
                if self.composer_focus(cx).contains_focused(window, cx) {
                    let focus = terminal.focus_handle(cx);
                    cx.defer_in(window, move |_, window, cx| window.focus(&focus, cx));
                }
            }
            let screen = terminal.read(cx).terminal().screen_text();
            let last = screen.iter().rposition(|row| !row.trim().is_empty());
            // Its lines and one for the cursor. An agent's screen is drawn by the time it waits on
            // it, so the first look has it all; one that adds lines below grows the card.
            let used = last.map_or(1, |last| last + 2);
            self.screen_lines = self.screen_lines.max(used).max(SCREEN_LINES_LEAST);
            // A card that changes height keeps the conversation's end in sight.
            let height = screen_height(&terminal, self.screen_lines, cx);
            if height != self.screen_px {
                self.show_end();
                self.screen_px = height;
            }
            self.screen = Some(first);
        } else if let Some(first) = self.screen.take() {
            self.screen_lines = 0;
            self.folded.push((self.turns.len(), first));
            if terminal.focus_handle(cx).contains_focused(window, cx) {
                let focus = self.composer_focus(cx);
                cx.defer_in(window, move |_, window, cx| window.focus(&focus, cx));
            }
        }
    }

    /// The agent's terminal: this Mac's, or a linked Mac's pane as opened here.
    fn terminal(&self, cx: &gpui_kit::App) -> Option<Entity<TerminalView>> {
        if let Some((key, pane, _)) = &self.there {
            return crate::machines::get(*key, cx).and_then(|machine| machine.terminal(pane));
        }
        self.pane.as_ref().map(|(_, terminal, _)| terminal.clone())
    }

    /// A linked Mac's pane, as that Mac last listed it.
    fn pane_there(&self, cx: &gpui_kit::App) -> Option<akyba_core::phone::remote::Pane> {
        let (key, pane, _) = self.there.as_ref()?;
        crate::machines::get(*key, cx)?.panes.iter().find(|listed| listed.id == *pane).cloned()
    }

    /// Whether this is a linked Mac's pane whose Akyba sends no conversations: it shows its terminal.
    pub fn unsupported(&self) -> bool {
        self.unsupported
    }

    /// Keys for the agent, as typed in its terminal: here, or over the link to a linked Mac.
    fn type_keys(&self, bytes: &[u8], cx: &mut Context<Self>) {
        if let Some((key, pane, _)) = &self.there {
            crate::machines::say_bytes(*key, akyba_core::phone::protocol::frame(pane, bytes), cx);
        } else if let Some(terminal) = self.terminal(cx) {
            terminal.update(cx, |terminal, _| terminal.write(bytes.to_vec()));
        }
    }

    fn state(&self, cx: &gpui_kit::App) -> AgentState {
        if self.there.is_some() {
            return self.pane_there(cx).map_or(AgentState::Idle, |pane| pane.state());
        }
        self.terminal(cx).map_or(AgentState::Idle, |terminal| terminal.read(cx).state)
    }

    /// Sends what's written, with the files attached first, into the agent's terminal as typed
    /// there: each file's path pasted (an agent attaches a pasted picture), then the words, then
    /// Return once the pastes have settled. Then follows what came of it, as the phone's messages
    /// are followed (`crate::phone::delivery`): never typed into a question the agent's keys
    /// answer, shown as on its way, queued, delivered or lost, and put back here when it didn't go.
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.composer.read(cx).value().trim().to_owned();
        if words.is_empty() && self.attached.is_empty() {
            return;
        }
        // What's typed into a permission or a picker is taken as its answer: the words stay here.
        if self.ask(cx).takes_keys() {
            self.sent = Some(Sent { id: String::new(), words: String::new(), showing: Showing::Is(State::Asking) });
            self.forget_later(String::new(), Showing::Is(State::Asking), cx);
            cx.notify();
            return;
        }
        let id = message_id();
        if let Some((key, pane, _)) = self.there.clone() {
            self.send_there(key, pane, words, id, window, cx);
            return;
        }
        let Some(terminal) = self.terminal(cx) else { return };
        let Some((tab, _, workspace)) = self.pane.clone() else { return };
        let (agent, session) = workspace.upgrade().map_or((None, None), |workspace| {
            let workspace = workspace.read(cx);
            (workspace.agent_in(tab), workspace.phone_reading(tab, cx).1)
        });
        let mut pastes: Vec<(String, Duration)> = self
            .attached
            .drain(..)
            .map(|path| {
                let picture = is_picture(&path);
                let shown = akyba_core::phone::upload::pasted_path(&path.to_string_lossy());
                (
                    if picture { shown } else { format!("{shown} ") },
                    if picture { PICTURE_SETTLES } else { PASTE_SETTLES },
                )
            })
            .collect();
        // Files alone have no words to find in the conversation: they're typed, and that's all.
        let followed = !words.is_empty();
        if followed {
            pastes.push((words.clone(), PASTE_SETTLES));
            self.sent = Some(Sent { id: id.clone(), words: words.clone(), showing: Showing::Sending });
        }
        self.composer.update(cx, |composer, cx| composer.set_value("", window, cx));
        self.show_end();
        self.used(cx);
        let terminal = terminal.downgrade();
        // Each message is followed to its end, so one sent after it doesn't stop it half typed:
        // what's said about an earlier one is only not shown.
        cx.spawn(async move |this, cx| {
            let before = match agent {
                Some(_) if followed => crate::phone::delivery::conversation_at(session, None, cx).await,
                _ => None,
            };
            for (text, settle) in pastes {
                if terminal.update(cx, |terminal, _| terminal.paste(&text)).is_err() {
                    return;
                }
                cx.background_executor().timer(settle).await;
            }
            let _ = terminal.update(cx, |terminal, _| terminal.write(b"\r".to_vec()));
            if !followed {
                return;
            }
            let Some(agent) = agent else {
                let _ = this.update(cx, |this, cx| this.heard_sent(&id, Showing::Is(State::Typed), cx));
                return;
            };
            let view = this.clone();
            crate::phone::delivery::follow(
                before,
                agent,
                &words,
                move |cx| workspace.upgrade()?.read(cx).phone_reading(tab, cx).1,
                // Gone with the view: nobody is left to tell.
                move |cx| {
                    view.upgrade()?;
                    Some(terminal.upgrade()?.read(cx).state)
                },
                |state, cx| {
                    let _ = this.update(cx, |this, cx| this.heard_sent(&id, Showing::Is(state), cx));
                },
                cx,
            )
            .await;
        })
        .detach();
        cx.notify();
    }

    /// Sends what's written to a linked Mac's pane: its files went over as they were attached; the
    /// words are typed there, and that Mac says what came of them, when it's new enough to.
    fn send_there(
        &mut self,
        key: u64,
        pane: String,
        words: String,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !words.is_empty() {
            let says = crate::machines::get(key, cx).is_some_and(|machine| machine.delivery);
            let paste = akyba_core::phone::protocol::FromPhone::Paste {
                pane,
                text: words.clone(),
                submit: true,
                uploads: Vec::new(),
                id: says.then(|| id.clone()),
            };
            crate::machines::tell(key, &paste, cx);
            let showing = if says { Showing::Sending } else { Showing::Is(State::Typed) };
            self.sent = Some(Sent { id: id.clone(), words, showing });
            if says {
                Self::no_answer_after(id, cx);
            } else {
                self.forget_later(id, showing, cx);
            }
        }
        self.composer.update(cx, |composer, cx| composer.set_value("", window, cx));
        self.show_end();
        cx.notify();
    }

    /// What came of the message `id`, when it's still the one shown: a message that didn't go is
    /// put back in the message box, and the last word goes once it has been read.
    fn heard_sent(&mut self, id: &str, showing: Showing, cx: &mut Context<Self>) {
        let Some(sent) = self.sent.as_mut().filter(|sent| sent.id == id) else { return };
        sent.showing = showing;
        if showing.lasts().is_some() && !showing.went() {
            self.restore = Some(sent.words.clone());
        }
        self.forget_later(id.to_owned(), showing, cx);
        cx.notify();
    }

    /// Takes `showing` away once it has been read, if it's the last word about `id`.
    fn forget_later(&mut self, id: String, showing: Showing, cx: &mut Context<Self>) {
        let Some(after) = showing.lasts() else { return };
        self.forgetting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |this, cx| {
                if this.sent.as_ref().is_some_and(|sent| sent.id == id && sent.showing == showing) {
                    this.sent = None;
                    cx.notify();
                }
            });
        }));
    }

    /// A linked Mac that says nothing of a message in time didn't get it, as far as anyone here
    /// can tell: the phone's rule (`MacSession`'s `deliveryAnswer`).
    fn no_answer_after(id: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NO_ANSWER_WITHIN).await;
            let _ = this.update(cx, |this, cx| {
                if this.sent.as_ref().is_some_and(|sent| sent.id == id && sent.showing == Showing::Sending) {
                    this.heard_sent(&id, Showing::Unreached, cx);
                }
            });
        })
        .detach();
    }

    /// Says the pane was used, as its terminal does when it's typed or clicked in.
    fn used(&self, cx: &mut Context<Self>) {
        if self.there.is_none()
            && let Some(terminal) = self.terminal(cx)
        {
            terminal.update(cx, |_, cx| cx.emit(TerminalViewEvent::Used));
        }
    }

    /// Stops the agent's turn, as Escape does in its terminal.
    fn stop(&mut self, cx: &mut Context<Self>) {
        self.type_keys(&[0x1b], cx);
    }

    /// Asks for files to send with the next message.
    fn attach(window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let _ = this.update(cx, |this, cx| this.take_files(paths, cx));
        })
        .detach();
    }

    /// Answers what the agent asks with one of its answers, by key, or Yes or No when none could
    /// be read: what pressing it in the terminal would do.
    fn answer(&self, key: Option<&str>, allow: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((mac, pane, _)) = &self.there {
            use akyba_core::phone::protocol::FromPhone;
            let message = match key {
                Some(key) => FromPhone::Choose { pane: pane.clone(), key: key.to_owned() },
                None => FromPhone::Answer { pane: pane.clone(), allow },
            };
            crate::machines::tell(*mac, &message, cx);
            if !allow {
                self.composer.update(cx, |composer, cx| composer.focus(window, cx));
            }
            return;
        }
        let Some((tab, _, workspace)) = &self.pane else { return };
        let tab = *tab;
        let saying_no = !allow;
        let _ = workspace.update(cx, |workspace, cx| match key {
            Some(key) => workspace.choose(tab, key, cx),
            None => workspace.answer_permission(tab, allow, cx),
        });
        // An answer that says no is usually followed by why: the message box has the keys.
        if saying_no {
            self.composer.update(cx, |composer, cx| composer.focus(window, cx));
        }
    }

    fn ask(&self, cx: &gpui_kit::App) -> Ask {
        if self.there.is_some() {
            let Some(pane) = self.pane_there(cx) else { return Ask::Nothing };
            let state = pane.state();
            return akyba_core::agents::conversation::ask_there(
                pane.waiting.as_ref(),
                state == AgentState::NeedsYou,
                state == AgentState::Error,
            );
        }
        let Some((tab, _, workspace)) = &self.pane else { return Ask::Nothing };
        workspace.upgrade().map_or(Ask::Nothing, |workspace| workspace.read(cx).conversation_ask(*tab, cx))
    }
}

impl Focusable for ConversationView {
    fn focus_handle(&self, cx: &gpui_kit::App) -> FocusHandle {
        self.composer_focus(cx)
    }
}

/// Where a conversation's pictures are saved to be drawn: Akyba's own, among the Mac's temporary
/// files, as they're only a cache of what the transcript holds.
fn pictures_folder() -> PathBuf {
    std::env::temp_dir().join(format!("{}-pictures", akyba_core::channel::Channel::current().slug()))
}

/// Whether a file is a picture an agent attaches when its path is pasted.
fn is_picture(path: &Path) -> bool {
    path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| {
        matches!(extension.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic")
    })
}

/// Where a pane's conversation is, and its turns as last read.
#[derive(Default)]
struct Reader {
    /// Which session was read: a new one (after /clear, a resume) is read from its start.
    session: Option<String>,
    file: Option<(PathBuf, Agent)>,
    seen: Option<SystemTime>,
    /// The file as read so far, whichever agent's: only what's appended is read again.
    read: Option<conversation::TranscriptFile>,
}

impl Reader {
    /// The conversation's turns when its file changed since the last look; none when it didn't.
    /// Blocks.
    #[profiling::function]
    fn look(&mut self, session: Option<&SessionFile>) -> Option<Vec<Turn>> {
        let key = session.map(|session| match session {
            SessionFile::Claude(path) | SessionFile::Antigravity(path) => path.display().to_string(),
            SessionFile::Codex(id) => id.clone(),
        });
        if key != self.session {
            *self = Self { session: key, ..Self::default() };
        }
        // A Codex rollout appears once its first turn is written: looked for until then.
        if self.file.is_none() {
            self.file = session.and_then(crate::phone::data::conversation_file);
        }
        let (path, agent) = self.file.as_ref()?;
        let modified = std::fs::metadata(path).and_then(|meta| meta.modified()).ok();
        if modified.is_some() && modified == self.seen {
            return None;
        }
        self.seen = modified;
        let read = self.read.get_or_insert_with(|| conversation::TranscriptFile::new(*agent));
        if read.read(path).is_err() {
            self.read = None;
            return Some(Vec::new());
        }
        Some(read.turns().to_vec())
    }
}

impl Render for ConversationView {
    #[profiling::function]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.read_pictures(cx);
        if let Some(words) = self.restore.take()
            && self.composer.read(cx).value().is_empty()
        {
            self.composer.update(cx, |composer, cx| composer.set_value(words, window, cx));
        }
        self.steps_shown = self
            .workspace()
            .and_then(|workspace| workspace.upgrade())
            .map_or_else(steps::Shown::default, |workspace| workspace.read(cx).settings().tool_steps);
        let ask = self.ask(cx);
        self.follow_ask(&ask, window, cx);
        let working = self.state(cx) == AgentState::Working;
        div()
            .id("conversation")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            // The question card and the last turn sit 4 above the message box: the gap between cards.
            .gap(len(space::SPACE_1))
            // Files dropped from Finder or a screenshot tool go with the next message, as a
            // terminal pane types them in; the pane lights up while they're over it.
            .drag_over::<gpui_kit::ExternalPaths>(|style, _, _, _| style.bg(theme::tone(tone::HOVER)))
            // With answers offered and nothing written, ↑ and ↓ move between them and Return picks.
            .capture_key_down(cx.listener(|this, event: &gpui_kit::KeyDownEvent, window, cx| {
                // Shift-Tab in an empty message box cycles the agent's mode (plan, auto-accept), as
                // it does in its terminal.
                if event.keystroke.key == "tab"
                    && event.keystroke.modifiers.shift
                    && this.composer.read(cx).value().is_empty()
                {
                    this.type_keys(b"\x1b[Z", cx);
                    cx.stop_propagation();
                    return;
                }
                let pick = match event.keystroke.key.as_str() {
                    "up" => Pick::Up,
                    "down" => Pick::Down,
                    "enter" => Pick::This,
                    _ => return,
                };
                if this.pick(pick, window, cx) {
                    cx.stop_propagation();
                }
            }))
            // The message box binds the same keys to its own actions, which come before the keys
            // themselves: they're caught on their way down to it.
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                if this.pick(Pick::Up, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                if this.pick(Pick::Down, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                if this.pick(Pick::This, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_drop(cx.listener(|this, dropped: &gpui_kit::ExternalPaths, window, cx| {
                this.take_files(dropped.paths().to_vec(), cx);
                this.composer.update(cx, |composer, cx| composer.focus(window, cx));
                this.used(cx);
                cx.notify();
            }))
            .child(self.render_turns(cx))
            .children(self.render_ask(ask, cx))
            .child(self.render_composer(working, window, cx))
    }
}

impl ConversationView {
    /// Shows the conversation's end, and follows it from there.
    fn show_end(&self) {
        self.list.set_follow_mode(FollowMode::Tail);
    }
}

/// A message sent from here, while what came of it is shown.
struct Sent {
    id: String,
    /// Its words, to put back when it didn't go.
    words: String,
    showing: Showing,
}

/// A picture in a turn, as far as it's been read.
#[derive(Clone)]
enum Shown {
    Reading,
    /// On the Mac, where it can be drawn from and opened.
    Ready(PathBuf),
    /// Its bytes couldn't be read.
    Missing,
}

/// A row of the conversation's list.
#[derive(Clone)]
enum Row {
    /// A run of turns shown together.
    Turns(shape::Group),
    /// A screen shown in place before, folded into its first line.
    Folded(String),
    /// The agent's screen, in place, while it waits on what only it shows.
    Screen,
    /// Nothing said yet, or the conversation still being read.
    Note,
}

/// How tall a picture shows in a turn, as the phone's are.
const PICTURE_HEIGHT: f32 = 96.; // off-scale: a thumbnail, not a control
/// What a key does to the answers offered.
#[derive(Clone, Copy)]
enum Pick {
    Up,
    Down,
    This,
}

/// How tall a file's chip is, as the chips elsewhere (`chrome::chip`).
/// How tall the agent's screen shows in place: room for a login page or a menu of its own.
const SCREEN_HEIGHT: f32 = 480.; // off-scale: most of a pane, then it scrolls
/// The fewest lines it shows, so a prompt of one line still reads as a screen.
const SCREEN_LINES_LEAST: usize = 4;
/// How much wider than tall a picture's box is; the picture fits inside it, whatever its shape.
const PICTURE_WIDEST: f32 = 1.6;

impl ConversationView {
    /// Reads the pictures of the turns showing that haven't been read yet, off the main thread:
    /// each from the conversation's file, an inline one saved once where it can be drawn from.
    /// Files for the agent: kept to go with the next message here; to a linked Mac's pane they go
    /// at once, the way a drop on its terminal sends them.
    fn take_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if let Some((key, pane, _)) = &self.there {
            let handed = paths.into_iter().map(akyba_core::machines::transfer::Handed::Path).collect();
            crate::machines::transfer::send(*key, &pane.clone(), handed, cx);
        } else {
            self.attached.extend(paths);
        }
        cx.notify();
    }

    fn read_pictures(&mut self, cx: &mut Context<Self>) {
        if let Some((key, pane, _)) = &self.there {
            let wanted: Vec<String> = self
                .turns
                .iter()
                .rev()
                .take(PICTURES_AHEAD)
                .flat_map(|turn| turn.images.iter().map(|image| image.id.clone()))
                .filter(|id| !self.pictures.contains_key(id))
                .collect();
            for id in wanted {
                crate::machines::ask_picture(*key, pane, &id, cx);
                self.pictures.insert(id, Shown::Reading);
            }
            return;
        }
        let Some((path, agent)) = self.file.clone() else { return };
        let wanted: Vec<String> = self
            .turns
            .iter()
            .rev()
            .take(PICTURES_AHEAD)
            .flat_map(|turn| turn.images.iter().map(|image| image.id.clone()))
            .filter(|id| !self.pictures.contains_key(id))
            .collect();
        if wanted.is_empty() {
            return;
        }
        for id in &wanted {
            self.pictures.insert(id.clone(), Shown::Reading);
        }
        let read = cx.background_spawn(async move {
            let lines: Vec<String> = std::fs::File::open(&path)
                .map(|file| std::io::BufRead::lines(std::io::BufReader::new(file)).map_while(Result::ok).collect())
                .unwrap_or_default();
            let folder = pictures_folder();
            wanted
                .into_iter()
                .map(|id| {
                    let picture = conversation::picture(lines.iter().cloned(), agent == Agent::Codex, &id);
                    let saved = picture.and_then(|picture| picture.saved_in(&folder, &id));
                    (id, saved.map_or(Shown::Missing, Shown::Ready))
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                this.pictures.extend(read);
                cx.notify();
            });
        })
        .detach();
    }

    /// A turn's pictures in a row, each opening in the editor on a click; one still being read, or
    /// that couldn't be, a quiet square with its name.
    fn render_pictures(&self, images: &[conversation::Image], cx: &mut Context<Self>) -> Option<AnyElement> {
        if images.is_empty() {
            return None;
        }
        let mut row = div().flex().flex_wrap().gap(len(space::SPACE_1));
        for image in images {
            let id = gpui_kit::ElementId::Name(format!("picture-{}", image.id).into());
            let tile = match self.pictures.get(&image.id) {
                Some(Shown::Ready(path)) => {
                    let opened = path.clone();
                    div()
                        .id(id)
                        .flex_none()
                        .overflow_hidden()
                        .cursor_pointer()
                        .child(
                            gpui_kit::img(path.clone())
                                .w(px(PICTURE_HEIGHT * PICTURE_WIDEST))
                                .h(px(PICTURE_HEIGHT))
                                .object_fit(gpui_kit::ObjectFit::Contain),
                        )
                        .tooltip(chrome::tip("Open the picture"))
                        .on_click(cx.listener(move |this, _, window, cx| this.open_picture(&opened, window, cx)))
                        .into_any_element()
                }
                _ => div()
                    .id(id)
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(len(space::SPACE_1))
                    .size(px(PICTURE_HEIGHT))
                    .bg(theme::tone(tone::PRESSED))
                    .text_scale(text::META)
                    .text_color(theme::color(color::INK_MUTED))
                    .child(chrome::icon("image", icon::MD, theme::color(color::INK_FAINT)))
                    .child(image.name.clone())
                    .into_any_element(),
            };
            row = row.child(tile);
        }
        Some(row.into_any_element())
    }

    fn open_picture(&self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, _, workspace)) = &self.pane else { return };
        let _ = workspace.update(cx, |workspace, cx| workspace.open_file(path, window, cx));
    }

    /// The rows the turns show as: each run of turns, the screens folded among them, the agent's
    /// screen in place, or a note while there's nothing yet.
    fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut folded = self.folded.iter().peekable();
        for group in shape::groups(&self.turns) {
            while let Some((_, first)) = folded.next_if(|(after, _)| *after <= group.turns.start) {
                rows.push(Row::Folded(first.clone()));
            }
            rows.push(Row::Turns(group));
        }
        rows.extend(folded.map(|(_, first)| Row::Folded(first.clone())));
        if self.screen.is_some() && self.terminal_shown() {
            rows.push(Row::Screen);
        }
        if rows.is_empty() {
            rows.push(Row::Note);
        }
        rows
    }

    /// Whether the agent's screen can show in place: there's a terminal to show.
    fn terminal_shown(&self) -> bool {
        self.pane.is_some() || self.there.is_some()
    }

    /// What a row shows, summed up: whatever changes its height changes this.
    fn row_key(&self, row: &Row) -> u64 {
        use std::hash::{Hash as _, Hasher as _};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        match row {
            Row::Turns(group) => {
                0u8.hash(&mut hasher);
                group.turns.hash(&mut hasher);
                let turns = &self.turns[group.turns.clone()];
                if group.kind == GroupKind::Steps {
                    self.run_open(turns).hash(&mut hasher);
                }
                for turn in turns {
                    turn.id.hash(&mut hasher);
                    turn.text.hash(&mut hasher);
                    self.expanded.contains(&turn.id).hash(&mut hasher);
                    if let Some(call) = &turn.call {
                        call.status.hash(&mut hasher);
                        call.output.as_ref().map(String::len).hash(&mut hasher);
                        call.diff.len().hash(&mut hasher);
                    }
                    for image in &turn.images {
                        image.id.hash(&mut hasher);
                        matches!(self.pictures.get(&image.id), Some(Shown::Ready(_))).hash(&mut hasher);
                    }
                }
            }
            Row::Folded(first) => {
                1u8.hash(&mut hasher);
                first.hash(&mut hasher);
            }
            Row::Screen => {
                2u8.hash(&mut hasher);
                f32::from(self.screen_px).to_bits().hash(&mut hasher);
            }
            Row::Note => {
                3u8.hash(&mut hasher);
                self.read.hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    /// Brings the list up to date with the rows: a row whose summary changed is measured again,
    /// and rows added or taken away at the end are spliced in, so the rest keep their heights.
    #[profiling::function]
    fn sync_rows(&mut self) {
        let mut rows: Vec<(Row, u64)> = self
            .rows()
            .into_iter()
            .map(|row| {
                let key = self.row_key(&row);
                (row, key)
            })
            .collect();
        // The last row has less room under it, so it's measured again once it's last no more.
        if let Some((_, key)) = rows.last_mut() {
            *key = key.rotate_left(1) ^ 1;
        }
        let (old, new) = (self.rows.len(), rows.len());
        let same = self.rows.iter().zip(&rows).take_while(|(was, now)| was.1 == now.1).count();
        if old == new {
            for (at, (was, now)) in self.rows.iter().zip(&rows).enumerate().skip(same) {
                if was.1 != now.1 {
                    self.list.remeasure_items(at..at + 1);
                }
            }
        } else {
            self.list.splice(same..old, new - same);
        }
        self.rows = rows;
    }

    #[profiling::function]
    fn render_turns(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.sync_rows();
        list(self.list.clone(), cx.processor(|this, at: usize, _, cx| this.render_row(at, cx)))
            .flex_1()
            .min_h_0()
            .w_full()
            .into_any_element()
    }

    /// One row of the turns, with the room under it that sets it apart from the next.
    #[profiling::function]
    fn render_row(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let last = at + 1 == self.rows.len();
        let shown = match self.rows.get(at).map(|(row, _)| row) {
            Some(Row::Turns(group)) => {
                let turns = &self.turns[group.turns.clone()];
                match group.kind {
                    GroupKind::You => you_turn(&turns[0], self.render_pictures(&turns[0].images, cx)),
                    GroupKind::Agent => answer(&turns[0]),
                    GroupKind::Steps => self.render_steps(turns, cx),
                }
            }
            Some(Row::Folded(first)) => folded_screen(first),
            // The agent's screen, live and in place: it takes keys and clicks once clicked into.
            Some(Row::Screen) => match self.terminal(cx) {
                Some(terminal) => chrome::ringed_panel(chrome::glow_color(shadow::GLOW_NEEDS_YOU))
                    .h(self.screen_px)
                    .flex_none()
                    // The first line's letters sit below its cell's top while the cursor fills its
                    // own, so the foot has one step more: they look one inset from the edges.
                    .p(len(space::SPACE_2))
                    .pb(len(space::SPACE_3))
                    .child(terminal)
                    .into_any_element(),
                None => div().into_any_element(),
            },
            Some(Row::Note) => {
                let words = if self.read {
                    "Nothing said yet. Write to the agent below."
                } else {
                    "Reading the conversation…"
                };
                div().text_scale(text::LABEL).text_color(theme::color(color::INK_FAINT)).child(words).into_any_element()
            }
            None => div().into_any_element(),
        };
        // The last row has no room of its own under it: the gap to the message box is the cards'.
        div().when(!last, |row| row.pb(len(space::SPACE_4))).child(shown).into_any_element()
    }

    /// The window this view is in.
    fn workspace(&self) -> Option<WeakEntity<Workspace>> {
        self.pane
            .as_ref()
            .map(|(_, _, workspace)| workspace.clone())
            .or_else(|| self.there.as_ref().map(|(_, _, workspace)| workspace.clone()))
    }

    /// Whether a run of steps shows each of them: as it was opened or closed here, else as the
    /// setting says.
    fn run_open(&self, turns: &[Turn]) -> bool {
        let first = turns.iter().find(|turn| turn.call.is_some()).map(|turn| turn.id.as_str());
        self.steps_shown.open(first.and_then(|first| self.chosen_runs.get(first).copied()))
    }

    /// A run of steps: one quiet line that sums them up, with a chevron that opens it to every step,
    /// an icon and a line each, and closes it again. While the agent works the line says what it's
    /// doing; it stays as it was opened or closed.
    fn render_steps(&self, turns: &[Turn], cx: &mut Context<Self>) -> AnyElement {
        let first = turns.iter().find(|turn| turn.call.is_some()).map_or_else(String::new, |turn| turn.id.clone());
        let open = self.run_open(turns);
        let summary = steps::summary(turns);
        let line = div()
            .id(gpui_kit::ElementId::Name(format!("steps-{first}").into()))
            .flex()
            .items_center()
            // Chevron to words is 8, as a step's icon to its words.
            .gap(len(space::SPACE_3))
            .min_w_0()
            .cursor_pointer()
            .text_scale(text::META)
            .text_color(theme::color(color::INK_MUTED))
            .hover(|style| style.text_color(theme::color(color::INK)))
            .child(chrome::fold_chevron(open))
            .child(
                // A space's width between the words and what failed, as if one line.
                div()
                    .flex()
                    .min_w_0()
                    .gap(len(space::SPACE_1))
                    .child(div().min_w_0().truncate().child(summary.words))
                    .when(summary.failed > 0, |words| {
                        words.child(
                            div()
                                .flex_none()
                                .text_color(theme::color(color::RED))
                                .child(format!("· {} failed", summary.failed)),
                        )
                    }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                let open = this.steps_shown.open(this.chosen_runs.get(&first).copied());
                this.chosen_runs.insert(first.clone(), !open);
                cx.notify();
            }));
        let mut rows = div().flex().flex_col().gap(len(space::SPACE_1)).child(line);
        if open {
            for turn in turns.iter().filter(|turn| turn.who == "tool") {
                rows = rows.child(self.render_step(turn, cx));
            }
        }
        rows.into_any_element()
    }

    fn render_step(&self, turn: &Turn, cx: &mut Context<Self>) -> AnyElement {
        let call = turn.call.as_ref();
        let status = call.map_or("ok", |call| call.status);
        let tint = match status {
            "running" => color::BLUE,
            "error" => color::RED,
            _ => color::INK_FAINT,
        };
        let expanded = self.expanded.contains(&turn.id);
        let has_more = call
            .is_some_and(|call| !call.diff.is_empty() || call.output.as_ref().is_some_and(|output| !output.is_empty()));
        let mono = |words: String, ink| {
            div()
                .font_family(akyba_design::font::MONO)
                .text_scale(text::META)
                .text_color(theme::color(ink))
                .child(words)
        };
        let id = turn.id.clone();
        let line = div()
            .id(gpui_kit::ElementId::Name(format!("step-{}", turn.id).into()))
            .flex()
            .items_center()
            // Icon to words is 8, in every row.
            .gap(len(space::SPACE_3))
            .min_w_0()
            .when(has_more, |line| {
                line.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                    if !this.expanded.remove(&id) {
                        this.expanded.insert(id.clone());
                    }
                    cx.notify();
                }))
            })
            .child(chrome::icon(shape::step_icon(call.map_or("", |call| call.kind)), icon::SM, theme::color(tint)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    // A long path loses its middle, so the file's name still shows.
                    .when(!expanded, |words| {
                        let words = words.overflow_hidden().whitespace_nowrap();
                        if call.is_some_and(|call| call.path.is_some()) {
                            words.text_ellipsis_middle()
                        } else {
                            words.text_ellipsis()
                        }
                    })
                    .font_family(akyba_design::font::MONO)
                    .text_scale(text::META)
                    .text_color(theme::color(if status == "error" { color::RED } else { color::INK_MUTED }))
                    .child(step_title(turn)),
            )
            .children(call.and_then(|call| Some((call.added?, call.removed?))).map(|(added, removed)| {
                div()
                    .flex()
                    .flex_none()
                    .gap(len(space::SPACE_1))
                    .child(mono(format!("+{added}"), color::TERM_GREEN))
                    .child(mono(format!("−{removed}"), color::TERM_RED))
            }));
        let mut step = div().flex().flex_col().gap(len(space::SPACE_1)).child(line).children(
            self.render_pictures(&turn.images, cx).map(|row| div().pl(px(icon::SM + space::SPACE_3)).child(row)),
        );
        if expanded && let Some(call) = call {
            if !call.diff.is_empty() {
                let mut lines = div().flex().flex_col().py(len(space::SPACE_1)).bg(theme::tone(tone::PRESSED));
                for line in &call.diff {
                    let (ink, mark) = match line.kind {
                        "added" => (color::TERM_GREEN, "+"),
                        "removed" => (color::TERM_RED, "−"),
                        _ => (color::INK_MUTED, " "),
                    };
                    lines =
                        lines.child(div().px(len(space::SPACE_2)).child(mono(format!("{mark} {}", line.text), ink)));
                }
                step = step.child(lines);
            }
            if let Some(output) = call.output.as_ref().filter(|output| !output.is_empty()) {
                step = step.child(
                    div()
                        .p(len(space::SPACE_2))
                        .bg(theme::tone(tone::PRESSED))
                        .child(mono(output.clone(), color::INK_BODY)),
                );
            }
        }
        step.into_any_element()
    }

    /// What the agent asks of you, in an orange ring as a pane that needs you has: its answers in
    /// its words, Yes and No for a permission whose answers couldn't be read, a question answered
    /// in the message box, or a failed turn with Try again. A screen nothing here can read shows in place in the turns.
    fn render_ask(&self, ask: Ask, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (ring, body): (_, AnyElement) = match ask {
            // A screen nothing here can read shows in place in the turns, not here.
            Ask::Nothing | Ask::Terminal => return None,
            Ask::Permission { text, choices } | Ask::Question { text, choices } if !choices.is_empty() => {
                (shadow::GLOW_NEEDS_YOU, self.render_answers(&text, &choices, cx))
            }
            Ask::Permission { text, .. } => {
                let yes = chrome::list_item("answer-yes", false)
                    .px(len(space::SPACE_3))
                    .child("Yes")
                    .on_click(cx.listener(|this, _, window, cx| this.answer(None, true, window, cx)));
                let no = chrome::list_item("answer-no", false)
                    .px(len(space::SPACE_3))
                    .child("No")
                    .on_click(cx.listener(|this, _, window, cx| this.answer(None, false, window, cx)));
                (
                    shadow::GLOW_NEEDS_YOU,
                    div()
                        .flex()
                        .flex_col()
                        .pb(len(space::SPACE_1))
                        .child(chrome::ask_bar(text))
                        .child(yes)
                        .child(no)
                        .into_any_element(),
                )
            }
            Ask::Question { text, .. } => (
                shadow::GLOW_NEEDS_YOU,
                div()
                    .flex()
                    .flex_col()
                    .child(chrome::ask_bar(text))
                    .child(said("Answer in the message box below.").p(len(space::SPACE_3)))
                    .into_any_element(),
            ),
            Ask::Failed(words) => {
                let words = if words.is_empty() { "The turn failed.".to_owned() } else { words };
                let again =
                    chrome::button("try-again", "Try again", true).on_click(cx.listener(|this, _, window, cx| {
                        this.composer.update(cx, |composer, cx| composer.set_value("Try again.", window, cx));
                        this.send(window, cx);
                    }));
                (
                    shadow::GLOW_NEEDS_YOU,
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .child(chrome::ask_bar(words).w_full())
                        .child(div().p(len(space::SPACE_3)).child(again))
                        .into_any_element(),
                )
            }
        };
        // As tall as what it asks, under the conversation. No padding of its own: the question is a
        // bar across it and the answers fill to its edges, their words 8 in like the question's.
        Some(chrome::ringed_panel(chrome::glow_color(ring)).h_auto().flex_none().p_0().child(body).into_any_element())
    }

    /// The question, then one answer a row in the agent's words.
    fn render_answers(&self, text: &str, choices: &[protocol::Choice], cx: &mut Context<Self>) -> AnyElement {
        // Flush, as the sidebar's lists are: the fill alone marks a row.
        let mut rows = div().flex().flex_col();
        for (index, choice) in choices.iter().enumerate() {
            let key = choice.key.clone();
            let saying_no = choice.label.to_lowercase().starts_with("no");
            rows = rows.child(
                // Plain rows, as the sidebar's lists are: the hover fill under the pointer, and the
                // same fill on the one ↑ and ↓ are on. A long answer wraps.
                answer_row(("answer", index as u64), choice.label.clone(), index == self.highlight)
                    .on_click(cx.listener(move |this, _, window, cx| this.answer(Some(&key), !saying_no, window, cx))),
            );
        }
        div()
            .flex()
            .flex_col()
            // 4 under the last answer, inside the card's edge.
            .pb(len(space::SPACE_1))
            .when(!text.is_empty(), |column| column.child(chrome::ask_bar(text.to_owned())))
            .child(rows)
            .into_any_element()
    }

    /// The message box: the files to send above it, the paperclip, the words, and send (faint until
    /// there's something to send), or stop while the agent works.
    fn render_composer(&self, working: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let written = !self.composer.read(cx).value().trim().is_empty() || !self.attached.is_empty();
        // The files to send, each a chip (a picture's own small thumbnail, its name, ×), 4 from the
        // box's edges, as the buttons under them are.
        let attached = (!self.attached.is_empty()).then(|| {
            let mut chips =
                div().flex().flex_wrap().gap(len(space::SPACE_1)).pl(len(space::SPACE_1)).pt(len(space::SPACE_1));
            for (index, path) in self.attached.iter().enumerate() {
                let name = path
                    .file_name()
                    .map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned());
                let thumbnail = is_picture(path)
                    .then(|| gpui_kit::img(path.clone()).size(len(icon::MD)).object_fit(gpui_kit::ObjectFit::Cover));
                chips = chips.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(len(space::SPACE_1))
                        .h(px(akyba_design::size::CHIP))
                        .pl(len(space::SPACE_3))
                        .rounded(theme::corner(radius::RADIUS_SM))
                        .bg(theme::fill_control())
                        .text_scale(text::META)
                        .text_color(theme::color(color::INK))
                        .children(thumbnail)
                        .child(name)
                        .child(
                            div()
                                .id(("unattach", index as u64))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(akyba_design::size::CHIP))
                                .rounded(theme::corner(radius::RADIUS_SM))
                                .cursor_pointer()
                                .hover(|style| style.bg(theme::fill_hover()))
                                .child(chrome::icon("x", icon::XS, theme::color(color::INK_MUTED)))
                                .tooltip(chrome::tip("Take the file off"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if index < this.attached.len() {
                                        this.attached.remove(index);
                                    }
                                    cx.notify();
                                })),
                        ),
                );
            }
            chips
        });
        let action = if working && !written {
            chrome::icon_button("stop", "stop", true)
                .tooltip(chrome::tip("Stop the agent"))
                .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
        } else {
            send_button(written).on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
        };
        let attach = chrome::icon_button("attach", "paperclip", true)
            .tooltip(chrome::tip("Attach files"))
            .on_click(cx.listener(|_, _, window, cx| Self::attach(window, cx)));
        // What came of the last message, over the files to send with the next.
        let mac = self
            .there
            .as_ref()
            .and_then(|(key, _, _)| crate::machines::get(*key, cx))
            .map(|machine| machine.saved.name.clone());
        let showing = self.sent.as_ref().map(|sent| delivery_line(sent.showing, mac.as_deref().unwrap_or("The Mac")));
        let above = (showing.is_some() || attached.is_some())
            .then(|| div().flex().flex_col().children(showing).children(attached).into_any_element());
        // Assistants stand on the status bar, over the foot of the panes along it: the box's words
        // and buttons move in from under them.
        let clear = self
            .box_at
            .get()
            .map_or(0., |at| places::clear_of(at, &crate::assistants::corner::standing_in(window, cx), CLEAR_AT_MOST));
        let (box_at, view) = (self.box_at.clone(), cx.weak_entity());
        let measure = gpui_kit::canvas(
            move |bounds, window, cx| {
                let at = places::Rect::at(
                    [f32::from(bounds.origin.x), f32::from(bounds.origin.y)],
                    [f32::from(bounds.size.width), f32::from(bounds.size.height)],
                );
                if box_at.replace(Some(at)) != Some(at) {
                    // This frame is being drawn: the next one keeps clear of them.
                    let _ = view.update(cx, |_, cx| cx.on_next_frame(window, |_, _, cx| cx.notify()));
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        div()
            .relative()
            .flex_none()
            .child(message_box_clear(above, Some(attach.into_any_element()), &self.composer, action, clear))
            .child(measure)
            .into_any_element()
    }
}

/// One answer in a question card, an agent's or an assistant's: a plain row across the card, as
/// the sidebar's lists are, the hover fill under the pointer and the same fill on the one ↑ and ↓
/// are on (`highlighted`). A long answer wraps.
pub fn answer_row(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<gpui_kit::SharedString>,
    highlighted: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    chrome::list_item(id, false)
        .text_color(theme::color(color::INK))
        .h_auto()
        .min_h(len(chrome::CONTROL_HEIGHT))
        .px(len(space::SPACE_3))
        .py(len(space::SPACE_1))
        .when(highlighted, |row| row.bg(theme::tone(tone::HOVER)).text_color(theme::color(color::INK)))
        .child(label.into())
}

/// What came of a message, above the message box it was written in: the phone's mark and words
/// (`Showing`), the mark coloured for its job and the words ink when something needs reading.
pub fn delivery_line(showing: Showing, mac: &str) -> gpui_kit::Div {
    let (mark, words) = match showing.tone() {
        Tone::Quiet => (color::INK_MUTED, color::INK_MUTED),
        Tone::Blue => (color::BLUE, color::INK_MUTED),
        Tone::Orange => (color::ORANGE, color::INK),
        Tone::Red => (color::RED, color::INK),
    };
    // The mark in the paperclip's column below it, the words where the message's start.
    div()
        .flex()
        .items_start()
        .gap(len(space::SPACE_1))
        .px(len(space::SPACE_1))
        .pt(len(space::SPACE_2))
        .text_scale(text::META)
        .text_color(theme::color(words))
        // As tall as the first line of its words, the mark centred in it, as `chrome::problem`'s.
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .w(len(chrome::CONTROL_HEIGHT))
                .child(div().w_0().child("\u{200b}"))
                .child(chrome::icon(showing.icon(), icon::SM, theme::color(mark))),
        )
        .child(div().min_w_0().px(len(space::SPACE_1)).child(showing.words(mac)))
}

/// A message's id, for telling what's said about it from what's said about another.
fn message_id() -> String {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    format!("{:x}", now.as_nanos())
}

/// The message box's send button: faint until there's something to send.
pub fn send_button(written: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id("send")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(len(chrome::CONTROL_HEIGHT))
        .rounded(theme::corner(radius::RADIUS_SM))
        .when(written, |button| button.cursor_pointer().hover(|style| style.bg(theme::fill_hover())))
        .child(chrome::icon("return", icon::MD, theme::color(if written { color::BLUE } else { color::INK_FAINT })))
        .tooltip(chrome::tip("Send"))
}

/// The message box under a conversation: what goes with the message above it (`above`), then a
/// button before the words (`leading`), the words, and `action` (send, or stop).
pub fn message_box(
    above: Option<AnyElement>,
    leading: Option<AnyElement>,
    composer: &Entity<TextareaState>,
    action: impl IntoElement,
) -> AnyElement {
    message_box_clear(above, leading, composer, action, 0.)
}

/// The most of a message box its words give up to the assistants standing over it.
const CLEAR_AT_MOST: f32 = 0.6;

/// [`message_box`], its words and buttons `clear` points in from its right edge, out from under
/// what stands there.
fn message_box_clear(
    above: Option<AnyElement>,
    leading: Option<AnyElement>,
    composer: &Entity<TextareaState>,
    action: impl IntoElement,
    clear: f32,
) -> AnyElement {
    let row = div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_1))
        .p(len(space::SPACE_1))
        .when(clear > 0., |row| row.pr(px(clear + space::SPACE_1)))
        .children(leading)
        // As tall as the buttons beside it, its line in their middle; more lines grow it.
        .child(
            div().flex_1().min_w_0().flex().items_center().min_h(len(chrome::CONTROL_HEIGHT)).child(
                // The smallest size has no padding of its own: the row's insets place the words.
                Textarea::new(composer)
                    .with_size(gpui_kit::component::Size::XSmall)
                    .appearance(false)
                    .bordered(false)
                    .p_0()
                    .text_scale(text::BODY)
                    .line_height(px(text::BODY.line_height)),
            ),
        )
        .child(action);
    // No padding of the panel's own (it has some only at the top): the row's insets are the same
    // all round, so the words sit in the middle.
    chrome::panel().p_0().h_auto().flex_none().flex().flex_col().children(above).child(row).into_any_element()
}

/// What you wrote, on the pressed tone, to the right, with the pictures you gave under it.
fn you_turn(turn: &Turn, pictures: Option<AnyElement>) -> AnyElement {
    you_said(&turn.text, pictures)
}

/// Words you wrote in a conversation, an agent's or an assistant's: on the pressed tone, to the
/// right, with `pictures` under them.
pub fn you_said(text: &str, pictures: Option<AnyElement>) -> AnyElement {
    div()
        .flex()
        .justify_end()
        .pl(px(space::SPACE_7 * 2.)) // off-scale: the phone's inset for what you said
        .child(
            div()
                // Narrower than its words when they're long, so they wrap to as many lines as they
                // need instead of running past both edges on one.
                .min_w_0()
                .flex()
                .flex_col()
                .gap(len(space::SPACE_2))
                // One inset all round, as the cards have.
                .p(len(space::SPACE_3))
                .bg(theme::tone(tone::PRESSED))
                .text_scale(text::BODY)
                .text_color(theme::color(color::INK))
                .when(!text.is_empty(), |bubble| bubble.child(text.to_owned()))
                .children(pictures),
        )
        .into_any_element()
}

/// The agent's answer, in Markdown, selectable.
fn answer(turn: &Turn) -> AnyElement {
    markdown(format!("answer-{}", turn.id), turn.text.clone())
}

/// An answer in a conversation, an agent's or an assistant's: Markdown, selectable; `id` is unique
/// in the conversation.
pub fn markdown(id: String, text: String) -> AnyElement {
    gpui_kit::component::text::TextView::markdown(gpui_kit::ElementId::Name(id.into()), text)
        .selectable(true)
        // A code block's padding is the same all round; its language sits in the corner, inside it,
        // rather than on a row of its own.
        .style(
            gpui_kit::component::text::TextViewStyle::default()
                .code_block(gpui_kit::StyleRefinement::default().p(len(space::SPACE_3))),
        )
        .code_block_actions(|block, _, _| {
            div().text_scale(text::META).text_color(theme::color(color::INK_FAINT)).children(block.lang())
        })
        .text_scale(text::BODY)
        .text_color(theme::color(color::INK_BODY))
        .into_any_element()
}

/// How tall the agent's screen shows in place: its lines down to the last with something on it, and
/// one for the cursor under it, up to [`SCREEN_HEIGHT`], where it scrolls.
fn screen_height(terminal: &Entity<TerminalView>, lines: usize, cx: &gpui_kit::App) -> gpui_kit::Pixels {
    let Some(line) = terminal.read(cx).line_height() else { return px(SCREEN_HEIGHT) };
    let lines = u16::try_from(lines).unwrap_or(u16::MAX);
    (line * f32::from(lines) + len(space::SPACE_2) + len(space::SPACE_3)).min(px(SCREEN_HEIGHT))
}

/// A step's line as the phone shows it: the tool, then what it worked on, without a colon between.
fn step_title(turn: &Turn) -> String {
    turn.call
        .as_ref()
        .and_then(|call| {
            turn.text.strip_prefix(&format!("{}: ", call.tool)).map(|rest| format!("{} {rest}", call.tool))
        })
        .unwrap_or_else(|| turn.text.clone())
}

/// A screen shown in place before, folded into a step: its first line.
fn folded_screen(first: &str) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        .min_w_0()
        .child(chrome::icon("square-terminal", icon::SM, theme::color(color::INK_FAINT)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(akyba_design::font::MONO)
                .text_scale(text::META)
                .text_color(theme::color(color::INK_MUTED))
                .child(first.to_owned()),
        )
        .into_any_element()
}

fn said(words: &'static str) -> gpui_kit::Div {
    div().text_scale(text::META).text_color(theme::color(color::INK_MUTED)).child(words)
}

/// Made-up turns for onboarding's picture of the mode: a request, two steps, an answer.
pub fn sample_turns() -> Vec<Turn> {
    let step = |id: &str, tool: &str, title: &str, added: Option<usize>, removed: Option<usize>| Turn {
        id: id.to_owned(),
        who: "tool",
        text: title.to_owned(),
        at: None,
        images: Vec::new(),
        call: Some(conversation::Call {
            tool: tool.to_owned(),
            kind: steps::Kind::of(tool).name(),
            server: None,
            title: title.to_owned(),
            path: None,
            command: None,
            added,
            removed,
            status: "ok",
            output: None,
            diff: Vec::new(),
            use_id: None,
        }),
        agent: None,
    };
    let said = |id: &str, who: &'static str, text: &str| Turn {
        id: id.to_owned(),
        who,
        text: text.to_owned(),
        at: None,
        images: Vec::new(),
        call: None,
        agent: None,
    };
    vec![
        said("you", "you", "Fix the failing login test"),
        step("read", "Read", "Read src/login.test.ts", None, None),
        step("edit", "Edit", "Edit src/login.ts", Some(4), Some(2)),
        said("agent", "agent", "Fixed: `login` **trims** the email now."),
    ]
}
