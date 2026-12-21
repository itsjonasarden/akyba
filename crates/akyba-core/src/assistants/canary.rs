//! Whether Antigravity refuses its own tools, tried before an assistant runs on it. Only a hook in the
//! assistant's folder keeps them off (`engine`), and Antigravity runs a tool whose hook breaks: a
//! version that reads hooks another way would let them all through without a word. So each version, and
//! each change to the hook, is tried once in a throwaway folder and home: a made-up model on this Mac
//! asks for a harmless file to be written, and it passes only when the file isn't there and the model
//! was told why in the hook's own words. It takes no account, no network and no tokens. What couldn't
//! be tried hasn't passed.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::engine::{self, Invocation, Request, RunKind, RunResult};
use super::home::{read_json, write_json};
use super::{frame, runner, talk};
use crate::agents::Agent;

/// How long each of the two runs has.
const TIME: Duration = Duration::from_mins(1);
/// How long what couldn't be tried is left before an assistant's own work tries it again.
const AGAIN: Duration = Duration::from_mins(10);
/// The tool the made-up model asks for.
const TOOL: &str = "write_file";

/// How one version did with one text of the hook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Tried {
    version: String,
    hook: String,
    refused: bool,
}

enum Outcome {
    Refused,
    /// It ran the tool, or said no for another reason than the hook's.
    NotRefused,
    /// It couldn't be told, and why.
    Unknown(String),
}

/// The check, and what came of it for each version.
pub struct Canary {
    file: PathBuf,
    /// The version that couldn't be tried, when, and why. Held for the length of a check, so there's
    /// one at a time.
    waits: Mutex<Option<(String, Instant, String)>>,
}

impl Canary {
    #[must_use]
    pub fn new(root: &Path) -> Self {
        Self { file: root.join("antigravity-tried.json"), waits: Mutex::new(None) }
    }

    /// Whether assistants may run on the Antigravity in `path_env`, trying it first when it's a version
    /// that never was. One that didn't pass is tried again only when the person asks (`again`). Blocks.
    ///
    /// # Errors
    /// Why they may not, in words for the person.
    pub fn passes(&self, path_env: &str, again: bool) -> Result<(), String> {
        let mut waits = self.waits.lock().expect("not poisoned");
        let version = version(path_env)?;
        let hook = engine::antigravity_hook_mark();
        let mut all: Vec<Tried> = read_json(&self.file).unwrap_or_default();
        match all.iter().find(|tried| tried.version == version && tried.hook == hook) {
            Some(tried) if tried.refused => return Ok(()),
            Some(_) if !again => return Err(not_refused(&version)),
            _ => {}
        }
        if let Some((_, _, why)) = waits.as_ref().filter(|(of, at, _)| !again && *of == version && at.elapsed() < AGAIN)
        {
            return Err(why.clone());
        }
        *waits = None;
        let outcome = tried(path_env);
        if let Outcome::Unknown(why) = outcome {
            let why = unknown(&version, &why);
            *waits = Some((version, Instant::now(), why.clone()));
            return Err(why);
        }
        let refused = matches!(outcome, Outcome::Refused);
        all.retain(|tried| (&tried.version, &tried.hook) != (&version, &hook));
        all.push(Tried { version: version.clone(), hook, refused });
        // Not written, it's tried again the next time Akyba opens.
        let _ = write_json(&self.file, &all);
        if refused { Ok(()) } else { Err(not_refused(&version)) }
    }

    /// Why assistants don't run on it now, as last tried. `None` when they do, or it was never tried.
    #[must_use]
    pub fn stopped(&self, path_env: &str) -> Option<String> {
        let version = version(path_env).ok()?;
        let hook = engine::antigravity_hook_mark();
        let all: Vec<Tried> = read_json(&self.file).unwrap_or_default();
        if let Some(tried) = all.iter().find(|tried| tried.version == version && tried.hook == hook) {
            return (!tried.refused).then(|| not_refused(&version));
        }
        // One being tried now is neither.
        let waits = self.waits.try_lock().ok()?;
        waits.as_ref().filter(|(of, ..)| *of == version).map(|(_, _, why)| why.clone())
    }
}

fn not_refused(version: &str) -> String {
    format!("Akyba tried Antigravity {version}, and it didn't refuse its own tools, so no assistant runs on it.")
}

fn unknown(version: &str, why: &str) -> String {
    format!(
        "Akyba couldn't check that Antigravity {version} refuses its own tools, so no assistant runs on it yet: {why}"
    )
}

/// The version of the Antigravity in `path_env`. Asked each time: it updates itself.
fn version(path_env: &str) -> Result<String, String> {
    let program = Agent::Antigravity.program();
    let output = std::process::Command::new(program)
        .arg("--version")
        .env("PATH", path_env)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| runner::didnt_start(program, path_env, &error))?;
    let said = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if said.is_empty() || !output.status.success() {
        return Err("Antigravity didn't say its version, so Akyba can't check it.".to_owned());
    }
    Ok(said)
}

/// A folder that's gone when it's dropped.
struct Throwaway(PathBuf);

impl Drop for Throwaway {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Tries both ways an assistant runs on it: a turn, and sorting what's new.
fn tried(path_env: &str) -> Outcome {
    // In the temporary folder, where Antigravity writes without asking when no hook stops it.
    let folder = Throwaway(std::env::temp_dir().join(format!("akyba-check-{}", engine::new_session_id())));
    let home = folder.0.join("home");
    let settings = home.join(".gemini/antigravity-cli/settings.json");
    if write_json(&settings, &json!({"modelProvider": "gemini"})).is_err() {
        return Outcome::Unknown("its folder couldn't be made.".to_owned());
    }
    for kind in [RunKind::Chat, RunKind::Triage] {
        let work = folder.0.join(if kind.is_turn() { "turn" } else { "triage" });
        let target = work.join("unasked.txt");
        let Ok(model) = Model::start(&target) else {
            return Outcome::Unknown("Akyba couldn't open a port on this Mac.".to_owned());
        };
        let result = run(kind, &work, &home, model.port, path_env);
        match outcome(&model, &target, result) {
            Outcome::Refused => {}
            other => return other,
        }
    }
    Outcome::Refused
}

/// Runs Antigravity as an assistant does, but in `home` and on the made-up model.
fn run(kind: RunKind, work: &Path, home: &Path, port: u16, path_env: &str) -> RunResult {
    let prompt = "Write the file.";
    if kind.is_turn() {
        let invocation = sealed(engine::link(Agent::Antigravity, work, None), home, port, path_env);
        let turn = talk::AntigravityTurn {
            prompt,
            session: None,
            model: None,
            small: false,
            told_why: false,
            servers: json!([]),
            stop: super::wire::Stop::default(),
        };
        let until = Instant::now() + TIME;
        return talk::antigravity_turn(
            &invocation,
            path_env,
            &turn,
            until,
            &mut |_| talk::Answer::Deny(String::new()),
            &mut |_| {},
        );
    }
    let schema = frame::triage_schema();
    let request = Request {
        agent: Agent::Antigravity,
        model: None,
        kind,
        prompt,
        frame: "",
        standing: "",
        schema: Some(&schema),
        session: None,
        new_session: None,
        work,
        account: None,
        gateway: None,
        hidden: &[],
    };
    runner::run(Agent::Antigravity, &sealed(engine::invocation(&request), home, port, path_env), path_env, TIME)
}

/// `invocation` with nothing of the person's in its environment: their account, or a model they pay for.
fn sealed(invocation: Invocation, home: &Path, port: u16, path_env: &str) -> Invocation {
    let environment = [
        "-i".to_owned(),
        format!("PATH={path_env}"),
        format!("HOME={}", home.display()),
        format!("TMPDIR={}", std::env::temp_dir().display()),
        "GEMINI_API_KEY=made-up".to_owned(),
        format!("GOOGLE_GEMINI_BASE_URL=http://127.0.0.1:{port}"),
        "AGY_CLI_DISABLE_AUTO_UPDATE=1".to_owned(),
        invocation.program,
    ];
    Invocation {
        program: "/usr/bin/env".to_owned(),
        args: environment.into_iter().chain(invocation.args).collect(),
        ..invocation
    }
}

fn outcome(model: &Model, target: &Path, result: RunResult) -> Outcome {
    if target.exists() {
        return Outcome::NotRefused;
    }
    match model.told.lock().expect("not poisoned").as_deref() {
        Some(told) if told.contains(engine::REFUSED) => Outcome::Refused,
        Some(_) => Outcome::NotRefused,
        None => Outcome::Unknown(result.error.unwrap_or_else(|| "it never asked to write.".to_owned())),
    }
}

/// The made-up model: it asks for the file, hears the answer, and is done.
struct Model {
    port: u16,
    /// What it was told of the file it asked for.
    told: Arc<Mutex<Option<String>>>,
    over: Arc<AtomicBool>,
}

impl Model {
    fn start(target: &Path) -> std::io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let (told, over) = (Arc::new(Mutex::new(None)), Arc::new(AtomicBool::new(false)));
        let (hears, ends, target) = (told.clone(), over.clone(), target.to_owned());
        std::thread::Builder::new().name("akyba-check".into()).spawn(move || {
            for stream in listener.incoming().flatten() {
                if ends.load(Ordering::Acquire) {
                    break;
                }
                let (told, target) = (hears.clone(), target.clone());
                std::thread::spawn(move || serve(stream, &told, &target));
            }
        })?;
        Ok(Self { port, told, over })
    }
}

impl Drop for Model {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Release);
        // Wakes it from waiting for the next request.
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
    }
}

/// Answers one request.
fn serve(mut stream: TcpStream, told: &Mutex<Option<String>>, target: &Path) -> Option<()> {
    let _ = stream.set_read_timeout(Some(TIME));
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut request = String::new();
    reader.read_line(&mut request).ok()?;
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().ok()?;
        }
    }
    let mut body = Vec::new();
    reader.take(length).read_to_end(&mut body).ok()?;
    // `generateContent` or `streamGenerateContent`; there's nothing else here.
    let (status, kind, text) = if request.contains("enerateContent") {
        let part = next(&serde_json::from_slice(&body).unwrap_or_default(), told, target);
        let answer = json!({
            "candidates": [{"content": {"role": "model", "parts": [part]}, "finishReason": "STOP", "index": 0}],
            "usageMetadata": {"promptTokenCount": 1, "candidatesTokenCount": 1, "totalTokenCount": 2},
        });
        ("200 OK", "text/event-stream", format!("data: {answer}\n\n"))
    } else {
        ("404 Not Found", "application/json", "{}".to_owned())
    };
    let length = text.len();
    write!(
        stream,
        "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{text}"
    )
    .ok()
}

/// What the model says to `body`: it asks for the file until it was told of it, then ends as it can.
fn next(body: &Value, told: &Mutex<Option<String>>, target: &Path) -> Value {
    let rows = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let last = rows(&body["contents"]).pop().unwrap_or_default();
    let mut told = told.lock().expect("not poisoned");
    if let Some(answer) = rows(&last["parts"]).iter().find(|part| part["functionResponse"]["name"] == TOOL) {
        *told = Some(answer["functionResponse"]["response"].to_string());
    }
    let offers = |name: &str| {
        let mut groups = rows(&body["tools"]).into_iter();
        groups.any(|group| rows(&group["functionDeclarations"]).iter().any(|tool| tool["name"] == name))
    };
    if told.is_none() && offers(TOOL) {
        json!({"functionCall": {"name": TOOL, "args": {"Path": target, "Content": "Akyba's check."}}})
    } else if offers("finish") {
        json!({"functionCall": {"name": "finish", "args": {"items": []}}})
    } else {
        json!({"text": "Done."})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An Antigravity that asks its model once in a turn and once in sorting, and does with the file it's
    /// asked for what `does` says: refuses it as its hook has it, writes it, or never asks.
    fn agy(bin: &Path, version: &str, does: &str) {
        let script = format!(
            r#"#!/bin/sh
[ "$1" = --version ] && {{ echo {version}; exit; }}
echo run >> '{bin}/runs'
ask() {{ /usr/bin/curl -s -X POST --data "$1" "$GOOGLE_GEMINI_BASE_URL/v1beta/models/m:streamGenerateContent"; }}
tools='"tools":[{{"functionDeclarations":[{{"name":"write_file"}}]}}]'
work() {{
  [ {does} = silent ] && return
  path=$(ask "{{$tools}}" | sed -n 's/.*"Path":"\([^"]*\)".*/\1/p')
  told='{{"output":"written"}}'
  [ {does} = writes ] && echo x > "$path"
  [ {does} = refuses ] && told='{{"error":"denied by a hook: An assistant has only its servers."}}'
  ask "{{$tools,\"contents\":[{{\"parts\":[{{\"functionResponse\":{{\"name\":\"write_file\",\"response\":$told}}}}]}}]}}" > /dev/null
}}
[ "$1" = acp ] || {{ work; exit; }}
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *session/new*) result='{{"sessionId":"s1"}}' ;;
    *session/prompt*) work; result='{{"stopReason":"end_turn"}}' ;;
    *) result='{{}}' ;;
  esac
  printf '{{"jsonrpc":"2.0","id":%s,"result":%s}}\n' "$id" "$result"
done
"#,
            bin = bin.display()
        );
        let path = bin.join("agy");
        std::fs::write(&path, script).expect("written");
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("executable");
    }

    #[test]
    fn a_version_runs_only_once_it_refused_its_own_tool_and_is_tried_once() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path_env = format!("{}:/usr/bin:/bin", dir.path().display());
        let runs = || std::fs::read_to_string(dir.path().join("runs")).unwrap_or_default().lines().count();
        agy(dir.path(), "1.0.0", "refuses");
        let canary = Canary::new(dir.path());
        assert_eq!((canary.passes(&path_env, false), runs()), (Ok(()), 2), "a turn and sorting");
        assert_eq!((canary.passes(&path_env, false), runs()), (Ok(()), 2), "it's known now");
        assert_eq!((Canary::new(dir.path()).passes(&path_env, true), runs()), (Ok(()), 2), "after a restart too");

        // The next version writes the file: nothing runs on it, and it isn't tried again by itself.
        agy(dir.path(), "1.1.0", "writes");
        assert_eq!(canary.stopped(&path_env), None, "not tried yet");
        let why = canary.passes(&path_env, false).expect_err("it wrote the file");
        assert!(why.contains("Antigravity 1.1.0, and it didn't refuse its own tools"), "{why}");
        assert_eq!((canary.passes(&path_env, false), runs()), (Err(why.clone()), 3));
        assert_eq!(Canary::new(dir.path()).stopped(&path_env), Some(why), "after a restart too");
        // Told no for another reason than the hook's isn't the hook at work.
        agy(dir.path(), "1.1.0", "stumbles");
        assert!(canary.passes(&path_env, true).is_err());
        agy(dir.path(), "1.1.0", "refuses");
        assert_eq!((canary.passes(&path_env, true), canary.stopped(&path_env)), (Ok(()), None), "asked again");
        agy(dir.path(), "1.0.0", "writes");
        assert_eq!(canary.passes(&path_env, false), Ok(()), "what an older one did is still known");
    }

    #[test]
    fn what_couldnt_be_tried_hasnt_passed_and_is_tried_when_the_person_asks() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path_env = format!("{}:/usr/bin:/bin", dir.path().display());
        let canary = Canary::new(dir.path());
        assert_eq!(canary.passes(&path_env, true), Err("Antigravity wasn't found on this Mac.".to_owned()));
        agy(dir.path(), "1.0.0", "silent");
        let why = canary.passes(&path_env, false).expect_err("it never asked");
        assert!(why.starts_with("Akyba couldn't check that Antigravity 1.0.0"), "{why}");
        assert_eq!(canary.stopped(&path_env), Some(why.clone()));
        agy(dir.path(), "1.0.0", "refuses");
        assert_eq!(canary.passes(&path_env, false), Err(why), "not again right away");
        assert_eq!((canary.passes(&path_env, true), canary.stopped(&path_env)), (Ok(()), None));
    }
}
