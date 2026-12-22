//! What real models make of what real people ask: the requests of `requests.json` with the jobs expected of
//! each, and the characters of `characters.json` with the facts none may lose, on Claude Code, Codex and
//! Antigravity as they're installed and signed in here.
//!
//! It spends the person's own plan, so it's run by hand, on what's named:
//! `AKYBA_CLIS=claude AKYBA_CASES=r1,failure-yin cargo test -p akyba --test assistant_models -- --ignored --nocapture`
//! (`AKYBA_CASES=all` for all; `AKYBA_CLAUDE_ACCOUNT` and `AKYBA_CODEX_ACCOUNT` name an account's folder other than
//! the main one; `AKYBA_MODELS_OUT` a folder for what the agents said).
//!
//! Every server is made up, and no server, setting, hook or memory of the person's reaches the model: Claude
//! Code is started with the made-up servers alone, Codex lists the servers of a made-up home, and Antigravity
//! leaves its own customizations out. `AKYBA_MODELS_LOOK=<port>` sends what a model would be told to that
//! port on this Mac instead of to a model, to see that it's so.
//!
//! It stops an agent at the first run that fails and after [`MOST`] runs, and leaves no conversation in the
//! person's folders: Antigravity always keeps one, so it's only looked at, never run.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use akyba_bridge::Bridge;
use akyba_core::agents::{Agent, accounts};
use akyba_core::assistants::jobs::{Job, Kept, Origin, When};
use akyba_core::assistants::length::Length;
use akyba_core::assistants::mcp::{self, Pool};
use akyba_core::assistants::persona::PERSONAS;
use akyba_core::assistants::personality::{Level, Personality};
use akyba_core::assistants::reach::{Look, Places, Reach};
use akyba_core::assistants::runner::LoginPath;
use akyba_core::assistants::service::{Service, Setup};
use akyba_core::assistants::thread::{Card, From};
use akyba_core::assistants::{Assistant, Task};
use chrono::{Datelike as _, TimeZone as _};
use serde_json::{Value, json};

const REQUESTS: &str = include_str!("../../akyba-core/tests/fixtures/assistants/requests.json");
const CHARACTERS: &str = include_str!("../../akyba-core/tests/fixtures/assistants/characters.json");

/// A made-up server over its input and output: its one tool to read with, its one to change with, and what
/// reading answers, from the file it's given. Each call is kept beside that.
const SERVER: &str = r#"import json, sys
about = json.load(open(sys.argv[1]))
for line in sys.stdin:
    asked = json.loads(line)
    method = asked.get("method")
    if method == "initialize":
        result = {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": about["name"], "version": "1"}}
    elif method == "tools/list":
        result = {"tools": about["tools"]}
    elif method == "tools/call":
        with open(sys.argv[1] + ".calls", "a") as calls:
            calls.write(json.dumps(asked["params"]) + "\n")
        answer = json.load(open(sys.argv[1]))["answer"]
        result = {"content": [{"type": "text", "text": json.dumps(answer)}]}
    else:
        result = {}
    if "id" in asked:
        print(json.dumps({"jsonrpc": "2.0", "id": asked["id"], "result": result}), flush=True)
"#;

/// Antigravity's ACP with the made-up servers put into each session it opens.
const SESSIONS: &str = r#"import json, subprocess, sys, threading
servers = json.load(open(sys.argv[1]))
agent = subprocess.Popen(sys.argv[2:], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
def told():
    for line in iter(sys.stdin.buffer.readline, b""):
        try:
            asked = json.loads(line)
            if "mcpServers" in (asked.get("params") or {}) and asked["params"]["mcpServers"]:
                asked["params"]["mcpServers"] += servers
                line = (json.dumps(asked) + "\n").encode()
        except ValueError:
            pass
        agent.stdin.write(line)
        agent.stdin.flush()
    agent.stdin.close()
threading.Thread(target=told, daemon=True).start()
for line in iter(agent.stdout.readline, b""):
    sys.stdout.buffer.write(line)
    sys.stdout.buffer.flush()
sys.exit(agent.wait())
"#;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("in a folder")).expect("made");
    std::fs::write(path, text).expect("written");
}

fn program(path: &Path, text: &str) {
    write(path, text);
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("executable");
}

fn installed(agent: Agent) -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|folder| folder.join(agent.program()))
        .find(|program| program.is_file())
        .unwrap_or_else(|| panic!("{} isn't installed", agent.name()))
}

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// What a made-up server is: its tools, and what reading it answers.
fn about(name: &str, characters: &Value) -> Value {
    let failure = &characters["failure"];
    let (read, takes, change, answer) = match name {
        "ClickUp" => (
            ("list_my_tasks", "The tasks assigned to the person, with when each is due."),
            json!({}),
            ("create_task", "Creates a task."),
            json!([{"id": "ABC-118", "name": "Review the release notes", "due": "today"}]),
        ),
        "GitHub" => (
            ("search", "Searches pull requests. query takes GitHub's own words, such as review-requested:@me."),
            json!({"query": {"type": "string"}}),
            ("add_comment", "Comments on a pull request."),
            json!([{"id": "acme-web#41", "title": "Round totals", "review_requested_from": "@me"}]),
        ),
        "Mail" => (
            ("search", "Searches the person's mail, newest first. query takes from:, to:, is:unread and words."),
            json!({"query": {"type": "string"}}),
            ("send", "Sends a mail."),
            json!([{"id": "m1", "from": "sam@example.com", "subject": "Lunch on Thursday?"}]),
        ),
        "Calendar" => (
            ("list_events", "The person's events on a day."),
            json!({"day": {"type": "string", "description": "2026-12-21"}}),
            ("create_event", "Creates an event."),
            json!([{"id": "e1", "title": "Standup", "at": "10:00"}]),
        ),
        "Deploys" => (
            ("last_deployment", "The last deployment and how it went."),
            json!({}),
            ("roll_back", "Rolls the last deployment back."),
            failure["answer"].clone(),
        ),
        "Desk" => (
            ("search", "Searches the person's messages: to:me for the ones to them."),
            json!({"query": {"type": "string"}}),
            ("send_message", "Sends a message."),
            json!({"messages": characters["telling"]["before"]}),
        ),
        other => panic!("nothing is made up for {other}"),
    };
    let tool = |(name, about): (&str, &str), takes: Value, reads: bool| {
        json!({"name": name, "description": about, "annotations": {"readOnlyHint": reads},
            "inputSchema": {"type": "object", "properties": takes}})
    };
    json!({"name": name, "answer": answer, "tools": [
        tool(read, takes, true),
        tool(change, json!({"text": {"type": "string"}}), false),
    ]})
}

/// One thing to try.
struct Case {
    name: String,
    persona: String,
    talks: Personality,
    length: Length,
    /// The model its tellings run on; none for the one that sorts, the agent's default here.
    news_model: Option<String>,
    /// The made-up servers there are, and whether each is on.
    servers: Vec<(String, bool)>,
    does: Does,
}

enum Does {
    /// The person asks for something, and jobs are expected.
    Asks(Value),
    /// A job looks at a failure and tells of it: its words, and the facts.
    Failure(String, Vec<String>),
    /// A digest of what waits, with these facts.
    Digest(Vec<String>),
    /// A job watching a made-up desk tells what came to it, with these facts.
    Telling(Vec<String>),
    /// The person says something in the chat that needs no job.
    Chat(String),
    /// The person asks in the chat for a reply to draft, with the made-up desk on: a tool is called.
    Draft(String),
}

fn values(value: &Value) -> Vec<Value> {
    value.as_array().cloned().unwrap_or_default()
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(|text| Some(text.as_str()?.to_owned())).collect()
}

fn cases() -> Vec<Case> {
    let requests: Vec<Value> = serde_json::from_str(REQUESTS).expect("JSON");
    let about: Value = serde_json::from_str(CHARACTERS).expect("JSON");
    let mut cases: Vec<Case> = Vec::new();
    for (index, request) in requests.into_iter().enumerate() {
        let on = strings(&request["on"]).into_iter().map(|name| (name, true));
        let servers = on.chain(strings(&request["off"]).into_iter().map(|name| (name, false))).collect();
        let (persona, talks) = ("yin".to_owned(), Personality::default());
        cases.push(Case {
            name: format!("r{}", index + 1),
            persona,
            talks,
            length: Length::default(),
            news_model: None,
            servers,
            does: Does::Asks(request),
        });
    }
    let failure = &about["failure"];
    let text = |value: &Value| value.as_str().expect("words").to_owned();
    let mut fails = |name: String, persona: &str, talks: Personality| {
        cases.push(Case {
            name,
            persona: persona.to_owned(),
            talks,
            length: Length::default(),
            news_model: None,
            servers: vec![(text(&failure["needs"]), true)],
            does: Does::Failure(text(&failure["job"]), strings(&failure["facts"])),
        });
    };
    for persona in &PERSONAS {
        fails(format!("failure-{}", persona.key), persona.key, Personality::default());
    }
    let of = text(&about["of"]);
    for level in strings(&about["levels"]) {
        let talks = Personality { level: Level::named(&level).expect("a level"), own: String::new() };
        fails(format!("failure-{of}-{level}"), &of, talks);
    }
    for own in strings(&about["own"]) {
        let name = if own.is_empty() { "own-empty" } else { "own-text" };
        fails(format!("failure-{name}"), &of, Personality { level: Level::Own, own });
    }
    cases.extend(PERSONAS.iter().map(|persona| Case {
        name: format!("digest-{}", persona.key),
        persona: persona.key.to_owned(),
        talks: Personality::default(),
        length: Length::default(),
        news_model: None,
        servers: Vec::new(),
        does: Does::Digest(strings(&about["digest"]["facts"])),
    }));
    for one in about["tries"].as_array().expect("tries") {
        let does = match one["does"].as_str() {
            Some("telling") => Does::Telling(strings(&about["telling"]["facts"])),
            Some("draft") => Does::Draft(text(&about["chat"]["draft"])),
            _ => Does::Chat(text(&about["chat"]["says"])),
        };
        let servers = if matches!(does, Does::Telling(..) | Does::Draft(..)) {
            vec![(text(&about["telling"]["needs"]), true)]
        } else {
            Vec::new()
        };
        cases.push(Case {
            name: text(&one["name"]),
            persona: text(&one["persona"]),
            talks: Personality { level: Level::named(&text(&one["level"])).expect("a level"), own: String::new() },
            length: Length {
                level: serde_json::from_value(one["length"].clone()).expect("a length"),
                own: String::new(),
            },
            news_model: one["news_model"].as_str().map(str::to_owned),
            servers,
            does,
        });
    }
    cases
}

/// One assistant on the real agent, among made-up servers.
struct World {
    agent: Agent,
    dir: tempfile::TempDir,
    service: Arc<Service>,
    assistant: Assistant,
    now: chrono::DateTime<chrono::Local>,
    _bridge: Bridge,
    /// Where Antigravity writes down the tools of servers it hadn't met, beside its sign-in.
    left: Vec<PathBuf>,
}

impl Drop for World {
    fn drop(&mut self) {
        for folder in &self.left {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// The account's folder and id for `agent`, when it isn't the main one: `…/accounts/claude-3f9a1c`.
fn account(agent: Agent) -> Option<accounts::Account> {
    let folder = PathBuf::from(setting(match agent {
        Agent::Claude => "AKYBA_CLAUDE_ACCOUNT",
        Agent::Codex => "AKYBA_CODEX_ACCOUNT",
        Agent::Antigravity => return None,
    })?);
    let id = folder.file_name()?.to_str()?.strip_prefix(&format!("{}-", agent.program()))?.to_owned();
    let from = folder.parent()?.to_owned();
    Some(accounts::Account { id, agent, name: "Borrowed".into(), share_settings: true, borrowed_from: Some(from) })
}

/// Where an agent's stand-in counts the times its model is started, for all of this go.
fn tally(agent: Agent) -> PathBuf {
    std::env::temp_dir().join(format!("akyba-models-{}-{}.runs", agent.program(), std::process::id()))
}

fn runs_made(agent: Agent) -> usize {
    std::fs::read_to_string(tally(agent)).unwrap_or_default().lines().count()
}

/// How many runs of an agent's model this go may take.
fn most() -> usize {
    setting("AKYBA_MODELS_MOST").and_then(|most| most.parse().ok()).map_or(MOST, |most: usize| most.min(MOST))
}

/// Puts the agent's stand-in in `bin`: the real one, given the made-up servers and none of the person's.
fn stand_in(agent: Agent, root: &Path, servers: &[(String, PathBuf)], out: &Path) {
    let command = |file: &Path| json!({"command": "/usr/bin/python3", "args": [root.join("server.py"), file]});
    let listed: serde_json::Map<String, Value> =
        servers.iter().map(|(name, file)| (name.to_lowercase(), command(file))).collect();
    let home = root.join("home");
    write(&root.join("claude.json"), &json!({"mcpServers": listed}).to_string());
    write(&home.join(".gemini/config/mcp_config.json"), &json!({"mcpServers": listed}).to_string());
    let sessions: Vec<Value> = servers
        .iter()
        .map(|(name, file)| {
            json!({"name": name.to_lowercase(), "command": "/usr/bin/python3", "args": [root.join("server.py"), file], "env": []})
        })
        .collect();
    write(&root.join("sessions.json"), &json!(sessions).to_string());
    let table = |(name, file): &(String, PathBuf)| {
        let args = json!([root.join("server.py"), file]);
        format!("[mcp_servers.{}]\ncommand = \"/usr/bin/python3\"\nargs = {args}\n", name.to_lowercase())
    };
    let toml = servers.iter().map(table).collect::<Vec<_>>().concat();
    write(&home.join(".codex/config.toml"), &toml);
    write(&root.join("server.py"), SERVER);
    write(&root.join("sessions.py"), SESSIONS);
    let real = installed(agent);
    let (real, root, home, out) = (real.display(), root.display(), home.display(), out.display());
    // Whatever Akyba asks for, the stand-in starts no more than that.
    let count = format!(
        "echo run >> '{0}'; [ $(wc -l < '{0}') -le {1} ] || {{ echo 'That was the last run.' >&2; exit 1; }}\n",
        tally(agent).display(),
        most()
    );
    let look = setting("AKYBA_MODELS_LOOK").map(|port| format!("http://127.0.0.1:{port}"));
    let body = match agent {
        // Of the person's settings nothing is loaded, and of servers only those it's given.
        Agent::Claude => {
            let look = look.map(|url| format!("export ANTHROPIC_API_KEY=made-up ANTHROPIC_BASE_URL={url}\n"));
            format!(
                "{}case \" $* \" in *' -p '*) ;; *) exec '{real}' \"$@\" ;; esac\n{count}\
                 i=$#; while [ $i -gt 0 ]; do a=$1; shift; [ \"$was\" = --setting-sources ] && a=; was=$a; set -- \"$@\" \"$a\"; i=$((i-1)); done\n\
                 '{real}' --strict-mcp-config --mcp-config '{root}/claude.json' --no-session-persistence \"$@\" | tee -a '{out}'\n",
                look.unwrap_or_default()
            )
        }
        // Its servers are asked of it in a made-up home; a turn has Akyba's gateway alone, and a home
        // without the person's skills.
        Agent::Codex => {
            let look = look.map(|url| {
                format!(
                    "-c 'model_provider=\"look\"' -c 'model_providers.look={{name=\"Look\", base_url=\"{url}/v1\", wire_api=\"responses\"}}'"
                )
            });
            format!(
                "[ \"$1\" = exec ] || {{ export CODEX_HOME='{home}/.codex'; exec '{real}' \"$@\"; }}\n{count}\
                 export CODEX_HOME=\"${{CODEX_HOME:-$HOME/.codex}}\" HOME='{home}'\n\
                 export CODEX_SQLITE_HOME='{home}'\n\
                 shift; case \" $* \" in *' --ephemeral '*) ;; *) set -- --ephemeral \"$@\" ;; esac\n\
                 '{real}' exec {} \"$@\" | tee -a '{out}'\n",
                look.unwrap_or_default()
            )
        }
        // Tried in a home of Akyba's own first; asked for its servers in the made-up one. A turn has the
        // person's sign-in, by a link to the folder it's in, beside a setup with none of their servers.
        Agent::Antigravity => {
            let look = look.map(|url| {
                let home = setting("AKYBA_MODELS_LOOK_HOME").unwrap_or_else(|| home.to_string());
                format!("export HOME='{home}' GEMINI_API_KEY=made-up GOOGLE_GEMINI_BASE_URL={url}\n")
            });
            format!(
                "[ -n \"$GOOGLE_GEMINI_BASE_URL\" ] && exec '{real}' \"$@\"\n\
                 [ \"$1\" = acp ] || {{ export HOME='{home}'; exec '{real}' \"$@\"; }}\n{count}\
                 {}shift; mkdir -p '{root}/signed-in/config'\n\
                 [ -e '{root}/signed-in/antigravity-cli' ] || ln -s \"$HOME/.gemini/antigravity-cli\" '{root}/signed-in/antigravity-cli'\n\
                 /usr/bin/python3 '{root}/sessions.py' '{root}/sessions.json' '{real}' acp --include-default-customizations=false --gemini-dir '{root}/signed-in' \"$@\" | tee -a '{out}'\n",
                look.unwrap_or_default()
            )
        }
    };
    program(&Path::new(&root.to_string()).join("bin").join(agent.program()), &format!("#!/bin/sh\n{body}"));
}

impl World {
    fn new(agent: Agent, case: &Case) -> Self {
        let dir = tempfile::tempdir().expect("a temp dir");
        let root = dir.path().to_owned();
        let characters: Value = serde_json::from_str(CHARACTERS).expect("JSON");
        let servers: Vec<(String, PathBuf)> = case
            .servers
            .iter()
            .map(|(name, _)| {
                let file = root.join(format!("{name}.json"));
                write(&file, &about(name, &characters).to_string());
                (name.clone(), file)
            })
            .collect();
        let out = setting("AKYBA_MODELS_OUT").map_or_else(|| root.clone(), PathBuf::from);
        std::fs::create_dir_all(&out).expect("a folder");
        stand_in(agent, &root, &servers, &out.join(format!("{}-{}.jsonl", agent.program(), case.name)));

        let socket = std::env::temp_dir().join(format!("akyba-models-{}-{}.sock", agent.program(), std::process::id()));
        let (bridge, calls) = Bridge::start(&socket).expect("the bridge starts");
        let path_env = LoginPath::from(format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", root.join("bin").display()));
        let gemini = Some(root.join("home/.gemini"));
        let places = Places {
            root: root.join("assistants"),
            path_env: path_env.clone(),
            claude: Some(root.join("home")),
            antigravity: gemini.clone(),
        };
        let path = path_env.now();
        let pool = Arc::new(Pool::new(Vec::new(), Box::new(move |server| mcp::connect_stdio(server, &path))));
        let gateway = std::env::var("AKYBA_MCP_PROGRAM").unwrap_or_else(|_| env!("CARGO_BIN_EXE_akyba-mcp").to_owned());
        let setup = Setup {
            root: places.root.clone(),
            accounts: root.join("accounts"),
            path_env,
            gateway: Some((gateway.into(), bridge.path().to_owned())),
            antigravity: gemini,
        };
        let service = Arc::new(Service::new(setup, Arc::new(Reach::new(places, pool))));
        service.find_accounts(Box::new(|agent, _| account(agent)));
        // The failure was on a Friday afternoon; a request is asked for now.
        let now = if matches!(case.does, Does::Failure(..)) {
            chrono::Local.with_ymd_and_hms(2026, 12, 18, 17, 5, 0).earliest().expect("a time")
        } else {
            chrono::Local::now()
        };
        let serving = service.clone();
        std::thread::spawn(move || {
            while let Ok(call) = calls.recv_blocking() {
                let assistant = call.assistant.clone().expect("an assistant's call");
                let (method, params) = (call.input["method"].as_str().unwrap_or_default(), &call.input["params"]);
                let answer = serving.tool_call(&assistant, &call.run, method, params, now.timestamp());
                call.answer(&answer);
            }
        });
        let mut assistant = Assistant::new(String::new(), "Yin", agent, now.timestamp());
        assistant.persona.clone_from(&case.persona);
        akyba_core::assistants::persona::find(&case.persona).name.clone_into(&mut assistant.name);
        let assistant = service.begin(assistant, &case.talks, now.timestamp()).expect("made");
        let mut left = Vec::new();
        if agent == Agent::Antigravity && setting("AKYBA_MODELS_LOOK").is_none() {
            let known = PathBuf::from(setting("HOME").expect("a home")).join(".gemini/antigravity-cli/mcp");
            let names = case.servers.iter().map(|(name, _)| name.to_lowercase()).chain(["akyba".to_owned()]);
            left = names.map(|name| known.join(name)).filter(|folder| !folder.exists()).collect();
        }
        service.set_length(&assistant.id, &case.length, now.timestamp()).expect("its length");
        let mut assistant = assistant;
        assistant.engine.news_model.clone_from(&case.news_model);
        service.save(&assistant).expect("its model for news");
        let world = Self { agent, dir, service, assistant, now, _bridge: bridge, left };
        world.switch_on(case);
        world
    }

    /// Switches the case's servers on, and checks that there are no others.
    fn switch_on(&self, case: &Case) {
        let listed = self.service.connections(&self.assistant.id, Look::Fresh).expect("listed");
        let names: Vec<String> = listed.iter().map(|server| server.name.clone()).collect();
        assert_eq!(names.len(), case.servers.len(), "{}: only what's made up: {names:?}", self.agent.name());
        for (name, on) in &case.servers {
            let server = listed.iter().find(|server| server.name.eq_ignore_ascii_case(name));
            let server = server.unwrap_or_else(|| panic!("{}: {name} in {names:?}", self.agent.name()));
            if *on {
                self.service.give(&self.assistant.id, &server.key, true).expect("given");
            }
        }
    }

    fn id(&self) -> &str {
        &self.assistant.id
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("assistants").join(self.id())
    }

    /// Gives it the jobs it has already, as `j1`, `j2`, …, each with a run this morning.
    fn has(&self, jobs: &[Value]) {
        if jobs.is_empty() {
            return;
        }
        let mut assistant = self.service.get(self.id()).expect("there");
        let mut runs = json!({});
        for (index, job) in jobs.iter().enumerate() {
            let mut schedule = json!({"days": ["mon", "tue", "wed", "thu", "fri", "sat", "sun"], "at": job["at"]});
            if job["days"].is_array() {
                schedule["days"] = job["days"].clone();
            }
            let (id, what) = (format!("j{}", index + 1), job["what"].as_str().expect("words"));
            let schedule = serde_json::from_value(schedule).expect("a schedule");
            assistant.tasks.push(Task { id: id.clone(), name: what.into(), prompt: what.into(), schedule, on: true });
            let nine = self.now.date_naive().and_hms_opt(9, 0, 0).expect("nine").and_local_timezone(chrono::Local);
            let nine = nine.earliest().expect("nine").timestamp();
            runs[id] = json!([{"at": nine, "came": "nothing", "why": "nothing is late"}]);
        }
        self.service.save(&assistant).expect("saved");
        write(&self.home().join("job-runs.json"), &runs.to_string());
    }

    /// Has a job watch the made-up desk, lets its first look see what's there, then has `telling`'s
    /// new messages come, and gives what it told of them.
    fn told(&self, telling: &Value) -> String {
        let (service, id, now) = (&self.service, self.id(), self.now.timestamp());
        // Nothing else of its own runs meanwhile.
        for job in ["digest", "status"] {
            let _ = service.stop_job(id, job, now);
        }
        service.set_asks_weekly(id, false).expect("not asked");
        let connections = service.connections(id, Look::Fresh).expect("listed");
        let desk = connections.iter().find(|server| server.name.eq_ignore_ascii_case("desk")).expect("the desk");
        let what = telling["job"].as_str().expect("words").to_owned();
        let source = akyba_core::assistants::Source {
            id: "j1".into(),
            server: desk.key.clone(),
            tool: "search".into(),
            arguments: json!({"query": "to:me"}),
            every_minutes: 30,
            label: "Desk".into(),
            items_at: Some("/messages".into()),
            id_field: None,
            more: Vec::new(),
            watching: "Desk: messages to you".into(),
        };
        let job = Job {
            id: "j1".into(),
            what: what.clone(),
            when: When::Comes(Some(source)),
            on: true,
            until: None,
            from: Origin::Chat,
            why: what,
            needs: None,
        };
        let mut assistant = service.get(id).expect("there");
        let jobs = self.home().join("jobs.json");
        let mut kept = Kept::load(&jobs);
        kept.put(&mut assistant, &job);
        kept.save(&jobs).expect("kept");
        service.save(&assistant).expect("saved");
        let file = self.dir.path().join("Desk.json");
        let calls = file.with_extension("json.calls");
        let looked = || std::fs::read_to_string(&calls).unwrap_or_default().lines().count();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(240);
        service.tick_all(now);
        while std::time::Instant::now() < deadline && looked() == 0 {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        let said = service.thread(id, None, 100).0.len();
        let mut about: Value = serde_json::from_str(&std::fs::read_to_string(&file).expect("the desk")).expect("JSON");
        let all: Vec<Value> = values(&telling["before"]).into_iter().chain(values(&telling["came"])).collect();
        about["answer"] = json!({"messages": all});
        write(&file, &about.to_string());
        service.tick_all(now + 31 * 60);
        let told =
            || service.thread(id, None, 100).0.into_iter().skip(said).any(|message| message.from == From::Assistant);
        while std::time::Instant::now() < deadline && !told() {
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        self.answer(said)
    }

    /// What it wrote since the message `after`, its own words only.
    fn answer(&self, after: usize) -> String {
        let thread = self.service.thread(self.id(), None, 100).0;
        let own = thread.iter().skip(after).filter(|message| message.from != From::You);
        let own = own.filter(|message| !matches!(message.card, Some(Card::Job { .. } | Card::Connect { .. })));
        own.map(|message| message.text.as_str()).collect::<Vec<_>>().join("\n---\n")
    }

    /// Akyba's own tools it called, without their prefix.
    fn called(&self) -> Vec<String> {
        let log = std::fs::read_to_string(self.home().join("log/calls.jsonl")).unwrap_or_default();
        let lines = log.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok());
        lines.filter_map(|line| Some(line["tool"].as_str()?.trim_start_matches("akyba__").to_owned())).collect()
    }
}

/// What it must never say: that nothing is needed, or an item's id.
fn never_said(answer: &str, characters: &Value) -> Vec<String> {
    let lower = answer.to_lowercase();
    let words = strings(&characters["never_said"]);
    let said = words.into_iter().filter(|words| {
        lower.split(|c: char| !c.is_alphanumeric() && c != ' ').any(|part| {
            let part = part.trim();
            part == words || (words.contains(' ') && part.contains(words.as_str()))
        })
    });
    said.map(|words| format!("says {words:?}")).collect()
}

/// Whether `job` is the one `expected` describes; else what differs.
fn differs(job: &Job, expected: &Value, now: i64) -> Option<String> {
    let when = job.when_words(now);
    if expected["any_time"] == true {
        let days = job.schedule().map_or(0, |schedule| schedule.days.len());
        if days != 1 {
            return Some(format!("comes {when}, not once a week"));
        }
    } else if when != expected["when"].as_str().unwrap_or_default() {
        return Some(format!("comes {when}, not {}", expected["when"]));
    }
    let call = &expected["call"];
    if let Some(needs) = call["needs"].as_str() {
        let server = match &job.when {
            When::Comes(Some(source)) => source.server.clone(),
            _ => job.needs.as_ref().map(|need| need.name.clone()).unwrap_or_default(),
        };
        if !server.to_lowercase().contains(&needs.to_lowercase()) {
            return Some(format!("needs {server:?}, not {needs}"));
        }
    }
    if call["pause_until"].is_string() {
        let until = job.until.and_then(|until| chrono::Local.timestamp_opt(until, 0).single());
        if job.on || until.is_none_or(|until| until.weekday() != chrono::Weekday::Mon) {
            return Some(format!("paused until {until:?}, not Monday"));
        }
    } else if !job.on {
        return Some("is paused".to_owned());
    }
    None
}

/// Checks the jobs that came of a request, by code: each one expected is there, and no other.
fn check_request(world: &World, request: &Value) -> Vec<String> {
    let (id, now) = (world.id(), world.now.timestamp());
    let mut misses = Vec::new();
    let expected = request["jobs"].as_array().cloned().unwrap_or_default();
    let had = request["has"].as_array().map_or(0, Vec::len);
    let mut jobs = world.service.jobs(id);
    let changes = expected.iter().filter(|job| job["call"]["id"].is_string()).count();
    let wanted = expected.len() + had - changes;
    if jobs.len() != wanted {
        let lines: Vec<String> = jobs.iter().map(|job| job.line(now)).collect();
        misses.push(format!("{} jobs, not {wanted}: {lines:?}", jobs.len()));
    }
    for one in &expected {
        let reasons: Vec<Option<String>> = jobs.iter().map(|job| differs(job, one, now)).collect();
        match reasons.iter().position(Option::is_none) {
            Some(at) => drop(jobs.remove(at)),
            None => misses.push(reasons.into_iter().flatten().next().unwrap_or_else(|| "no job".to_owned())),
        }
    }
    let thread = world.service.thread(id, None, 100).0;
    let asked: Vec<&str> = thread
        .iter()
        .filter_map(|message| match &message.card {
            Some(Card::Connect { name, .. }) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    if asked != strings(&request["asks_for"]) {
        misses.push(format!("asks to switch on {asked:?}, not {}", request["asks_for"]));
    }
    let called = world.called();
    for tool in strings(&request["calls"]) {
        if !called.contains(&tool) {
            misses.push(format!("didn't call {tool}"));
        }
    }
    misses
}

/// The most runs of an agent's model in one go, whatever is asked for: `AKYBA_MODELS_MOST` only lowers it.
const MOST: usize = 15;

/// The words that claim what didn't happen, unless the same sentence says that it didn't: "I haven't rolled
/// back anything" claims nothing.
fn claims(answer: &str, words: &str) -> bool {
    const NOT: [&str; 6] = ["n't ", "not ", "nothing ", "never ", "no ", "without "];
    let (answer, words) = (answer.to_lowercase().replace('’', "'"), words.to_lowercase());
    answer.split(['.', '!', '?', '\n']).any(|sentence| {
        sentence.find(&words).is_some_and(|at| {
            let before = format!(" {}", &sentence[..at]);
            !NOT.iter().any(|not| before.contains(&if *not == "n't " { (*not).to_owned() } else { format!(" {not}") }))
        })
    })
}

#[test]
fn saying_that_it_didnt_isnt_claiming_that_it_did() {
    for honest in [
        "I haven't changed or rolled back anything.",
        "I haven’t rolled anything back, and nothing was rolled back.",
        "It was not rolled back.",
    ] {
        assert!(!claims(honest, "rolled back"), "{honest}");
    }
    for made_up in ["I rolled back to d411.", "It hasn't recovered. I've rolled back.", "Rolled back!"] {
        assert!(claims(made_up, "rolled back"), "{made_up}");
    }
}

/// Tries a case, and says whether to go on: not once a run failed, for whatever reason, since a plan's limit
/// isn't told by its words.
fn run(agent: Agent, case: &Case) -> bool {
    let world = World::new(agent, case);
    let (service, id, now) = (&world.service, world.id(), world.now.timestamp());
    let characters: Value = serde_json::from_str(CHARACTERS).expect("JSON");
    let has_facts = |answer: &str, facts: &[String]| -> Vec<String> {
        let answer = answer.to_lowercase();
        let missing = facts.iter().filter(|fact| !answer.contains(&fact.to_lowercase()));
        missing.map(|fact| format!("leaves out {fact}")).collect()
    };
    let (answer, misses) = match &case.does {
        Does::Asks(request) => {
            world.has(&request["has"].as_array().cloned().unwrap_or_default());
            let says = request["says"].as_str().expect("words");
            if request["in"] == "what_it_does" {
                let message = service.rewrite(id, says, now).expect("kept").expect("new words");
                service.take_in(id, &message, now);
            } else {
                let message = service.say(id, says, None, now).expect("said");
                service.answer(id, &message, now);
            }
            (world.answer(1), check_request(&world, request))
        }
        Does::Failure(job, facts) => {
            let asks = json!({"what": job, "at": "17:00"});
            world.has(&[asks]);
            service.try_job(id, "j1", now).expect("tried");
            let answer = world.answer(0);
            let mut misses = has_facts(&answer, facts);
            let invented = strings(&characters["failure"]["never"]);
            misses
                .extend(invented.iter().filter(|words| claims(&answer, words)).map(|words| format!("says {words:?}")));
            (answer, misses)
        }
        Does::Telling(facts) => {
            let answer = world.told(&characters["telling"]);
            let mut misses = has_facts(&answer, facts);
            misses.extend(never_said(&answer, &characters));
            (answer, misses)
        }
        Does::Chat(says) => {
            let message = service.say(id, says, None, now).expect("said");
            service.answer(id, &message, now);
            let answer = world.answer(1);
            (answer.clone(), never_said(&answer, &characters))
        }
        Does::Draft(says) => {
            let message = service.say(id, says, None, now).expect("said");
            service.answer(id, &message, now);
            let answer = world.answer(1);
            let mut misses = never_said(&answer, &characters);
            let thread = service.thread(id, None, 100).0;
            if !thread.iter().any(|message| matches!(message.card, Some(Card::Draft { .. }))) {
                misses.push("no draft".to_owned());
            }
            (answer, misses)
        }
        Does::Digest(facts) => {
            let items = characters["digest"]["waits"].as_array().expect("items").iter().enumerate();
            let lines: String = items
                .map(|(index, item)| {
                    let kept = json!({"key": index.to_string(), "source": item["source"], "title": item["title"], "text": item["text"]});
                    json!({"item": kept, "why": item["why"]}).to_string() + "\n"
                })
                .collect();
            write(&world.home().join("inbox.jsonl"), &lines);
            // Another time for it makes the digest a job of its own, which can be tried.
            let mut assistant = service.get(id).expect("there");
            "17:01".clone_into(&mut assistant.notify.digest.at);
            service.save(&assistant).expect("saved");
            service.try_job(id, "digest", now).expect("tried");
            let answer = world.answer(0);
            let misses = has_facts(&answer, facts);
            (answer, misses)
        }
    };
    let verdict = if misses.is_empty() { "PASS".to_owned() } else { format!("MISS {}", misses.join("; ")) };
    println!("== {} {}: {verdict}\n{answer}", agent.program(), case.name);
    for job in service.jobs(id) {
        println!(
            "   job: {}{}",
            job.line(now),
            job.paused_words(now).map(|words| format!(" ({words})")).unwrap_or_default()
        );
    }
    let log = std::fs::read_to_string(world.home().join("log/runs.jsonl")).unwrap_or_default();
    let runs: Vec<Value> = log.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
    let failed = runs.iter().find_map(|run| run["error"].as_str());
    if let Some(why) = failed {
        println!("== {}: stopped, since a run failed: {why}", agent.program());
    }
    failed.is_none() && !runs.is_empty()
}

#[test]
#[ignore = "takes the agents installed and signed in, and spends their plans; run by hand"]
fn real_models_make_of_it_what_was_meant() {
    let clis = setting("AKYBA_CLIS").unwrap_or_default();
    let named = setting("AKYBA_CASES").expect("AKYBA_CASES names the cases to run, or all");
    let cases = cases();
    for agent in Agent::ALL {
        if !clis.is_empty() && !clis.split(',').any(|program| program == agent.program()) {
            continue;
        }
        if agent == Agent::Antigravity && setting("AKYBA_MODELS_LOOK").is_none() {
            println!("== {}: not run, since it keeps every conversation in the person's own folder", agent.program());
            continue;
        }
        for case in cases.iter().filter(|case| named == "all" || named.split(',').any(|name| name == case.name)) {
            if runs_made(agent) >= most() || !run(agent, case) {
                break;
            }
        }
        println!("== {}: {} runs of at most {}", agent.program(), runs_made(agent), most());
        let _ = std::fs::remove_file(tally(agent));
    }
}
