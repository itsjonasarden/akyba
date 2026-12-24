//! A second agent's findings, read out of its answer, the same for every agent: tolerant of JSON in a
//! fence, a bare list, a severity or confidence in other words, a line written as text, and paths
//! given whole. Each gets an id from where it is and what it says, never from which agent found it
//! or its line number, so the same problem at the same code is the same finding on every run, and one
//! that was dismissed stays dismissed.

use std::path::Path;

use serde_json::Value;

use super::model::{Confidence, Finding, FindingState, Severity};
use crate::agents::Agent;

/// The findings in `agent`'s `answer`, their code read from `worktree`, the folder it reviewed, for
/// their ids. Findings without a file or a headline are left out; one found twice is kept once.
///
/// # Errors
/// When the answer isn't findings at all.
pub fn parse(agent: Agent, answer: &str, worktree: &Path) -> Result<Vec<Finding>, String> {
    let value = super::guide::json_in(answer).ok_or_else(|| "The review's answer couldn't be read.".to_owned())?;
    let list = match &value {
        Value::Array(list) => list,
        Value::Object(object) => object
            .get("findings")
            .and_then(Value::as_array)
            .ok_or_else(|| "The review's answer has no findings in it.".to_owned())?,
        _ => return Err("The review's answer couldn't be read.".to_owned()),
    };
    let mut findings: Vec<Finding> = Vec::new();
    for item in list {
        let Some(finding) = one(agent, item, worktree) else { continue };
        if !findings.iter().any(|seen| seen.id == finding.id) {
            findings.push(finding);
        }
    }
    Ok(findings)
}

fn one(agent: Agent, item: &Value, worktree: &Path) -> Option<Finding> {
    let words = |key: &str| item.get(key).and_then(Value::as_str).map(str::trim).unwrap_or_default().to_owned();
    let path = super::guide::relative(&words("path"), worktree);
    let headline = words("headline");
    if path.is_empty() || headline.is_empty() {
        return None;
    }
    let line = match item.get("line") {
        Some(Value::Number(number)) => number.as_u64(),
        Some(Value::String(text)) => text.trim().split(['-', ':', ' ']).next().and_then(|first| first.parse().ok()),
        _ => None,
    }
    .and_then(|line| usize::try_from(line).ok())
    .unwrap_or(0);
    let code = std::fs::read_to_string(worktree.join(&path))
        .ok()
        .and_then(|text| text.lines().nth(line.checked_sub(1)?).map(str::to_owned))
        .unwrap_or_default();
    Some(Finding {
        id: fingerprint(&path, &headline, &code),
        agent,
        line,
        severity: severity(&words("severity")),
        confidence: confidence(&words("confidence")),
        scenario: words("scenario"),
        path,
        headline,
        state: FindingState::Open,
    })
}

/// A severity in the words agents use for one; what can't be told is medium.
fn severity(words: &str) -> Severity {
    let words = words.to_lowercase();
    if ["high", "critical", "blocker", "severe", "major"].iter().any(|word| words.starts_with(word)) {
        Severity::High
    } else if ["low", "minor", "nit", "trivial", "info"].iter().any(|word| words.starts_with(word)) {
        Severity::Low
    } else {
        Severity::Medium
    }
}

/// A confidence in the words agents use for one; only what says it was shown is proven.
fn confidence(words: &str) -> Confidence {
    let words = words.to_lowercase();
    if ["proven", "confirmed", "certain", "verified", "reproduced"].iter().any(|word| words.starts_with(word)) {
        Confidence::Proven
    } else {
        Confidence::WorthChecking
    }
}

/// A finding's id from its file, its headline and the code line it points at, each with case,
/// punctuation and spacing taken out (and the headline's words in order of the alphabet, so a reworded
/// one with the same words is the same). Not from its line number, which moves when lines are added
/// above it, nor from the agent.
#[must_use]
pub fn fingerprint(path: &str, headline: &str, code: &str) -> String {
    use sha2::Digest as _;
    let mut words: Vec<String> =
        headline.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_lowercase).collect();
    words.sort();
    words.dedup();
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let said = format!("{path}\n{}\n{code}", words.join(" "));
    let digest = sha2::Sha256::digest(said.as_bytes());
    format!("finding-{}", hex(&digest[..8]))
}

/// Bytes as lowercase hex.
pub(super) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::ask;

    const CART: &str = "export function average(items: Item[]) {\n  const sum = items.reduce((a, i) => a + i.price, 0);\n  return sum / items.length;\n}\n";

    fn worktree(cart: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("a temp dir");
        std::fs::create_dir_all(dir.path().join("src")).expect("folder");
        std::fs::write(dir.path().join("src/cart.ts"), cart).expect("write");
        std::fs::write(
            dir.path().join("src/orders.ts"),
            "export function order(id: string) {\n  return find(id);\n}\n",
        )
        .expect("write");
        dir
    }

    #[test]
    fn every_agents_review_reads_as_the_same_findings() {
        let dir = worktree(CART);
        let streams = [
            (Agent::Claude, include_str!("../../tests/fixtures/review/claude-findings.jsonl")),
            (Agent::Codex, include_str!("../../tests/fixtures/review/codex-findings.jsonl")),
            (Agent::Antigravity, include_str!("../../tests/fixtures/review/antigravity-findings.jsonl")),
        ];
        let mut ids = Vec::new();
        for (agent, stream) in streams {
            let answer = ask::answer(agent, stream).expect("an answer");
            let findings = parse(agent, &answer, dir.path()).expect("findings");
            let read: Vec<_> = findings
                .iter()
                .map(|finding| {
                    (finding.path.as_str(), finding.line, finding.severity, finding.confidence, finding.agent)
                })
                .collect();
            assert_eq!(
                read,
                [
                    ("src/cart.ts", 3, Severity::High, Confidence::Proven, agent),
                    ("src/orders.ts", 2, Severity::Low, Confidence::WorthChecking, agent)
                ],
                "{}",
                agent.name()
            );
            assert_eq!(findings[0].headline, "An empty cart divides by zero");
            assert!(findings[0].scenario.starts_with("Open /cart with no items"));
            assert!(findings.iter().all(|finding| finding.state == FindingState::Open));
            ids.push(findings.iter().map(|finding| finding.id.clone()).collect::<Vec<_>>());
        }
        // Who found it doesn't change what it is.
        assert!(ids.windows(2).all(|pair| pair[0] == pair[1]), "{ids:?}");
        assert_ne!(ids[0][0], ids[0][1]);
    }

    #[test]
    fn a_finding_keeps_its_id_when_lines_move_above_it() {
        let finding = |cart: &str, line: usize, headline: &str| {
            let dir = worktree(cart);
            let answer = format!(
                r#"{{"findings":[{{"path":"src/cart.ts","line":{line},"severity":"high","confidence":"proven","headline":"{headline}","scenario":"s"}}]}}"#
            );
            parse(Agent::Codex, &answer, dir.path()).expect("findings").remove(0).id
        };
        let first = finding(CART, 3, "An empty cart divides by zero");
        let shifted = format!("// Totals.\n\n{}", CART.replace("  return", "    return"));
        assert_eq!(finding(&shifted, 5, "An empty cart divides by zero"), first, "two lines above, a deeper indent");
        assert_eq!(finding(CART, 3, "an empty cart divides by zero!"), first, "case and punctuation");
        assert_ne!(finding(CART, 3, "The total skips discounts"), first, "another problem on the same line");
        assert_ne!(finding(CART, 2, "An empty cart divides by zero"), first, "the same words at other code");
        assert_eq!(first, fingerprint("src/cart.ts", "An empty cart divides by zero", "return sum / items.length;"));
    }

    #[test]
    fn findings_are_read_from_answers_written_loosely() {
        let dir = worktree(CART);
        let whole = dir.path().join("src/cart.ts");
        let answer = format!(
            "Here is what I found:\n```json\n[{{\"path\":\"{}\",\"line\":\"3-4\",\"severity\":\"Critical\",\"confidence\":\"Confirmed\",\"headline\":\"An empty cart divides by zero\",\"scenario\":\"s\"}},\n{{\"path\":\"./src/orders.ts\",\"line\":2,\"severity\":\"MED\",\"confidence\":\"likely\",\"headline\":\"Order ids aren't checked\",\"scenario\":\"s\"}},\n{{\"path\":\"src/cart.ts\",\"line\":3,\"severity\":\"high\",\"confidence\":\"proven\",\"headline\":\"An empty cart divides by zero\",\"scenario\":\"again\"}},\n{{\"path\":\"src/cart.ts\",\"line\":1,\"severity\":\"low\",\"confidence\":\"proven\",\"headline\":\"\",\"scenario\":\"no headline\"}}]\n```\nThat's all.",
            whole.display()
        );
        let findings = parse(Agent::Claude, &answer, dir.path()).expect("findings");
        let read: Vec<_> = findings
            .iter()
            .map(|finding| (finding.path.as_str(), finding.line, finding.severity, finding.confidence))
            .collect();
        assert_eq!(
            read,
            [
                ("src/cart.ts", 3, Severity::High, Confidence::Proven),
                ("src/orders.ts", 2, Severity::Medium, Confidence::WorthChecking)
            ]
        );
        assert_eq!(parse(Agent::Claude, r#"{"findings": []}"#, dir.path()), Ok(Vec::new()), "an empty review");
        for unreadable in ["", "No problems found.", r#"{"issues": "none"}"#, "```json\n{\"findings\": [\n```"] {
            assert!(parse(Agent::Antigravity, unreadable, dir.path()).is_err(), "{unreadable}");
        }
    }
}
