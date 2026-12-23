//! How an assistant tells the person what a job's look found: a few lines for Akyba first (where it came
//! from, a link to each conversation, whether something waits for the person), then the message itself
//! in Markdown, and the small things (a reaction, a thanks) in one last line. Read the same for every
//! agent, since it's all in the turn's words; what's missing is left out, never guessed.

use serde::{Deserialize, Serialize};

/// A conversation's link, by the name it's told by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub name: String,
    pub url: String,
}

/// A telling, read from the turn's words.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Telling {
    /// The conversation, in a few words: "DM with Sam", "two conversations".
    pub from: String,
    pub links: Vec<Link>,
    /// Something waits for the person: a question to them, a request, a deadline.
    pub needs_you: bool,
    /// The message, in Markdown.
    pub text: String,
    /// The small things, in a line: reactions, a thanks.
    pub also: String,
}

impl Telling {
    /// There's nothing but small things: told quietly, without a sound.
    #[must_use]
    pub fn only_small(&self) -> bool {
        self.text.trim().is_empty() && !self.also.is_empty()
    }
}

/// What a small thing says: a reaction, a thanks, an ok.
const SMALL: [&str; 22] = [
    "ok",
    "okay",
    "k",
    "thanks",
    "thank you",
    "thx",
    "ty",
    "yep",
    "yes",
    "yup",
    "sure",
    "nice",
    "great",
    "cool",
    "perfect",
    "done",
    "lol",
    "haha",
    "+1",
    "got it",
    "noted",
    "np",
];

/// The longest a small thing is, in characters.
const SMALL_LONGEST: usize = 24;

/// Who wrote a message and what it says, from one line as chat servers write it ("Ana Ruiz, in your
/// thread about …: yep."): the name before the first comma or colon, the words after the last colon.
fn said(line: &str) -> (Option<&str>, &str) {
    let Some((head, words)) = line.rsplit_once(": ") else { return (None, line.trim()) };
    let name = head.split([',', ':', '(']).next().map(str::trim).filter(|name| !name.is_empty() && name.len() <= 40);
    (name, words.trim())
}

/// Whether `words` are only a small thing: a reaction, or a thanks or an ok, with nothing asked.
fn is_small(words: &str) -> bool {
    let plain = words.trim().trim_end_matches(['.', '!']).trim().to_lowercase();
    if plain.is_empty() || plain.chars().count() > SMALL_LONGEST || plain.contains('?') {
        return false;
    }
    let reaction = plain.contains("reacted")
        || plain.split_whitespace().all(|word| word.len() > 2 && word.starts_with(':') && word.ends_with(':'))
        || plain.chars().all(|letter| !letter.is_alphanumeric() && !letter.is_whitespace() || letter == ' ');
    reaction || SMALL.contains(&plain.as_str())
}

/// Words a look's label or a server's name may carry beside the service's own name: "Slack
/// messages" is Slack.
const NOT_THE_NAME: [&str; 12] = [
    "messages",
    "message",
    "mail",
    "inbox",
    "notifications",
    "mentions",
    "dms",
    "direct",
    "channels",
    "threads",
    "updates",
    "search",
];

/// The service a telling came from, as people call it: its look's label without words such as
/// "messages" ("Slack", not "Slack messages").
#[must_use]
pub fn service_name(label: &str) -> String {
    let name = label.trim();
    let kept: Vec<&str> =
        name.split_whitespace().filter(|word| !NOT_THE_NAME.contains(&word.to_lowercase().as_str())).collect();
    if kept.is_empty() { name.to_owned() } else { kept.join(" ") }
}

/// When everything a look found is small things, the telling, written without a model: its `Also:`
/// line, with who they came from when that can be read. `None` when anything may need words: a
/// longer message, a question, or a block only a model can read what's new in.
#[must_use]
#[profiling::function]
pub fn only_small_things(texts: &[(&str, &str)]) -> Option<Telling> {
    let mut names: Vec<&str> = Vec::new();
    for (text, before) in texts {
        if !before.is_empty() {
            return None;
        }
        let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
        if lines.is_empty() || lines.len() > 2 {
            return None;
        }
        let (name, words) = said(lines.last().expect("a line"));
        if !is_small(words) {
            return None;
        }
        if let Some(name) = name.filter(|name| !names.contains(name)) {
            names.push(name);
        }
    }
    if texts.is_empty() {
        return None;
    }
    let from = match names.as_slice() {
        [] => String::new(),
        [one] => format!(" from {one}"),
        [rest @ .., last] => format!(" from {} and {last}", rest.join(", ")),
    };
    Some(Telling { also: format!("Also: short replies{from}."), ..Telling::default() })
}

/// The words a line starts with, any case, or `None`.
fn after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let line = line.trim().trim_start_matches(['*', '_']);
    let head = line.get(..key.len())?;
    head.eq_ignore_ascii_case(key).then(|| line[key.len()..].trim_start_matches(['*', '_']).trim())
}

/// A link line: "Sam | https://…", or the address alone. Only a web address is kept.
fn link(words: &str) -> Option<Link> {
    let (name, url) = match words.rsplit_once('|') {
        Some((name, url)) => (name.trim(), url.trim()),
        None => ("", words.trim()),
    };
    let url = url.trim_matches(['<', '>']);
    let web = url.starts_with("https://") && !url.contains(char::is_whitespace);
    web.then(|| Link { name: name.to_owned(), url: url.to_owned() })
}

/// Takes in one of the lines for Akyba, or says it's none.
fn for_akyba(line: &str, telling: &mut Telling, links: &mut Vec<Link>) -> bool {
    if let Some(from) = after(line, "From:") {
        from.clone_into(&mut telling.from);
    } else if let Some(words) = after(line, "Link:") {
        links.extend(link(words));
    } else if let Some(answer) = after(line, "Needs you:") {
        telling.needs_you = answer.to_ascii_lowercase().starts_with('y');
    } else if let Some(also) = after(line, "Also:") {
        also.clone_into(&mut telling.also);
    } else {
        return false;
    }
    true
}

/// Reads a telling: the message, then its lines for Akyba (`Also:`, `From:`, `Link:`, `Needs you:`), in
/// any order. Lines before the message are read too, as a telling wrote them before its prose came first.
#[must_use]
#[profiling::function]
pub fn read(words: &str) -> Telling {
    let mut telling = Telling::default();
    let mut lines: Vec<&str> = words.trim().lines().collect();
    let mut found = Vec::new();
    let mut start = 0;
    while let Some(line) = lines.get(start) {
        let akybas = !line.trim_start().starts_with("Also:") && for_akyba(line, &mut telling, &mut found);
        if line.trim().is_empty() || akybas {
            start += 1;
        } else {
            break;
        }
    }
    lines.drain(..start);
    // From the end: written last, they come in backwards.
    let mut last = Vec::new();
    while let Some(line) = lines.last() {
        if line.trim().is_empty() || for_akyba(line, &mut telling, &mut last) {
            lines.pop();
        } else {
            break;
        }
    }
    last.reverse();
    found.extend(last);
    telling.links = found;
    lines.join("\n").trim().clone_into(&mut telling.text);
    telling
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_things_alone_are_told_without_a_model_and_anything_more_isnt() {
        let small = [
            ("Ana Ruiz, in your thread about the acme-web launch (3 replies): yep.", ""),
            ("Lee Park, in #acme-web: :tada: :+1:", ""),
            ("Ana Ruiz: thanks!", ""),
        ];
        let told = only_small_things(&small).expect("only small things");
        assert_eq!(told.also, "Also: short replies from Ana Ruiz and Lee Park.");
        assert!(told.only_small() || told.text.is_empty());
        for more in [
            ("Ana Ruiz: ok?", ""),
            ("Ana Ruiz: are the launch notes ready for tomorrow", ""),
            ("Ana Ruiz: ok", "what the block said before"),
        ] {
            assert_eq!(only_small_things(&[small[0], more]), None, "{more:?}");
        }
        assert_eq!(only_small_things(&[]), None);
        assert_eq!(only_small_things(&[("👍", "")]).map(|told| told.also), Some("Also: short replies.".into()));
    }

    #[test]
    fn a_telling_says_where_it_came_from_what_waits_and_the_small_things_apart() {
        let words = "From: DM with Sam\nLink: DM with Sam | https://acme.example.com/archives/D1/p100\n\
                     Needs you: yes\n\nSam asks whether the release notes are ready.\n\n\
                     He needs them before Friday. Draft below.\n\nAlso: a thanks from Ana.";
        let telling = read(words);
        assert_eq!(telling.from, "DM with Sam");
        assert_eq!(
            telling.links,
            [Link { name: "DM with Sam".into(), url: "https://acme.example.com/archives/D1/p100".into() }]
        );
        assert!(telling.needs_you && !telling.only_small());
        assert_eq!(
            telling.text,
            "Sam asks whether the release notes are ready.\n\nHe needs them before Friday. Draft below."
        );
        assert_eq!(telling.also, "a thanks from Ana.");
    }

    #[test]
    fn what_isnt_there_is_left_out_and_only_web_links_are_kept() {
        let plain = read("Ana moved the review to Thursday.");
        assert_eq!(plain, Telling { text: "Ana moved the review to Thursday.".into(), ..Telling::default() });
        let telling = read(
            "**From:** #launch\nlink: javascript:alert(1)\nLink: https://acme.example.com/c/2\nNEEDS YOU: no\n- one\n- two",
        );
        assert_eq!((telling.from.as_str(), telling.needs_you), ("#launch", false));
        assert_eq!(telling.links, [Link { name: String::new(), url: "https://acme.example.com/c/2".into() }]);
        assert_eq!(telling.text, "- one\n- two");
        let small = read("From: #launch\nAlso: reactions from Kim and Lee.");
        assert!(small.only_small() && small.text.is_empty());
        assert!(!read("Also: in the middle\nthen more").only_small(), "only a last line is the small things");
    }

    #[test]
    fn a_telling_written_prose_first_has_its_lines_for_akyba_after_it() {
        let words = "Sam wants to know if the deploy can move to 4.\n\nAna needs ABC-123 reviewed today. Draft below.\n\n\
                     Also: a thanks from Lee.\nFrom: DM with Sam, DM with Ana\n\
                     Link: DM with Sam | https://acme.example.com/d/1\nLink: DM with Ana | https://acme.example.com/d/2\n\
                     Needs you: yes";
        let telling = read(words);
        assert_eq!(
            telling.text,
            "Sam wants to know if the deploy can move to 4.\n\nAna needs ABC-123 reviewed today. Draft below."
        );
        assert_eq!(
            (telling.from.as_str(), telling.needs_you, telling.also.as_str()),
            ("DM with Sam, DM with Ana", true, "a thanks from Lee.")
        );
        let names: Vec<&str> = telling.links.iter().map(|link| link.name.as_str()).collect();
        assert_eq!(names, ["DM with Sam", "DM with Ana"], "in the order they were written");
        // Written the old way, its lines first, it reads the same.
        let before = read("From: #launch\nNeeds you: no\n\nLee says the banner is live.");
        assert_eq!((before.from.as_str(), before.text.as_str()), ("#launch", "Lee says the banner is live."));
    }

    #[test]
    fn a_tellings_source_is_the_services_plain_name() {
        assert_eq!(service_name("Slack messages"), "Slack");
        assert_eq!(service_name(" Acme Mail "), "Acme");
        assert_eq!(service_name("Desk"), "Desk");
        assert_eq!(service_name("Messages"), "Messages", "a name that's only such words stays");
    }
}
