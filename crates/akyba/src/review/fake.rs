//! The made-up review a spike shows (`AKYBA_FAKE_REVIEW=1`): acme-web's branch that sends people back
//! to the page they asked for after signing in, with its turns, chapters, a moved file, tests and a
//! lock file, findings from a second agent and comments from GitHub and from you. Each scope and turn
//! gets the part of it that scope would show, so the page can be pictured in every state.

use std::fmt::Write as _;

use akyba_core::agents::Agent;
use akyba_core::git::pull_request::ChecksState;
use akyba_core::review::{
    Anchor, AskState, Author, Chapter, Comment, Commit, Confidence, Delivery, Finding, FindingState, Guide, PathStep,
    Scope, Severity, Shown, Turn,
};

use super::source::{Loaded, MergeMethod, Moved, PullRequestFacts};

/// The turn after which you last marked the review looked at.
const LAST_LOOKED: u32 = 2;
/// The author's last turn.
const LAST_TURN: u32 = 4;

/// One change of a made-up file: where it starts on each side, the function git names above it,
/// the turn that made it, whether it's still uncommitted, and its lines as a patch writes them.
/// `~9` stands for nine unchanged lines; `@moved <path>` to `@end` marks lines that moved here unchanged.
struct Hunk {
    old: usize,
    new: usize,
    context: &'static str,
    turn: u32,
    uncommitted: bool,
    rows: &'static [&'static str],
}

struct File {
    path: &'static str,
    /// Where a moved file was before.
    from: Option<&'static str>,
    added: bool,
    /// The lines unchanged lines are taken from.
    fill: &'static [&'static str],
    hunks: &'static [Hunk],
}

const TS: &[&str] = &[
    "",
    "// Pages anyone may open, signed in or not.",
    "const OPEN = ['/', '/login', '/help'];",
    "",
    "function isOpen(path: string) {",
    "  return OPEN.some((p) => path === p || path.startsWith(p + '/'));",
    "}",
    "",
    "type Next = string | undefined;",
    "",
    "// The session cookie lives a week; sign-in renews it.",
    "const WEEK = 60 * 60 * 24 * 7;",
];
const TSX: &[&str] = &[
    "      <Logo size=\"small\" />",
    "      <h1>Sign in</h1>",
    "      <p className=\"hint\">Use the email you shop with.</p>",
    "      {error && <FormError error={error} />}",
    "    <main className=\"login\">",
    "      <Divider />",
    "      <ForgotPasswordLink />",
];

const FILES: &[File] = &[
    File {
        path: "src/routes/login.tsx",
        from: None,
        added: false,
        fill: TSX,
        hunks: &[
            Hunk {
                old: 1,
                new: 1,
                context: "",
                turn: 1,
                uncommitted: false,
                rows: &[
                    "-import { useRouter } from 'next/navigation';",
                    "+import { useRouter, useSearchParams } from 'next/navigation';",
                    "-import { signIn } from '@/session';",
                    "+import { signIn } from '@/auth/session';",
                    "+import { afterSignIn } from '@/auth/redirect';",
                    " import { SignInForm } from '@/components/sign-in-form';",
                ],
            },
            Hunk {
                old: 11,
                new: 12,
                context: "export default function LoginPage() {",
                turn: 1,
                uncommitted: false,
                rows: &[
                    "   const router = useRouter();",
                    "-  const onSubmit = async (form: SignInForm) => {",
                    "-    await signIn(form);",
                    "-    router.push('/');",
                    "+  const params = useSearchParams();",
                    "+  const next = params.get('next');",
                    "+",
                    "+  const onSubmit = async (form: SignInForm) => {",
                    "+    const user = await signIn(form);",
                    "+    router.push(await afterSignIn(user, next ?? undefined));",
                    "   };",
                    "~9",
                    "   return (",
                    "     <SignInForm",
                    "       onSubmit={onSubmit}",
                    "+      hint={next ? 'Sign in to continue' : undefined}",
                    "     />",
                ],
            },
        ],
    },
    File {
        path: "src/middleware.ts",
        from: None,
        added: false,
        fill: TS,
        hunks: &[
            Hunk {
                old: 8,
                new: 8,
                context: "export function middleware(req: NextRequest) {",
                turn: 1,
                uncommitted: false,
                rows: &[
                    "   const session = req.cookies.get(SESSION_COOKIE);",
                    "   if (!session) {",
                    "-    return NextResponse.redirect(new URL('/login', req.url));",
                    "+    const login = new URL('/login', req.url);",
                    "+    login.searchParams.set('next', req.nextUrl.pathname + req.nextUrl.search);",
                    "+    return NextResponse.redirect(login);",
                    "   }",
                    "   return NextResponse.next();",
                ],
            },
            Hunk {
                old: 21,
                new: 23,
                context: "export const config = {",
                turn: 4,
                uncommitted: true,
                rows: &[
                    "-  matcher: ['/account/:path*', '/orders/:path*'],",
                    "+  matcher: ['/account/:path*', '/orders/:path*', '/checkout/:path*'],",
                    " };",
                ],
            },
        ],
    },
    File {
        path: "src/auth/safe-url.ts",
        from: None,
        added: true,
        fill: TS,
        hunks: &[Hunk {
            old: 0,
            new: 1,
            context: "",
            turn: 3,
            uncommitted: false,
            rows: &[
                "+// Where sign-in may send you back to: a page on this site, never another one.",
                "+const FALLBACK = '/';",
                "+",
                "+export function safeNext(next: string | undefined): string {",
                "+  if (!next) return FALLBACK;",
                "+  if (!next.startsWith('/')) return FALLBACK;",
                "+  if (next.startsWith('/login')) return FALLBACK;",
                "+  return next;",
                "+}",
            ],
        }],
    },
    File {
        path: "src/auth/redirect.ts",
        from: None,
        added: false,
        fill: TS,
        hunks: &[
            Hunk {
                old: 1,
                new: 1,
                context: "",
                turn: 3,
                uncommitted: false,
                rows: &[
                    " import type { User } from './types';",
                    "+import { safeNext } from './safe-url';",
                    "+import { audit } from '@/audit';",
                ],
            },
            Hunk {
                old: 32,
                new: 34,
                context: "export async function afterSignIn(user: User, next?: string) {",
                turn: 3,
                uncommitted: false,
                rows: &[
                    "   if (user.mustChangePassword) {",
                    "     return '/account/password';",
                    "   }",
                    "+  if (user.needsSecondFactor) {",
                    "+    return '/login/verify';",
                    "+  }",
                    "-  return '/';",
                    "+  const target = safeNext(next);",
                    "+  if (target !== next) {",
                    "+    audit('redirect.rejected', { user: user.id });",
                    "+  }",
                    "+  return target;",
                    " }",
                ],
            },
        ],
    },
    File {
        path: "src/auth/session.ts",
        from: Some("src/session.ts"),
        added: false,
        fill: TS,
        hunks: &[Hunk {
            old: 1,
            new: 1,
            context: "",
            turn: 2,
            uncommitted: false,
            rows: &[
                "+// Sessions: the cookie that keeps you signed in, kept with the rest of sign-in.",
                "@moved src/session.ts",
                ">import { cookies } from 'next/headers';",
                ">import { db } from '@/db';",
                ">",
                ">export const SESSION_COOKIE = 'acme_session';",
                ">",
                ">export async function signIn(form: SignInForm) {",
                ">  const user = await db.users.verify(form.email, form.password);",
                ">  if (!user) throw new SignInError('wrong-password');",
                ">  const session = await db.sessions.create(user.id);",
                "@end",
                "-  cookies().set(SESSION_COOKIE, session.id);",
                "+  cookies().set(SESSION_COOKIE, session.id, { httpOnly: true, sameSite: 'lax' });",
                "   return user;",
                " }",
            ],
        }],
    },
    File {
        path: "src/auth/safe-url.test.ts",
        from: None,
        added: true,
        fill: TS,
        hunks: &[Hunk {
            old: 0,
            new: 1,
            context: "",
            turn: 3,
            uncommitted: false,
            rows: &[
                "+import { safeNext } from './safe-url';",
                "+",
                "+describe('safeNext', () => {",
                "+  it('keeps a page on this site', () => {",
                "+    expect(safeNext('/orders/18')).toBe('/orders/18');",
                "+  });",
                "+  it('turns away another site', () => {",
                "+    expect(safeNext('https://evil.example')).toBe('/');",
                "+  });",
                "+});",
            ],
        }],
    },
    File {
        path: "src/auth/redirect.test.ts",
        from: None,
        added: true,
        fill: TS,
        hunks: &[Hunk {
            old: 0,
            new: 1,
            context: "",
            turn: 4,
            uncommitted: true,
            rows: &[
                "+import { afterSignIn } from './redirect';",
                "+",
                "+describe('afterSignIn', () => {",
                "+  it('goes back to the page you asked for', async () => {",
                "+    expect(await afterSignIn(user, '/orders')).toBe('/orders');",
                "+  });",
                "+});",
            ],
        }],
    },
    File {
        path: "pnpm-lock.yaml",
        from: None,
        added: false,
        fill: &[""],
        hunks: &[Hunk {
            old: 412,
            new: 412,
            context: "",
            turn: 4,
            uncommitted: true,
            rows: &[
                "   /vitest@2.1.4:",
                "-    resolution: {integrity: sha512-3d1b…}",
                "+    resolution: {integrity: sha512-9fa0…}",
                "     dev: true",
            ],
        }],
    },
];

/// Whether a change shows in `shown`, as the mockup's scopes pick them.
fn in_shown(hunk: &Hunk, shown: &Shown) -> bool {
    match shown {
        Shown::Turn(number) => hunk.turn == *number,
        Shown::Scope(Scope::WholeBranch) | Shown::Commit(_) => true,
        Shown::Scope(Scope::LastTurn) => hunk.turn == LAST_TURN,
        Shown::Scope(Scope::SinceLastLooked) => hunk.turn > LAST_LOOKED,
        Shown::Scope(Scope::Uncommitted) => hunk.uncommitted,
    }
}

/// The patch `git diff` would write for the changes `shown`, and the blocks that moved in it.
fn patch(shown: &Shown) -> (String, Vec<Moved>) {
    let mut out = String::new();
    let mut moves = Vec::new();
    for file in FILES {
        out.push_str(&section(file, shown, false, &mut moves));
    }
    if big() && matches!(shown, Shown::Scope(Scope::WholeBranch)) {
        out.push_str(&big_patch());
        out.push_str(&big_branch());
    }
    (out, moves)
}

/// Whether the spike adds a big branch to the review (`AKYBA_REVIEW_BIG=1`).
fn big() -> bool {
    std::env::var_os("AKYBA_REVIEW_BIG").is_some()
}

/// The files the big branch has, with very long paths.
const BIG_ADAPTER: &str =
    "src/features/checkout/payment-providers/international/adapters/regional-settlement-queue-adapter.ts";
const BIG_FLAGS: &str = "config/environments/production/feature-flags-for-international-checkout.json";
const BIG_RETRY: &str = "src/features/checkout/payment-providers/international/retry/settlement-retry-policy.ts";

/// A big branch on top of the made-up one, for a spike (`AKYBA_REVIEW_BIG=1`): a rewrite of
/// thousands of lines under a very long path, a JSON file whose keys sit on the tints, and dozens
/// of generated files, so long names and four-digit counts can be pictured.
fn big_patch() -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "diff --git a/{BIG_ADAPTER} b/{BIG_ADAPTER}\n--- a/{BIG_ADAPTER}\n+++ b/{BIG_ADAPTER}\n@@ -10,5678 +10,1234 @@ export class SettlementQueueAdapter {{"
    );
    for at in 0..5678 {
        let _ = writeln!(out, "-    settle_{at}: legacySettle(region, {at}),");
    }
    for at in 0..1234 {
        let _ = writeln!(out, "+    settle{at}: queue.settle(region, {{ attempt: {at} }}),");
    }
    let _ =
        writeln!(out, "diff --git a/{BIG_FLAGS} b/{BIG_FLAGS}\n--- a/{BIG_FLAGS}\n+++ b/{BIG_FLAGS}\n@@ -1,5 +1,6 @@");
    for row in [
        " {",
        "-  \"internationalCheckout\": false,",
        "+  \"internationalCheckout\": true,",
        "+  \"settlementQueue\": \"regional\",",
        "   \"retryLimit\": 3,",
        "-  \"currencies\": [\"USD\", \"EUR\"]",
        "+  \"currencies\": [\"USD\", \"EUR\", \"GBP\"]",
        " }",
    ] {
        let _ = writeln!(out, "{row}");
    }
    let _ = writeln!(
        out,
        "diff --git a/{BIG_RETRY} b/{BIG_RETRY}\nnew file mode 100644\n--- /dev/null\n+++ b/{BIG_RETRY}\n@@ -0,0 +1,4 @@"
    );
    let _ = writeln!(
        out,
        "+// Retries a settlement a few times before it gives up.\n+export function settlementRetryPolicy(attempt: number) {{\n+  return {{ retry: attempt < 3, wait: 250 * 2 ** attempt }};\n+}}"
    );
    for number in 1..=54 {
        let path = schema_path(number);
        let _ = writeln!(
            out,
            "diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,2 @@\n+// Generated from the settlement schema.\n+export type Settlement{number} = {{ id: string }};"
        );
    }
    out
}

/// What `AKYBA_REVIEW_BIG=1` adds to the whole branch: a generated client of 178 files deep in long
/// folders, thousands of lines in all, the way a large branch reads.
fn big_branch() -> String {
    let mut out = String::new();
    for at in 0..178 {
        let path = step_path(at);
        let lines = 60 + at % 90;
        let _ = writeln!(out, "diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}");
        let _ = writeln!(out, "@@ -0,0 +1,{lines} @@");
        for line in 0..lines {
            let _ = writeln!(out, "+export const paymentStep{at}Field{line} = 'field-{line}';");
        }
    }
    out
}

/// The made-up branch's commits, for `AKYBA_REVIEW_TURNS=none`: work done outside Akyba's panes,
/// the first two there when you last looked.
fn commits() -> Vec<Commit> {
    let commit = |hash: &str, subject: &str, time, files, added, removed, seen| Commit {
        hash: hash.to_owned(),
        subject: subject.to_owned(),
        time,
        files,
        added,
        removed,
        seen,
    };
    let yesterday = at(16, 20) - 24 * 60 * 60;
    vec![
        commit("3f9c2a1e8b7d", "Remember the page asked for when sending people to sign in", yesterday, 2, 8, 2, true),
        commit("a71be09d44c2", "Move the session helpers under src/auth", yesterday + 1500, 1, 2, 1, true),
        commit(
            "c02d5f6e9a13",
            "Generate the payment provider client from the new schema, with every step's handler and its types",
            at(10, 37),
            178,
            18_421,
            1_204,
            false,
        ),
        commit("e5a8d1c3b9f0", "Only send people back to pages on this site", at(10, 44), 3, 31, 2, false),
        commit("9b4e7f2c6d18", "Protect checkout too, and test the redirect", at(10, 51), 3, 9, 2, false),
    ]
}

/// The made-up file at `path` as `shown` has it, whole: the unchanged lines between its changes
/// written out, as `git diff` with a large context would.
pub fn expanded(shown: &Shown, path: &str) -> Option<String> {
    let file = FILES.iter().find(|file| file.path == path)?;
    Some(section(file, shown, true, &mut Vec::new()))
}

/// One file's part of the patch: its header and the changes `shown`, with every unchanged line
/// before each change when `whole`.
fn section(file: &File, shown: &Shown, whole: bool, moves: &mut Vec<Moved>) -> String {
    let mut out = String::new();
    {
        let hunks: Vec<&Hunk> = file.hunks.iter().filter(|hunk| in_shown(hunk, shown)).collect();
        if hunks.is_empty() {
            return out;
        }
        let from = file.from.unwrap_or(file.path);
        let _ = writeln!(out, "diff --git a/{from} b/{}", file.path);
        if file.added {
            let _ = writeln!(out, "new file mode 100644\n--- /dev/null\n+++ b/{}", file.path);
        } else if let Some(from) = file.from {
            let _ = writeln!(
                out,
                "similarity index 88%\nrename from {from}\nrename to {}\n--- a/{from}\n+++ b/{}",
                file.path, file.path
            );
        } else {
            let _ = writeln!(out, "--- a/{0}\n+++ b/{0}", file.path);
        }
        // Where the last change ended on each side, one-based, for the lines between changes.
        let (mut old_end, mut new_end) = (1, 1);
        for hunk in hunks {
            let mut body = Vec::new();
            let (mut old, mut new) = (0, 0);
            let (mut old_start, mut new_start) = (hunk.old, hunk.new);
            if whole && hunk.old > old_end {
                let gap = hunk.old - old_end;
                for at in 0..gap {
                    body.push(format!(" {}", file.fill[(old_end + at) % file.fill.len()]));
                }
                (old, new) = (gap, gap);
                (old_start, new_start) = (old_end, new_end);
            }
            let mut moving: Option<Moved> = None;
            for row in hunk.rows {
                if let Some(path) = row.strip_prefix("@moved ") {
                    moving = Some(Moved {
                        from: path.to_owned(),
                        to: file.path.to_owned(),
                        to_start: new_start + new,
                        lines: 0,
                    });
                } else if *row == "@end" {
                    moves.extend(moving.take());
                } else if let Some(count) = row.strip_prefix('~').and_then(|count| count.parse::<usize>().ok()) {
                    for at in 0..count {
                        body.push(format!(" {}", file.fill[(hunk.old + old + at) % file.fill.len()]));
                    }
                    (old, new) = (old + count, new + count);
                } else if let Some(line) = row.strip_prefix('>') {
                    body.push(format!(" {line}"));
                    (old, new) = (old + 1, new + 1);
                    if let Some(moving) = &mut moving {
                        moving.lines += 1;
                    }
                } else {
                    body.push((*row).to_owned());
                    match row.chars().next() {
                        Some('+') => new += 1,
                        Some('-') => old += 1,
                        _ => (old, new) = (old + 1, new + 1),
                    }
                }
            }
            let context = if hunk.context.is_empty() { String::new() } else { format!(" {}", hunk.context) };
            let _ = writeln!(out, "@@ -{old_start},{old} +{new_start},{new} @@{context}");
            for line in body {
                out.push_str(&line);
                out.push('\n');
            }
            (old_end, new_end) = (old_start + old, new_start + new);
        }
    }
    out
}

/// When a turn ended: today, at the minute the mockup says.
fn at(hour: u32, minute: u32) -> i64 {
    use chrono::TimeZone as _;
    let today = chrono::Local::now().date_naive();
    today
        .and_hms_opt(hour, minute, 0)
        .and_then(|time| chrono::Local.from_local_datetime(&time).single())
        .map_or(0, |time| time.timestamp())
}

fn turns() -> Vec<Turn> {
    let asked = [
        (10, 2, "Sign-in always lands on the home page. Send people back to the page they asked for."),
        (10, 19, "Move the session helpers under src/auth while you're in there."),
        (10, 37, "Make sure next can't send anyone to another site, and log when it's rejected."),
        (10, 51, "Add tests for the redirect, run them, and protect checkout too."),
    ];
    asked
        .iter()
        .zip(1..)
        .map(|((hour, minute, asked), number)| Turn {
            number,
            agent: Agent::Claude,
            ended: at(*hour, *minute),
            asked: Some((*asked).to_owned()),
            before: format!("before-{number}"),
            after: format!("after-{number}"),
            files: FILES
                .iter()
                .filter(|file| file.hunks.iter().any(|hunk| hunk.turn == number))
                .map(|file| file.path.to_owned())
                .collect(),
        })
        .collect()
}

pub fn guide() -> Guide {
    let step = |label: &str, words: &str, wrong: bool| PathStep {
        label: label.to_owned(),
        words: words.to_owned(),
        wrong,
        same: false,
    };
    let chapter = |title: &str, about: &str, files: &[&str]| Chapter {
        title: title.to_owned(),
        about: about.to_owned(),
        files: files.iter().map(|file| (*file).to_owned()).collect(),
    };
    Guide {
        head: "after-4".to_owned(),
        title: "Sign-in goes back to the page you asked for".to_owned(),
        summary: "Signed-out visitors were sent home after signing in. The middleware now remembers where they were going, and the login page sends them back there, but only to pages on this site.".to_owned(),
        before: if big() { big_before(step) } else {
            vec![step("/orders/18", "Signed out", false), step("/login", "Signs in", false), step("/", "Home, not the order", true)]
        },
        after: if big() { big_after(step) } else {
            vec![
                PathStep { same: true, ..step("/orders/18", "Signed out", false) },
                step("/login?next=/orders/18", "Signs in", false),
                step("safeNext()", "On this site?", false),
                step("/orders/18", "The order", false),
            ]
        },
        chapters: vec![
            chapter(
                "Keep the page you asked for",
                "Signed out, the middleware now sends you to the login page with where you were going in next; the login page hands it on after sign-in.",
                &["src/routes/login.tsx", "src/middleware.ts"],
            ),
            chapter(
                "Only go back to pages on this site",
                "safeNext() accepts a path on this site and nothing else; afterSignIn() uses it and logs what it turns away.",
                &["src/auth/safe-url.ts", "src/auth/redirect.ts"],
            ),
            chapter(
                "Move the session code under auth",
                "session.ts moved to src/auth with one change: the cookie is now httpOnly and same-site.",
                &["src/auth/session.ts"],
            ),
        ]
        .into_iter()
        .chain(big().then(|| {
            chapter(
                "Send every international settlement through one regional queue, with retries and flags",
                "The adapter settles through the regional queue instead of the old per-provider calls, retries a few times, and the feature flags turn it on.",
                &[BIG_ADAPTER, BIG_FLAGS, BIG_RETRY],
            )
        }))
        .chain([leftovers()])
        .collect(),
    }
}

/// The chapter a real guide ends with: the files it didn't place, tests and lock files among them.
fn leftovers() -> Chapter {
    let mut files: Vec<String> =
        ["src/auth/safe-url.test.ts", "src/auth/redirect.test.ts", "pnpm-lock.yaml"].map(str::to_owned).to_vec();
    if big() {
        files.extend((1..=54).map(schema_path));
        files.extend((0..178).map(step_path));
    }
    Chapter {
        title: akyba_core::review::guide::LEFTOVERS.to_owned(),
        about: "What the guide didn't place.".to_owned(),
        files,
    }
}

/// The big branch's path before (`AKYBA_REVIEW_BIG=1`): long labels and descriptions, five steps,
/// one naming code that's only in removed lines and one naming code that isn't in the patch.
fn big_before(step: impl Fn(&str, &str, bool) -> PathStep) -> Vec<PathStep> {
    vec![
        step("/checkout/international/payment-confirmation", "Pays in another currency", false),
        step("PaymentProviderRegistry.resolve()", "Picks the provider for the card's country and currency", false),
        step("legacySettle()", "Settles each payment on its own, with no retry when the provider times out", true),
        step("/orders/confirmation", "Shows the order as paid", false),
        step("/support/payments", "Asks why the payment failed", false),
    ]
}

/// The big branch's path after: six steps, four naming code in the branch, the first as it was.
fn big_after(step: impl Fn(&str, &str, bool) -> PathStep) -> Vec<PathStep> {
    vec![
        PathStep {
            same: true,
            ..step("/checkout/international/payment-confirmation", "Pays in another currency", false)
        },
        step(
            "SettlementQueueAdapter",
            "Puts the settlement on the regional queue instead of calling the provider",
            false,
        ),
        step("settlementRetryPolicy()", "Retries three times, waiting longer each time", false),
        step("internationalCheckout", "Turned on for production in the feature flags", false),
        step("queue.settle()", "Settles once the region confirms it", false),
        step("/orders/confirmation/international", "Shows the order, paid", false),
    ]
}

/// A generated schema file of the big branch.
fn schema_path(number: usize) -> String {
    format!("src/generated/api-clients/international-payments/settlement-schema-{number:02}.generated.ts")
}

/// A generated client file of the big branch.
fn step_path(at: usize) -> String {
    format!(
        "packages/storefront-checkout-experience/src/generated/payment-provider-integrations/step-{at:03}/checkout-payment-method-selection-handler.ts"
    )
}

pub fn findings() -> Vec<Finding> {
    let finding = |id: &str, path: &str, line, severity, confidence, headline: &str, scenario: &str, state| Finding {
        id: id.to_owned(),
        agent: Agent::Codex,
        path: path.to_owned(),
        line,
        severity,
        confidence,
        headline: headline.to_owned(),
        scenario: scenario.to_owned(),
        state,
    };
    vec![
        finding(
            "f1",
            "src/auth/safe-url.ts",
            6,
            Severity::High,
            Confidence::Proven,
            "A link can send people to another site after they sign in",
            "`/login?next=//evil.example` passes: `startsWith('/')` accepts a path that starts with two slashes, and the browser reads it as another host.",
            FindingState::Queued { comment: "c3".to_owned() },
        ),
        finding(
            "f2",
            "src/auth/redirect.ts",
            38,
            Severity::Medium,
            Confidence::WorthChecking,
            "The page you asked for is lost when sign-in needs a second factor",
            "afterSignIn() returns `/login/verify` without next, and the verify page sends everyone home.",
            FindingState::Open,
        ),
        finding(
            "f3",
            "src/middleware.ts",
            11,
            Severity::Low,
            Confidence::WorthChecking,
            "next keeps the query string, tokens included",
            "A link with `?token=…` in it is copied into the login URL, and from there into the server logs.",
            FindingState::Open,
        ),
    ]
}

fn comments() -> Vec<Comment> {
    let lines = |path: &str, line| Anchor::Lines { path: path.to_owned(), start: line, end: line, removed: false };
    vec![
        Comment {
            id: "c1".to_owned(),
            author: Author::GitHub { login: "Sam".to_owned(), thread: None },
            anchor: lines("src/routes/login.tsx", 18),
            code: vec!["    router.push(await afterSignIn(user, next ?? undefined));".to_owned()],
            text: "Could next ride along in the form as well? It's lost if the page reloads.".to_owned(),
            delivery: Delivery::Queued,
            written: at(10, 40),
        },
        Comment {
            id: "c2".to_owned(),
            author: Author::You,
            anchor: lines("src/auth/redirect.ts", 42),
            code: vec!["    audit('redirect.rejected', { user: user.id });".to_owned()],
            text: "Put the rejected value in the audit entry, so we can see what was tried.".to_owned(),
            delivery: Delivery::Queued,
            written: at(10, 55),
        },
        Comment {
            id: "c3".to_owned(),
            author: Author::Finding { agent: Agent::Codex, id: "f1".to_owned() },
            anchor: lines("src/auth/safe-url.ts", 6),
            code: vec!["  if (!next.startsWith('/')) return FALLBACK;".to_owned()],
            text: "next=//evil.example passes safeNext() and sends people off the site.".to_owned(),
            delivery: Delivery::Queued,
            written: at(10, 56),
        },
    ]
}

/// The made-up review, as `shown` would read it. `AKYBA_REVIEW_ASK=none` has no second agent's
/// review yet, `running` one under way.
pub fn loaded(shown: &Shown) -> Loaded {
    let (patch, moves) = patch(shown);
    let files = super::source::files(&patch, |_| false);
    let ask = match std::env::var("AKYBA_REVIEW_ASK").as_deref() {
        Ok("none") => None,
        Ok("running") => Some(AskState::Running { agent: Agent::Codex, started: at(10, 57) }),
        _ => Some(AskState::Done { agent: Agent::Codex, head: "after-4".to_owned(), findings: 3 }),
    };
    let with_findings = matches!(ask, Some(AskState::Done { .. }));
    let mut comments = comments();
    // Nothing in To send yet (`AKYBA_REVIEW_EMPTY=1`).
    if std::env::var_os("AKYBA_REVIEW_EMPTY").is_some() {
        comments.clear();
    }
    if !with_findings {
        comments.retain(|comment| !matches!(comment.author, Author::Finding { .. }));
    }
    let no_turns = std::env::var("AKYBA_REVIEW_TURNS").as_deref() == Ok("none");
    let no_guide = matches!(std::env::var("AKYBA_REVIEW_GUIDE").as_deref(), Ok("none" | "manual" | "failed"));
    Loaded {
        title: "Sign-in goes back to the page you asked for".to_owned(),
        scope: if let Shown::Scope(scope) = shown { *scope } else { akyba_core::review::Scope::WholeBranch },
        patch,
        files,
        turns: if no_turns { Vec::new() } else { turns() },
        last_looked: (!no_turns).then_some(LAST_LOOKED),
        log: if no_turns { commits() } else { Vec::new() },
        head: "after-4".to_owned(),
        make_guide: super::source::make_guide_setting(),
        guide: (!no_guide).then(guide),
        comments,
        findings: if with_findings { findings() } else { Vec::new() },
        ask,
        author: (!no_turns).then_some(Agent::Claude),
        pull_request: Some(PullRequestFacts {
            number: 42,
            title: "Sign-in goes back to the page you asked for".to_owned(),
            checks: Some(ChecksState::Passed),
            checks_words: "3 checks passed: build, test, lint".to_owned(),
        }),
        moves,
        merge_methods: vec![MergeMethod::Squash, MergeMethod::Merge, MergeMethod::Rebase],
        commits: 4,
        counter: 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_scope_reads_its_own_part_of_the_made_up_branch() {
        let paths = |shown: Shown| -> Vec<String> {
            super::super::source::files(&patch(&shown).0, |_| false).into_iter().map(|file| file.path).collect()
        };
        assert_eq!(paths(Shown::Scope(Scope::WholeBranch)).len(), 8);
        assert_eq!(
            paths(Shown::Scope(Scope::Uncommitted)),
            ["src/middleware.ts", "src/auth/redirect.test.ts", "pnpm-lock.yaml"]
        );
        assert_eq!(paths(Shown::Turn(2)), ["src/auth/session.ts"]);
        // The moved lines count as neither added nor removed, and are said to come from the old file.
        let (whole, moves) = patch(&Shown::Scope(Scope::WholeBranch));
        let session =
            super::super::source::files(&whole, |_| false).into_iter().find(|file| file.path == "src/auth/session.ts");
        assert_eq!(session.map(|file| (file.added, file.removed)), Some((2, 1)));
        assert_eq!(moves.first().map(|moved| (moved.from.as_str(), moved.lines)), Some(("src/session.ts", 9)));
    }
}
