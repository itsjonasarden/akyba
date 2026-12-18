//! Agent accounts and their limits: picking and logging in to an account, and the offer to move on when one runs out.

use super::*;

impl Workspace {
    /// Remembers the account `tab`'s session runs on, when it's an added one, so resuming the
    /// session from anywhere runs it there.
    pub(super) fn remember_session_account(&self, tab: TabId, cx: &mut Context<Self>) {
        if let (Some((_, session)), Some(account)) = (self.sessions.get(&tab), self.accounts.get(&tab)) {
            crate::agents::accounts::remember_session(session.clone(), account.clone(), cx);
        }
    }

    /// The agent in `tab` and the account it was started on, when Akyba started it.
    pub fn account_in(&self, tab: TabId) -> Option<(Agent, String)> {
        Some((self.agent_in(tab)?, self.accounts.get(&tab)?.clone()))
    }

    /// The pane in front's agent and account, for the status bar's usage.
    pub fn focused_account(&self) -> Option<(Agent, String)> {
        self.account_in(self.focused_tab()?)
    }

    /// The account the next start of `agent` is on: the one picked in New agent, else its default.
    pub fn next_account(&self, agent: Agent) -> String {
        match &self.next_account {
            Some((picked, account)) if *picked == agent => account.clone(),
            _ => crate::agents::accounts::default_for(agent, &self.settings),
        }
    }

    /// Picks the account the next start of `agent` is on (New agent's account choice); `None`
    /// forgets a pick, so the default is used again.
    pub fn pick_account(&mut self, pick: Option<(Agent, String)>, cx: &mut Context<Self>) {
        self.next_account = pick;
        cx.notify();
    }

    /// Opens a pane that logs `agent` in to an account, its folder in `folder` (none for the main
    /// one): the agent's own login, there to follow, pointed at the folder.
    pub fn log_in_account(
        &mut self,
        agent: Agent,
        id: &str,
        folder: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(login), Some(variable)) =
            (akyba_core::agents::accounts::login_command(agent), akyba_core::agents::accounts::variable(agent))
        else {
            return;
        };
        let project = self.project.clone();
        let Some(tab) = self.spawn_terminal(&project, window, cx) else { return };
        self.place_new(tab);
        let typed = match folder {
            Some(folder) => akyba_core::agents::accounts::with_account(login, variable, folder),
            // `command`, so it isn't taken for an agent started in the pane, on its default account.
            None => format!("command {login}"),
        };
        self.type_into(tab, &typed, cx);
        self.after_layout_change(window, cx);
        let key = (agent, id.to_owned());
        self.logging_in.insert(key.clone(), tab);
        let before = crate::agents::accounts::identity(agent, id, cx);
        Self::watch_login(key, tab, (folder.map(Path::to_path_buf), before), window, cx);
    }

    /// Watches a login in its pane until it lands or the pane closes; on an account that's logged in
    /// already (`before`), until it's somebody else. Landed: Akyba knows the
    /// account's email, closes the pane (it was only there for the login), reads its usage at once
    /// and shows its row in Settings saying so. Closed first: the account is logged out, with Log in
    /// again on its row.
    pub(super) fn watch_login(
        key: (Agent, String),
        tab: TabId,
        (folder, before): (Option<PathBuf>, Option<Identity>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::agents::accounts::{Login, Logins};
        let path = crate::editor::lsp::login_path();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
                let Ok(open) = this
                    .update(cx, |this, _| this.logging_in.get(&key) == Some(&tab) && this.terminals.contains_key(&tab))
                else {
                    return;
                };
                let (agent, folder_now, path_now, before) = (key.0, folder.clone(), path.clone(), before.clone());
                let (found, landed) = cx
                    .background_spawn(async move {
                        let folder = folder_now.as_deref();
                        let found = akyba_core::agents::accounts::logged_in_as(agent, folder, &path_now);
                        let another = before.is_none_or(|before| {
                            crate::agents::accounts::read_identity(agent, folder, &path_now)
                                .is_ok_and(|now| now.is_some_and(|now| !now.same_login(&before)))
                        });
                        let landed = found.is_some() && another;
                        (found, landed)
                    })
                    .await;
                if !landed && open {
                    continue;
                }
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.logging_in.get(&key) == Some(&tab) {
                        this.logging_in.remove(&key);
                    }
                    let login = found
                        .clone()
                        .map_or(Login::LoggedOut, |email| Login::As(Some(email).filter(|email| !email.is_empty())));
                    cx.default_global::<Logins>().0.insert(key.clone(), login);
                    if landed {
                        if this.terminals.contains_key(&tab) {
                            this.close_tab(tab, window, cx);
                        }
                        this.just_logged_in = Some(key.clone());
                        crate::agents::usage::refresh(true, cx);
                        this.open_settings_on(Some(settings_view::Section::Agents), window, cx);
                    }
                    cx.notify();
                });
                if landed {
                    // The row says it for a minute, then shows the email alone.
                    cx.background_executor().timer(std::time::Duration::from_mins(1)).await;
                    let _ = this.update(cx, |this, cx| {
                        if this.just_logged_in.as_ref() == Some(&key) {
                            this.just_logged_in = None;
                            cx.notify();
                        }
                    });
                }
                return;
            }
        })
        .detach();
    }

    /// What a pane says when its agent stopped at its account's limit, and who it offers to carry
    /// on: `None` while it works or when it's put away. The plan's own reading is enough, and so is
    /// what the agent says on its screen. Past 90% of a limit, and again past 95%, it offers the
    /// same before it's reached, between turns and only with somebody to offer. A spike makes one up
    /// for the first pane (`AKYBA_FAKE_LIMIT=Work`, the account that ran out, `agy/Main`, another
    /// agent's, or `Main=90`, how much it used).
    pub fn limit_offer(&self, tab: TabId, cx: &gpui_kit::App) -> Option<LimitOffer> {
        // It goes on by itself, or has: its strip says that.
        if self.speaks_of_move(tab) {
            return None;
        }
        let now = crate::agents::usage::unix_now();
        if self.limit_offers.dismissed.get(&tab).is_some_and(|until| until.is_none_or(|until| until > now)) {
            return None;
        }
        let (agent, account, limits) = if let Some(fake) = self.fake_limit(tab, now) {
            fake
        } else {
            let agent = self.agent_in(tab)?;
            let account =
                self.accounts.get(&tab).cloned().unwrap_or_else(|| akyba_core::agents::accounts::MAIN.to_owned());
            let limits = crate::agents::usage::limits_of(agent, &account, cx).unwrap_or_default();
            (agent, account, limits)
        };
        let state = self.tab_state(tab, cx);
        let screen = self.terminals.get(&tab)?.read(cx).terminal().screen_text();
        // Claude Code's menu for a limit waits for an answer, whatever it last reported: with a
        // background task still counted under it, the pane would read as working.
        let busy = matches!(state, AgentState::Working | AgentState::Shell) && !limits::menu_on_screen(&screen);
        if busy && !self.is_fake_limit(tab) {
            return None;
        }
        let session = self.is_fake_limit(tab) || self.sessions.get(&tab).is_some_and(|(of, _)| *of == agent);
        let standings = crate::agents::limits::standings(&self.settings, cx);
        let from = crate::agents::limits::called(agent, &account, &self.settings);
        let who = |why| limits::who_can(agent, &account, session, &standings, why, now);
        let said = limits::on_screen(&screen).filter(|hit| self.limit_offers.left_behind.get(&tab) != Some(hit));
        let (limit, resets_at, resets) = match (limits::used_up(&limits, now), said) {
            (Some(limit), _) => (limits::words(&limit.label), limit.resets_at, None),
            (None, Some(hit)) => {
                // The plan, read a moment before, may not say so yet; it knows when that limit resets.
                let read = limits.iter().find(|limit| limits::words(&limit.label) == hit.limit);
                (hit.limit, read.and_then(|limit| limit.resets_at).filter(|at| *at > now), hit.resets)
            }
            (None, None) => {
                // A question mid-turn is still the turn: the offer waits for its end.
                if state == AgentState::NeedsYou {
                    return None;
                }
                let whose = crate::agents::limits::whose(agent, &account, cx);
                let (limit, mark) = limits::near(&limits, &whose, crate::agents::usage::put_away(cx)?, now)?;
                let to = Some(who(limits::Why::Near)).filter(|to| !to.is_empty())?;
                return Some(LimitOffer {
                    from,
                    limit: limits::words(&limit.label),
                    used: Some(limits::whole(limit.percent)),
                    near: Some((whose, limit.clone(), mark)),
                    resets: limit.resets_at.and_then(|at| limits::resets_words(at, now)),
                    resets_at: limit.resets_at,
                    to,
                });
            }
        };
        Some(LimitOffer {
            from,
            limit,
            used: None,
            near: None,
            resets: resets_at.and_then(|at| limits::resets_words(at, now)).or(resets),
            resets_at,
            to: who(limits::Why::Reached),
        })
    }

    /// Whether a spike's limit is on this pane: the first alone, as one account runs out while the
    /// others work.
    pub(super) fn is_fake_limit(&self, tab: TabId) -> bool {
        std::env::var_os("AKYBA_FAKE_LIMIT").is_some() && self.terminals.keys().min() == Some(&tab)
    }

    /// A spike's limit: the agent, its account and the plan it ran out of.
    pub(super) fn fake_limit(
        &self,
        tab: TabId,
        now: i64,
    ) -> Option<(Agent, String, Vec<akyba_core::agents::usage::Limit>)> {
        let wanted = std::env::var("AKYBA_FAKE_LIMIT").ok().filter(|_| self.is_fake_limit(tab))?;
        let (wanted, percent) = match wanted.split_once('=') {
            Some((wanted, percent)) => (wanted, percent.parse().ok()?),
            None => (wanted.as_str(), 100.),
        };
        let (agent, name) = match wanted.split_once('/') {
            Some((program, name)) => (Agent::of_program(program)?, name),
            None => (Agent::Claude, wanted),
        };
        let account =
            crate::agents::accounts::of(agent, &self.settings).into_iter().find(|choice| choice.name == name)?.id;
        let limit =
            akyba_core::agents::usage::Limit { label: "Week".to_owned(), percent, resets_at: Some(now + 3 * 86_400) };
        Some((agent, account, vec![limit]))
    }

    /// Puts a pane's limit offer away ("Not now"): one for a limit reached in this pane, until the
    /// limit starts again or the pane's agent does; one for a limit that's near in every pane on
    /// the account, until 95% and then until the limit starts again.
    pub fn put_off_limit(&mut self, tab: TabId, cx: &mut Context<Self>) -> bool {
        if self.put_move_away(tab, cx) {
            return true;
        }
        let Some(offer) = self.limit_offer(tab, cx) else { return false };
        match offer.near {
            Some((whose, limit, mark)) => crate::agents::usage::put_away_at(&whose, &limit, mark, cx),
            None => self.dismiss_limit_offer(tab, offer.resets_at, cx),
        }
        self.limit_offers.choosing = None;
        true
    }

    /// An account's login changed: what its panes' screens still say of a limit was the old login's,
    /// and so was anything put away for it.
    pub fn login_changed(&mut self, agent: Agent, account: &str, cx: &mut Context<Self>) {
        for (tab, view) in &self.terminals {
            let on = self.accounts.get(tab).map_or(akyba_core::agents::accounts::MAIN, String::as_str);
            if self.agent_in(*tab) != Some(agent) || on != account {
                continue;
            }
            self.limit_offers.dismissed.remove(tab);
            self.limit_moves.login_changed(*tab);
            match limits::on_screen(&view.read(cx).terminal().screen_text()) {
                Some(hit) => self.limit_offers.left_behind.insert(*tab, hit),
                None => self.limit_offers.left_behind.remove(tab),
            };
        }
        cx.notify();
    }

    pub(super) fn dismiss_limit_offer(&mut self, tab: TabId, until: Option<i64>, cx: &mut Context<Self>) {
        self.limit_offers.dismissed.insert(tab, until);
        self.limit_offers.choosing = None;
        // Not now, or in another pane: it doesn't go on by itself after that.
        self.limit_is_over(tab, cx);
        cx.notify();
    }

    /// Carries on, in a new pane in the same folder, with what stopped at its limit in `tab`, with
    /// the one of its offer's choices called `id`: on another account of the same agent the same
    /// session when both keep their sessions in one place, else a new one, of that agent or
    /// another, told to carry on from what changed. The pane that stopped stays as it was.
    pub fn continue_on(&mut self, tab: TabId, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offer) = self.limit_offer(tab, cx) else { return };
        let Some(to) = offer.to.iter().find(|choice| choice.id == id).cloned() else { return };
        let Some(cwd) = self.terminals.get(&tab).map(|view| view.read(cx).cwd.clone()) else { return };
        let session = self.sessions.get(&tab).filter(|(of, _)| *of == to.agent).map(|(_, id)| id.clone());
        let command =
            akyba_core::agents::accounts::carry_on(to.agent, session.as_deref(), to.resumes, settings::shell_quote);
        self.dismiss_limit_offer(tab, offer.resets_at, cx);
        self.opening_for = Some((to.agent, Some(to.account.clone())));
        let Some(new) = self.spawn_terminal(&cwd, window, cx) else { return };
        self.place_new(new);
        let how = if to.resumes { "" } else { " A new conversation: it reads this folder's changes first." };
        let why = match offer.used {
            Some(used) => format!("used {used}% of its {}", offer.limit),
            None => format!("hit its {}", offer.limit),
        };
        self.note(new, &format!("Carries on from {}, which {why}.{how}", offer.from), cx);
        self.type_into(new, &command, cx);
        self.after_layout_change(window, cx);
    }

    /// Reads what each tab's session used in the plan's current 5-hour window, off the main thread.
    pub(super) fn refresh_spent(&mut self, cx: &mut Context<Self>) {
        // One read at a time: the next turn's end finds the transcripts read and starts another.
        let Some(mut tallies) = self.tallies.take() else { return };
        let since = crate::agents::usage::window_start(cx);
        let transcripts: Vec<(TabId, PathBuf)> =
            self.transcripts.iter().map(|(tab, path)| (*tab, path.clone())).collect();
        cx.spawn(async move |this, cx| {
            let (spent, tallies) = cx
                .background_spawn(async move {
                    tallies.retain(|tab, _| transcripts.iter().any(|(open, _)| open == tab));
                    let spent = transcripts
                        .into_iter()
                        .map(|(tab, path)| {
                            let tally = tallies.entry(tab).or_default();
                            tally.read_new(&path);
                            tally.forget_before(since);
                            (tab, tally.since(since))
                        })
                        .collect::<HashMap<TabId, Tokens>>();
                    (spent, tallies)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.spent = spent;
                this.tallies = Some(tallies);
                this.write_shares(cx);
            });
        })
        .detach();
    }

    /// The strip over a pane whose agent stopped at its account's limit, or is near it: what ran out and when it
    /// starts again, in words, and one button to carry on (blue for another of the agent's
    /// accounts, a ⌄ beside it when there are several choices), then Not now. With another agent, or
    /// an account that can't resume the session, a second line says it's a new conversation.
    pub(super) fn render_limit_offer(&self, cell: &Cell, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = cell.active;
        let offer = self.limit_offer(tab, cx)?;
        let key = cell.id.key();
        let said = limits::said(&offer.from, &offer.limit, offer.used, offer.resets.as_deref());
        // In a narrow pane the buttons go short before the message wraps much: the strip's width is
        // the one it was drawn at last.
        let wide =
            LIMIT_STRIP_WIDTHS.with_borrow(|widths| widths.get(&key).is_none_or(|width| *width >= LIMIT_STRIP_WIDE));
        let carry_on = offer.to.first().cloned().map(|first| {
            let words = if wide { format!("Continue in {}", first.name) } else { "Continue".to_owned() };
            let tip = if first.resumes {
                format!("Continue in {}", first.name)
            } else {
                format!("Start a new conversation in {}", first.name)
            };
            let id = first.id.clone();
            chrome::button(("limit-continue", key), words, first.same_agent)
                .tooltip(crate::chrome::tip_saying(tip))
                .on_click(cx.listener(move |this, _, window, cx| this.continue_on(tab, &id, window, cx)))
        });
        let anew = offer.to.first().filter(|first| !first.resumes).map(|first| {
            div()
                .text_scale(text::META)
                .text_color(theme::color(color::INK_FAINT))
                .child(format!("{} starts a new conversation and reads this folder's changes.", first.name))
        });
        let more = (offer.to.len() > 1).then(|| {
            div()
                .relative()
                .child(
                    chrome::icon_button(("limit-accounts", key), "chevron-down", true)
                        .tooltip(chrome::tip("Others that can continue"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.limit_offers.choosing =
                                if this.limit_offers.choosing == Some(tab) { None } else { Some(tab) };
                            cx.notify();
                        })),
                )
                .children(self.limit_choices(tab, &offer, cx))
        });
        let put_away = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.put_off_limit(tab, cx);
        });
        let not_now = if wide {
            chrome::quiet_button(("limit-dismiss", key), "Not now").on_click(put_away)
        } else {
            chrome::icon_button(("limit-dismiss", key), "x", true).tooltip(chrome::tip("Not now")).on_click(put_away)
        };
        let measure = gpui_kit::canvas(
            move |bounds, window, _| {
                let width = f32::from(bounds.size.width);
                let was = LIMIT_STRIP_WIDTHS.with_borrow_mut(|widths| widths.insert(key, width));
                if was.is_none_or(|was| (was >= LIMIT_STRIP_WIDE) != (width >= LIMIT_STRIP_WIDE)) {
                    window.refresh();
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        Some(
            limit_strip()
                // Words end with the header's ✕; an icon stands under it, with no inset.
                .when(wide, |strip| strip.pr(len(space::SPACE_1)))
                .child(measure)
                .child(div().flex_1().min_w_0().flex().flex_col().child(said).children(anew))
                .children(carry_on)
                .children(more)
                .child(not_now)
                .into_any_element(),
        )
    }

    /// The strip's ⌄ list, while it's open: who carries on in the same conversation, then who
    /// starts a new one. A spike opens it (`AKYBA_LIMIT_CHOICES=1`).
    pub(super) fn limit_choices(&self, tab: TabId, offer: &LimitOffer, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.limit_offers.choosing != Some(tab) && std::env::var_os("AKYBA_LIMIT_CHOICES").is_none() {
            return None;
        }
        let mut facts = Vec::new();
        for (resumes, heading) in [(true, "Continue in"), (false, "New conversation, from this folder's changes")] {
            let choices: Vec<&CarryOn> = offer.to.iter().filter(|choice| choice.resumes == resumes).collect();
            if choices.is_empty() {
                continue;
            }
            facts.push(menu::Fact::heading(heading));
            for choice in choices {
                let (id, workspace) = (choice.id.clone(), cx.weak_entity());
                let mark = chrome::agent_mark(choice.agent, icon::SM, theme::color(color::INK_MUTED));
                facts.push(menu::Fact::new(mark, choice.name.clone()).act(move |window, cx| {
                    let _ = workspace.update(cx, |this, cx| this.continue_on(tab, &id, window, cx));
                }));
            }
        }
        let workspace = cx.weak_entity();
        let dismiss = move |_: &mut Window, cx: &mut gpui_kit::App| {
            let _ = workspace.update(cx, |this, cx| {
                this.limit_offers.choosing = None;
                cx.notify();
            });
        };
        Some(menu::render("limit-offer-menu", None, facts, Vec::new(), |_, _, _| {}, dismiss, cx).into_any_element())
    }

    /// The pane's ⋯ lines for carrying on past its account's limit, the strip's choices again.
    pub(super) fn limit_facts(&self, cell: CellId, cx: &mut Context<Self>) -> Vec<menu::Fact> {
        let Some(tab) = self.layout.cell(cell).map(|cell| cell.active) else { return Vec::new() };
        let Some(offer) = self.limit_offer(tab, cx) else { return Vec::new() };
        offer
            .to
            .iter()
            .map(|choice| {
                let (id, workspace) = (choice.id.clone(), cx.weak_entity());
                let detail = if choice.resumes {
                    match offer.used {
                        Some(used) => format!("{} has used {used}% of its {}", offer.from, offer.limit),
                        None => format!("{} hit its {}", offer.from, offer.limit),
                    }
                } else {
                    "A new conversation, from this folder's changes".to_owned()
                };
                menu::Fact::new(faint("square-arrow-right"), format!("Continue in {}", choice.name)).detail(detail).act(
                    move |window, cx| {
                        let _ = workspace.update(cx, |this, cx| this.continue_on(tab, &id, window, cx));
                    },
                )
            })
            .collect()
    }
}
