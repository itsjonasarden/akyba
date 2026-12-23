//! Benchmarks of akyba-core's hot paths: what runs on every frame, every keystroke or every
//! line an agent writes, plus the parsing behind git, the transcripts and the assistants. Inputs
//! are made up at realistic sizes (a busy repo, a long session) in the shapes the real tools write.
//! `pnpm bench` runs them; `cargo bench -p akyba-core -- <filter>` runs some.

use std::fmt::Write as _;
use std::hint::black_box;

use akyba_core::agents::{antigravity_sessions, choices, codex_sessions, limits, past_sessions, session_usage, state};
use akyba_core::assistants::telling;
use akyba_core::editor::lsp;
use akyba_core::files::fuzzy;
use akyba_core::git;
use akyba_core::grid::layout::{Direction, Layout, TabId};
use akyba_core::grid::{grid_scroll, titlebar};
use akyba_core::phone::conversation;

fn main() {
    divan::main();
}

// --- What a frame or a keystroke does -------------------------------------------------------

/// Eight panes, as a busy grid has them.
fn grid() -> Layout {
    let mut layout = Layout::default();
    for tab in 0..8 {
        if tab % 4 == 0 {
            layout.add_tab(TabId(tab), None);
            if tab > 0 {
                layout.split_down(TabId(tab), None);
            }
        } else {
            layout.split_right(TabId(tab), None);
        }
    }
    layout
}

#[divan::bench]
fn layout_visible_tabs(bencher: divan::Bencher) {
    let layout = grid();
    bencher.bench(|| black_box(&layout).visible_tabs());
}

#[divan::bench]
fn layout_shape_round_trip(bencher: divan::Bencher) {
    let layout = grid();
    let tabs: Vec<TabId> = layout.tabs().collect();
    bencher.bench(|| Layout::from_shape(&black_box(&layout).shape(), &tabs));
}

#[divan::bench]
fn layout_focus_moves(bencher: divan::Bencher) {
    bencher.with_inputs(grid).bench_local_refs(|layout| {
        for direction in [Direction::Right, Direction::Down, Direction::Left, Direction::Up] {
            layout.focus_direction(direction);
        }
    });
}

#[divan::bench]
fn grid_scroll_spans(bencher: divan::Bencher) {
    let sizes = [1.0, 1.0, 1.5, 1.0, 0.5, 1.0, 1.0, 1.0];
    bencher.bench(|| grid_scroll::spans(black_box(&sizes), 2400.0, 4.0));
}

#[divan::bench]
fn titlebar_tab_widths(bencher: divan::Bencher) {
    let names = ["acme-web", "fix-login-redirect", "ABC-123 orders filter", "akyba-site", "main"];
    bencher.bench(|| names.iter().map(|name| titlebar::tab_width(black_box(name), true)).sum::<f32>());
}

/// An agent's screen, 50 lines of 120 columns, Claude Code's spinner and footer at the bottom.
fn screen() -> Vec<String> {
    let mut lines: Vec<String> =
        (0..40).map(|row| format!("  src/lists/filter.ts:{row}  const sorted = orders.sort(byDate);")).collect();
    lines.extend(
        [
            "",
            "✻ Pondering… (12s · ↑ 1.2k tokens · esc to interrupt)",
            "",
            "╭──────────────────────────────────────────────────────────────╮",
            "│ >                                                              │",
            "╰──────────────────────────────────────────────────────────────╯",
            "  ? for shortcuts                                1 background task",
            "",
            "",
            "",
        ]
        .map(str::to_owned),
    );
    lines
}

#[divan::bench]
fn screen_working(bencher: divan::Bencher) {
    let screen = screen();
    bencher.bench(|| state::working_on_screen(black_box(&screen)));
}

#[divan::bench]
fn screen_choices(bencher: divan::Bencher) {
    let screen = screen();
    bencher.bench(|| choices::choices(black_box(&screen)));
}

#[divan::bench]
fn screen_limit_hit(bencher: divan::Bencher) {
    let screen = screen();
    bencher.bench(|| limits::on_screen(black_box(&screen)));
}

#[divan::bench]
fn codex_title_state(bencher: divan::Bencher) {
    bencher.bench(|| {
        state::from_codex_title(black_box("⠋ fix the login redirect | acme-web"), state::AgentState::Working)
    });
}

/// A repo's files, as Go to file ranks them.
fn paths() -> Vec<String> {
    let folders = ["src/lists", "src/orders", "crates/akyba-core/src", "docs", "tests/fixtures", "web/components"];
    let names = ["filter", "orders", "badge", "login", "redirect", "layout", "session", "status"];
    (0..5_000).map(|n| format!("{}/{}_{n}.ts", folders[n % folders.len()], names[n % names.len()])).collect()
}

#[divan::bench(args = ["o", "ordfil", "src/lists/filter"])]
fn fuzzy_rank_files(bencher: divan::Bencher, query: &str) {
    let paths = paths();
    bencher.bench(|| fuzzy::rank(black_box(query), paths.iter().map(String::as_str), 50));
}

#[divan::bench]
fn completion_rank(bencher: divan::Bencher) {
    let words: Vec<(String, String)> = (0..2_000).map(|n| (format!("getElement{n}ById"), format!("{n:05}"))).collect();
    let candidates: Vec<(&str, &str)> = words.iter().map(|(text, key)| (text.as_str(), key.as_str())).collect();
    bencher.bench(|| lsp::rank(black_box("gEBI"), &candidates, 100));
}

// --- git ------------------------------------------------------------------------------------

/// `git status --porcelain=v1 -z` of a repo with 500 changed files, a few renamed.
fn porcelain() -> Vec<u8> {
    let mut raw = Vec::new();
    for n in 0..500 {
        let (code, rename) = match n % 10 {
            0 => ("??", false),
            1 => ("R ", true),
            2 => ("A ", false),
            3 => (" D", false),
            _ => (" M", false),
        };
        raw.extend_from_slice(format!("{code} src/module_{n}/file_{n}.rs\0").as_bytes());
        if rename {
            raw.extend_from_slice(format!("src/old_{n}.rs\0").as_bytes());
        }
    }
    raw
}

#[divan::bench]
fn git_status_parse(bencher: divan::Bencher) {
    let raw = porcelain();
    bencher.bench(|| git::parse_porcelain(black_box(&raw)));
}

#[divan::bench]
fn git_changes_parse(bencher: divan::Bencher) {
    let raw = porcelain();
    bencher.bench(|| git::parse_changes(black_box(&raw)));
}

/// `git log` in History's format: 500 commits, merges every tenth.
fn log() -> String {
    let mut raw = String::new();
    for n in 0..500 {
        let parents = if n % 10 == 0 && n + 2 < 500 {
            format!("{:040x} {:040x}", n + 1, n + 2)
        } else {
            format!("{:040x}", n + 1)
        };
        let refs = if n == 0 { "HEAD -> main, origin/main" } else { "" };
        let _ = writeln!(
            raw,
            "{n:040x}\u{1f}{parents}\u{1f}{refs}\u{1f}Sam Doe\u{1f}{}\u{1f}fix(app): ABC-{n} the orders page\u{1e}",
            1_766_000_000 - n * 60
        );
    }
    raw
}

#[divan::bench]
fn git_log_parse(bencher: divan::Bencher) {
    let raw = log();
    bencher.bench(|| git::graph::parse(black_box(&raw)));
}

#[divan::bench]
fn git_log_layout(bencher: divan::Bencher) {
    let commits = git::graph::parse(&log());
    bencher.bench(|| git::graph::layout(black_box(&commits)));
}

/// A `git diff` of 40 files, three hunks each.
fn diff() -> String {
    let mut patch = String::new();
    for file in 0..40 {
        let _ = writeln!(
            patch,
            "diff --git a/src/f{file}.ts b/src/f{file}.ts\nindex 1111111..2222222 100644\n--- a/src/f{file}.ts\n+++ b/src/f{file}.ts"
        );
        for hunk in 0..3 {
            let at = hunk * 40 + 1;
            let _ = writeln!(patch, "@@ -{at},7 +{at},8 @@ export function filter() {{");
            for line in 0..3 {
                let _ = writeln!(patch, " const keep{line} = orders.filter(byDate);");
            }
            let _ = writeln!(patch, "-  return sorted;\n+  return sorted.reverse();\n+  // newest first");
            for line in 0..3 {
                let _ = writeln!(patch, " const after{line} = 0;");
            }
        }
    }
    patch
}

#[divan::bench]
fn git_diff_hunks(bencher: divan::Bencher) {
    let patch = diff();
    bencher.bench(|| git::hunks::parse(black_box(&patch)));
}

#[divan::bench]
fn git_worktree_list_parse(bencher: divan::Bencher) {
    let mut raw = String::new();
    for n in 0..30 {
        let _ = write!(raw, "worktree /code/acme-web-{n}\nHEAD {n:040x}\nbranch refs/heads/fix-{n}\n\n");
    }
    bencher.bench(|| git::worktrees::parse_list(black_box(&raw)));
}

// --- Transcripts: Claude Code, Codex, Antigravity ------------------------------------------------

/// A long Claude Code session: 400 turns of a prompt, a tool call, its result and an answer.
fn claude_transcript() -> Vec<String> {
    let mut lines = Vec::new();
    for n in 0..400 {
        lines.push(format!(r#"{{"type":"user","uuid":"u{n}","timestamp":"2026-12-12T10:{:02}:00Z","message":{{"role":"user","content":"Fix the failing filter test {n}"}}}}"#, n % 60));
        lines.push(format!(r#"{{"type":"assistant","uuid":"a{n}","timestamp":"2026-12-12T10:{:02}:02Z","message":{{"model":"claude-opus","usage":{{"input_tokens":1200,"output_tokens":300,"cache_read_input_tokens":40000}},"content":[{{"type":"thinking","thinking":"hmm"}},{{"type":"tool_use","id":"t{n}","name":"Bash","input":{{"command":"pnpm test filter"}}}}]}}}}"#, n % 60));
        lines.push(format!(r#"{{"type":"user","uuid":"r{n}","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"t{n}","content":"{}"}}]}}}}"#, "ok ".repeat(200)));
        lines.push(format!(r#"{{"type":"assistant","uuid":"b{n}","timestamp":"2026-12-12T10:{:02}:20Z","message":{{"model":"claude-opus","content":[{{"type":"text","text":"The test expected the old order; fixed in filter.ts."}}]}}}}"#, n % 60));
    }
    lines
}

/// The same session as a Codex rollout.
fn codex_rollout() -> Vec<String> {
    let mut lines = vec![
        r#"{"timestamp":"2026-12-12T10:00:00Z","type":"session_meta","payload":{"id":"s1","cwd":"/code/acme-web"}}"#
            .to_owned(),
    ];
    for n in 0..400 {
        lines.push(format!(r#"{{"timestamp":"2026-12-12T10:00:02Z","type":"response_item","payload":{{"type":"message","role":"user","content":[{{"type":"input_text","text":"Fix the login redirect {n}"}}]}}}}"#));
        lines.push(format!(r#"{{"timestamp":"2026-12-12T10:00:04Z","type":"response_item","payload":{{"type":"function_call","name":"shell","call_id":"k{n}","arguments":"{{\"command\":[\"bash\",\"-lc\",\"pnpm test login\"]}}"}}}}"#));
        lines.push(format!(r#"{{"timestamp":"2026-12-12T10:00:05Z","type":"response_item","payload":{{"type":"function_call_output","call_id":"k{n}","output":"{{\"output\":\"{}\",\"metadata\":{{\"exit_code\":0}}}}"}}}}"#, "passed ".repeat(100)));
        lines.push(format!(r#"{{"timestamp":"2026-12-12T10:01:00Z","type":"response_item","payload":{{"type":"message","role":"assistant","content":[{{"type":"output_text","text":"Done {n}."}}]}}}}"#));
    }
    lines
}

/// The same session as an Antigravity transcript.
fn antigravity_transcript() -> Vec<String> {
    let mut lines = Vec::new();
    for n in 0..400 {
        let step = n * 3;
        lines.push(format!(r#"{{"step_index":{step},"type":"USER_INPUT","created_at":"2026-12-13T10:47:32Z","content":"<USER_REQUEST>\nList src, then add notes {n}\n</USER_REQUEST>"}}"#));
        lines.push(format!(r#"{{"step_index":{},"type":"PLANNER_RESPONSE","created_at":"2026-12-13T10:47:33Z","model":"gemini-4","tool_calls":[{{"name":"run_command","args":{{"CommandLine":"\"ls src\""}}}}]}}"#, step + 1));
        lines.push(format!(
            r#"{{"step_index":{},"type":"GENERIC","exit_code":0,"content":"Command output:\n{}"}}"#,
            step + 2,
            "orders.ts ".repeat(50)
        ));
    }
    lines
}

#[divan::bench]
fn claude_session_summary(bencher: divan::Bencher) {
    let lines = claude_transcript();
    bencher.bench(|| past_sessions::summarize("s1", black_box(&lines).iter().cloned()));
}

#[divan::bench]
fn claude_conversation(bencher: divan::Bencher) {
    let lines = claude_transcript();
    bencher.bench(|| conversation::claude_with_model(black_box(&lines).iter().cloned()));
}

#[divan::bench]
fn claude_usage(bencher: divan::Bencher) {
    let lines = claude_transcript();
    bencher.bench(|| session_usage::read(black_box(&lines).iter().cloned(), None));
}

#[divan::bench]
fn codex_session_summary(bencher: divan::Bencher) {
    let lines = codex_rollout();
    bencher.bench(|| codex_sessions::summarize(black_box(&lines).iter().cloned(), None));
}

#[divan::bench]
fn codex_conversation(bencher: divan::Bencher) {
    let lines = codex_rollout();
    bencher.bench(|| conversation::codex_with_model(black_box(&lines).iter().cloned()));
}

#[divan::bench]
fn antigravity_session_summary(bencher: divan::Bencher) {
    let lines = antigravity_transcript();
    bencher.bench(|| antigravity_sessions::summarize("s1", black_box(&lines).iter().cloned(), None, None));
}

#[divan::bench]
fn antigravity_conversation(bencher: divan::Bencher) {
    let lines = antigravity_transcript();
    bencher.bench(|| conversation::antigravity(black_box(&lines).iter().cloned()));
}

/// One new line on a growing transcript, as a pane's conversation reads it while the agent works.
#[divan::bench(args = [akyba_core::agents::Agent::Claude, akyba_core::agents::Agent::Codex, akyba_core::agents::Agent::Antigravity])]
fn transcript_append(bencher: divan::Bencher, agent: akyba_core::agents::Agent) {
    let (lines, extra) = match agent {
        akyba_core::agents::Agent::Codex => (codex_rollout(), codex_rollout()[4].clone()),
        akyba_core::agents::Agent::Antigravity => (antigravity_transcript(), antigravity_transcript()[2].clone()),
        akyba_core::agents::Agent::Claude => (claude_transcript(), claude_transcript()[3].clone()),
    };
    let folder = tempfile::tempdir().expect("a temp folder");
    let path = folder.path().join("transcript.jsonl");
    std::fs::write(&path, lines.join("\n") + "\n").expect("written");
    let mut transcript = conversation::TranscriptFile::new(agent);
    transcript.read(&path).expect("read");
    bencher.bench_local(|| {
        let mut file = std::fs::OpenOptions::new().append(true).open(&path).expect("open");
        std::io::Write::write_all(&mut file, format!("{extra}\n").as_bytes()).expect("append");
        transcript.read(&path).expect("read")
    });
}

// --- Assistants -------------------------------------------------------------------------------

#[divan::bench]
fn assistant_telling(bencher: divan::Bencher) {
    let words = "Sam asked whether the release notes are ready, and Alex shared the dashboard.\n\n\
                 They need an answer by Friday.\n\nFrom: DM with Sam\nLink: DM with Sam https://example.com/c/1\n\
                 Needs you: yes\nAlso: a thumbs up from Kim, thanks from Lee";
    bencher.bench(|| telling::read(black_box(words)));
}
