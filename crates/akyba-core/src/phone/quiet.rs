//! When a notification may go to a phone, beside what happened (`push::alerts`): once per pane
//! until someone has seen the pane, and never while the person is at the Mac.
//!
//! Every pane notifies as its turn ends, so ten agents through an afternoon away would fill the
//! phone's lock screen. One notification per pane says all there is to say until someone looks; a
//! turn for the worse (a finished pane that then asks a permission or a question, or fails) is
//! worth one more. A pane is seen when a phone opens it, follows its conversation, types in it or
//! answers it, or when it shows on the Mac while the person is there.
//!
//! The same rules hold for every agent: they read an alert's kind and pane, never which agent it is.

use std::collections::HashMap;
use std::time::Duration;

use super::push::Alert;

/// How much a notification asks of you: a finished turn can wait; a permission, a question or a
/// failure can't.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgency {
    /// The agent is done: it's your turn.
    Done,
    /// It needs you, or its turn failed.
    Urgent,
}

impl Urgency {
    /// An alert's urgency, by its kind (`needs_you`, `your_turn`, `failed`).
    pub fn of(kind: &str) -> Self {
        if kind == "your_turn" { Self::Done } else { Self::Urgent }
    }
}

/// Whether a pane may notify now: `last` is how urgently it last notified since it was seen
/// (none: it hasn't). Once more only for something more urgent than before.
pub fn may_notify(last: Option<Urgency>, now: Urgency) -> bool {
    last.is_none_or(|last| now > last)
}

/// The panes that have notified since they were last seen, each with how urgently.
#[derive(Debug, Default)]
pub struct Unseen {
    notified: HashMap<String, Urgency>,
}

impl Unseen {
    /// The alerts that may go out now, each kept as notified: what the phones get.
    pub fn pass(&mut self, alerts: Vec<Alert>) -> Vec<Alert> {
        alerts
            .into_iter()
            .filter(|alert| {
                let now = Urgency::of(alert.kind);
                let allowed = may_notify(self.notified.get(&alert.pane).copied(), now);
                if allowed {
                    self.notified.insert(alert.pane.clone(), now);
                }
                allowed
            })
            .collect()
    }

    /// Someone has seen the pane: its next alert goes out again.
    pub fn seen(&mut self, pane: &str) {
        self.notified.remove(pane);
    }

    /// Forgets the panes that have closed.
    pub fn keep_only(&mut self, open: impl Fn(&str) -> bool) {
        self.notified.retain(|pane, _| open(pane));
    }

    /// Whether no pane has notified unseen: nothing a look at the Mac could clear.
    pub fn is_empty(&self) -> bool {
        self.notified.is_empty()
    }
}

/// How long since the person last touched the Mac before the phone hears again, unless Settings
/// says otherwise.
pub const QUIET_AFTER: Duration = Duration::from_mins(5);

/// What the Mac says about the person in front of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Presence {
    /// Since the last key, click or pointer move anywhere on the Mac, in any app.
    pub idle: Duration,
    /// The screen is locked, or this login isn't the one on the screen.
    pub locked: bool,
    /// The display sleeps.
    pub asleep: bool,
}

/// Whether the person is at the Mac, so the phone stays quiet: they touched it within `quiet_after`,
/// and it isn't locked or asleep, which count as away at once. Not knowing (`None`) counts as
/// away: a notification too many beats one missed. A zero `quiet_after` never counts anyone as
/// here, so the phone always hears.
pub fn at_the_mac(presence: Option<Presence>, quiet_after: Duration) -> bool {
    presence.is_some_and(|presence| !presence.locked && !presence.asleep && presence.idle < quiet_after)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alert(pane: &str, kind: &'static str) -> Alert {
        Alert {
            pane: pane.into(),
            kind,
            title: format!("ABC-{pane}"),
            body: String::new(),
            answerable: false,
            sound: None,
        }
    }

    fn panes(alerts: &[Alert]) -> Vec<(&str, &str)> {
        alerts.iter().map(|alert| (alert.pane.as_str(), alert.kind)).collect()
    }

    #[test]
    fn a_pane_notifies_once_until_it_is_seen() {
        let mut unseen = Unseen::default();
        assert_eq!(panes(&unseen.pass(vec![alert("1", "your_turn")])), [("1", "your_turn")], "the first goes out");
        assert!(unseen.pass(vec![alert("1", "your_turn")]).is_empty(), "the next turn's end doesn't");
        assert!(unseen.pass(vec![alert("1", "your_turn")]).is_empty(), "nor the one after");
        unseen.seen("1");
        assert_eq!(panes(&unseen.pass(vec![alert("1", "your_turn")])), [("1", "your_turn")], "seen: it may again");
    }

    #[test]
    fn panes_are_counted_apart() {
        let mut unseen = Unseen::default();
        let sent = unseen.pass(vec![alert("1", "your_turn"), alert("2", "your_turn")]);
        assert_eq!(panes(&sent), [("1", "your_turn"), ("2", "your_turn")]);
        unseen.seen("2");
        let sent = unseen.pass(vec![alert("1", "your_turn"), alert("2", "your_turn")]);
        assert_eq!(panes(&sent), [("2", "your_turn")], "only the pane seen notifies again");
    }

    #[test]
    fn a_finished_pane_may_escalate_once() {
        let mut unseen = Unseen::default();
        unseen.pass(vec![alert("1", "your_turn")]);
        assert_eq!(panes(&unseen.pass(vec![alert("1", "needs_you")])), [("1", "needs_you")], "a permission after");
        assert!(unseen.pass(vec![alert("1", "needs_you")]).is_empty(), "but only once");
        assert!(unseen.pass(vec![alert("1", "failed")]).is_empty(), "a failure is no more urgent");
        assert!(unseen.pass(vec![alert("1", "your_turn")]).is_empty(), "nor is a finished turn");

        let mut unseen = Unseen::default();
        unseen.pass(vec![alert("2", "your_turn")]);
        assert_eq!(panes(&unseen.pass(vec![alert("2", "failed")])), [("2", "failed")], "a failure after a finish");
        assert!(unseen.pass(vec![alert("2", "needs_you")]).is_empty(), "nor a permission after it");
    }

    #[test]
    fn an_urgent_pane_never_steps_down() {
        let mut unseen = Unseen::default();
        unseen.pass(vec![alert("1", "needs_you")]);
        assert!(unseen.pass(vec![alert("1", "your_turn")]).is_empty(), "a finished turn after a permission");
        assert!(unseen.pass(vec![alert("1", "failed")]).is_empty(), "a failure after a permission");
        unseen.seen("1");
        assert_eq!(panes(&unseen.pass(vec![alert("1", "failed")])), [("1", "failed")]);
    }

    #[test]
    fn the_rule_by_itself() {
        assert!(may_notify(None, Urgency::Done));
        assert!(may_notify(None, Urgency::Urgent));
        assert!(may_notify(Some(Urgency::Done), Urgency::Urgent));
        assert!(!may_notify(Some(Urgency::Done), Urgency::Done));
        assert!(!may_notify(Some(Urgency::Urgent), Urgency::Urgent));
        assert!(!may_notify(Some(Urgency::Urgent), Urgency::Done));
        assert_eq!(Urgency::of("your_turn"), Urgency::Done);
        assert_eq!(Urgency::of("needs_you"), Urgency::Urgent);
        assert_eq!(Urgency::of("failed"), Urgency::Urgent);
    }

    #[test]
    fn closed_panes_are_forgotten() {
        let mut unseen = Unseen::default();
        unseen.pass(vec![alert("1", "your_turn"), alert("2", "your_turn")]);
        unseen.keep_only(|pane| pane == "2");
        assert_eq!(panes(&unseen.pass(vec![alert("1", "your_turn")])), [("1", "your_turn")]);
        unseen.seen("1");
        unseen.seen("2");
        assert!(unseen.is_empty());
    }

    fn presence(idle_seconds: u64, locked: bool, asleep: bool) -> Presence {
        Presence { idle: Duration::from_secs(idle_seconds), locked, asleep }
    }

    #[test]
    fn at_the_mac_while_it_was_touched_lately() {
        assert!(at_the_mac(Some(presence(0, false, false)), QUIET_AFTER), "typing now");
        assert!(at_the_mac(Some(presence(299, false, false)), QUIET_AFTER), "a moment under five minutes");
        assert!(!at_the_mac(Some(presence(300, false, false)), QUIET_AFTER), "five minutes untouched: away");
        assert!(!at_the_mac(Some(presence(4 * 3600, false, false)), QUIET_AFTER), "an afternoon away");
        assert!(at_the_mac(Some(presence(600, false, false)), Duration::from_mins(15)), "a longer setting");
    }

    #[test]
    fn locked_or_asleep_is_away_at_once() {
        assert!(!at_the_mac(Some(presence(1, true, false)), QUIET_AFTER), "locked a second ago");
        assert!(!at_the_mac(Some(presence(1, false, true)), QUIET_AFTER), "the display asleep");
    }

    #[test]
    fn not_knowing_or_a_zero_setting_counts_as_away() {
        assert!(!at_the_mac(None, QUIET_AFTER));
        assert!(!at_the_mac(Some(presence(0, false, false)), Duration::ZERO));
    }
}
