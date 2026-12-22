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

/// Reads a telling: its first lines for Akyba (`From:`, `Link:`, `Needs you:`), the message, and a
/// last `Also:` line.
#[must_use]
pub fn read(words: &str) -> Telling {
    let mut telling = Telling::default();
    let mut lines: Vec<&str> = words.trim().lines().collect();
    let mut start = 0;
    while let Some(line) = lines.get(start) {
        if line.trim().is_empty() {
            start += 1;
        } else if let Some(from) = after(line, "From:") {
            from.clone_into(&mut telling.from);
            start += 1;
        } else if let Some(words) = after(line, "Link:") {
            telling.links.extend(link(words));
            start += 1;
        } else if let Some(answer) = after(line, "Needs you:") {
            telling.needs_you = answer.to_ascii_lowercase().starts_with('y');
            start += 1;
        } else {
            break;
        }
    }
    lines.drain(..start);
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    if let Some(also) = lines.last().and_then(|line| after(line, "Also:")) {
        also.clone_into(&mut telling.also);
        lines.pop();
    }
    lines.join("\n").trim().clone_into(&mut telling.text);
    telling
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_telling_says_where_it_came_from_what_waits_and_the_small_things_apart() {
        let words = "From: DM with Sam\nLink: DM with Sam | https://acme.example.com/archives/D1/p100\n\
                     Needs you: yes\n\nSam asks whether the release notes are ready.\n\n\
                     He needs them before Friday. Draft below.\n\nAlso: a thanks from Ana, nothing for you.";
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
        assert_eq!(telling.also, "a thanks from Ana, nothing for you.");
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
        let small = read("From: #launch\nAlso: reactions from Kim and Lee, nothing for you.");
        assert!(small.only_small() && small.text.is_empty());
        assert!(!read("Also: in the middle\nthen more").only_small(), "only a last line is the small things");
    }
}
