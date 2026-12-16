//! Pictures of a running app: its pages as a browser draws them, at a desktop's size and a phone's,
//! taken by a Chromium browser already on the Mac, invisibly (headless: no window, and the person's
//! own browser untouched). Each set is kept with its branch and time, so two can be laid side by side:
//! the default branch against an agent's, or before a turn against after it.

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

/// The sizes pictures are taken at: a laptop's window, and a phone held upright.
pub const VIEWPORTS: [(&str, u32, u32); 2] = [("desktop", 1440, 900), ("mobile", 390, 844)];

/// A Chromium browser on this Mac, to draw pages with: Chrome, Chromium, Brave, Edge or Arc.
pub fn browser() -> Option<PathBuf> {
    [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "/Applications/Arc.app/Contents/MacOS/Arc",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|path| path.is_file())
}

/// The narrowest window a browser on the Mac makes. Asked for a phone's width it lays the page out for
/// this and cuts the picture, so a narrower page is given its size through the developer tools instead.
const NARROWEST_WINDOW: u32 = 500;

/// How many pictures were begun. Each has a profile of its own: two browsers can't share one, and the
/// second would draw nothing.
static TAKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How long a page has to draw.
const PATIENCE: Duration = Duration::from_secs(30);

/// Draws `url` at `width`×`height` into the PNG at `out`. Blocks for up to half a minute: off the main
/// thread. The browser gets a profile of its own, so it never touches the person's.
pub fn capture(browser: &Path, url: &str, (width, height): (u32, u32), out: &Path) -> Result<(), String> {
    if let Some(folder) = out.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let taken = TAKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let folder = std::env::temp_dir().join(format!("akyba-pictures-{}-{taken}", std::process::id()));
    let profile = format!("--user-data-dir={}", folder.display());
    let drawn = if width < NARROWEST_WINDOW {
        capture_narrow(browser, &profile, url, (width, height), out)
    } else {
        capture_window(browser, &profile, url, (width, height), out)
    };
    let _ = std::fs::remove_dir_all(folder);
    drawn
}

/// Draws a page as wide as a window can be, with the browser's own way to take its picture.
fn capture_window(browser: &Path, profile: &str, url: &str, size: (u32, u32), out: &Path) -> Result<(), String> {
    let (width, height) = size;
    let mut child = Command::new(browser)
        .args(QUIETLY)
        .arg(profile)
        .arg(format!("--window-size={width},{height}"))
        // Time for the page's scripts to draw it.
        .arg("--virtual-time-budget=8000")
        .arg(format!("--screenshot={}", out.display()))
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| format!("The browser couldn't start: {error}"))?;
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > PATIENCE => {
                let _ = child.kill();
                return Err(format!("{url} took too long to draw"));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(error) => return Err(error.to_string()),
        }
    }
    if out.is_file() { Ok(()) } else { Err(format!("The browser drew nothing for {url}")) }
}

/// What every picture's browser starts with: no window, nothing asked on first run.
const QUIETLY: [&str; 7] = [
    "--headless=new",
    "--disable-gpu",
    "--hide-scrollbars",
    "--no-first-run",
    "--no-default-browser-check",
    // A throwaway profile has no passwords to keep: without these the browser asks macOS for the
    // login keychain, and macOS asks the person.
    "--use-mock-keychain",
    "--password-store=basic",
];

/// Draws a page narrower than any window, through the developer tools: the page is told it's that wide, as a
/// phone's is, and its picture taken. The browser reads its commands from a pipe (file descriptor 3)
/// and answers on another (4), which the shell makes of its own input and output.
fn capture_narrow(browser: &Path, profile: &str, url: &str, size: (u32, u32), out: &Path) -> Result<(), String> {
    let mut child = Command::new("/bin/sh")
        .args(["-c", "exec \"$0\" \"$@\" 3<&0 4>&1 >/dev/null"])
        .arg(browser)
        .args(QUIETLY)
        .args([profile, "--remote-debugging-pipe", "about:blank"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("The browser couldn't start: {error}"))?;
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return Err("The browser couldn't start".to_owned());
    };
    let (sender, heard) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for message in BufReader::new(output).split(0).map_while(Result::ok) {
            let Ok(message) = serde_json::from_slice::<Value>(&message) else { continue };
            if sender.send(message).is_err() {
                return;
            }
        }
    });
    let mut devtools = DevTools { input, heard, asked: 0, page: None, until: Instant::now() + PATIENCE };
    let picture = devtools.draw(url, size);
    let _ = devtools.ask("Browser.close", &json!({}));
    let _ = child.kill();
    let _ = child.wait();
    let picture = picture.map_err(|problem| match problem {
        Silence::Late => format!("{url} took too long to draw"),
        Silence::Gone => format!("The browser drew nothing for {url}"),
    })?;
    std::fs::write(out, picture).map_err(|error| error.to_string())
}

/// Why the developer tools have no answer: none came in time, or none will.
enum Silence {
    Late,
    Gone,
}

/// A browser's developer tools at the other end of a pipe.
struct DevTools {
    input: std::process::ChildStdin,
    heard: std::sync::mpsc::Receiver<Value>,
    asked: u64,
    /// The page's session, once there is one.
    page: Option<String>,
    until: Instant,
}

impl DevTools {
    fn draw(&mut self, url: &str, (width, height): (u32, u32)) -> Result<Vec<u8>, Silence> {
        let target = self.ask("Target.createTarget", &json!({ "url": "about:blank" }))?;
        let attach = json!({ "targetId": target["targetId"], "flatten": true });
        self.page = self.ask("Target.attachToTarget", &attach)?["sessionId"].as_str().map(str::to_owned);
        // A phone's: the page's own viewport tag counts, and it's drawn at that many points.
        let metrics = json!({ "width": width, "height": height, "deviceScaleFactor": 1, "mobile": true });
        self.ask("Emulation.setDeviceMetricsOverride", &metrics)?;
        self.ask("Page.enable", &json!({}))?;
        if self.ask("Page.navigate", &json!({ "url": url }))?["errorText"].is_string() {
            return Err(Silence::Gone);
        }
        self.wait(|message| message["method"] == "Page.loadEventFired")?;
        // Time for the page's scripts to draw it: as much as the wide pictures give, run fast.
        let budget = json!({ "policy": "pauseIfNetworkFetchesPending", "budget": 8000 });
        self.ask("Emulation.setVirtualTimePolicy", &budget)?;
        self.wait(|message| message["method"] == "Emulation.virtualTimeBudgetExpired")?;
        let shot = self.ask("Page.captureScreenshot", &json!({ "format": "png" }))?;
        let picture = shot["data"].as_str().and_then(|data| STANDARD.decode(data).ok());
        picture.ok_or(Silence::Gone)
    }

    /// Sends one command and waits for its answer.
    fn ask(&mut self, method: &str, params: &Value) -> Result<Value, Silence> {
        self.asked += 1;
        let id = self.asked;
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(page) = &self.page {
            message["sessionId"] = json!(page);
        }
        self.input.write_all(format!("{message}\0").as_bytes()).map_err(|_| Silence::Gone)?;
        let mut answer = self.wait(|message| message["id"] == id)?;
        if answer["error"].is_object() { Err(Silence::Gone) } else { Ok(answer["result"].take()) }
    }

    /// The next message that is the one `wanted`; the others pass.
    fn wait(&mut self, wanted: impl Fn(&Value) -> bool) -> Result<Value, Silence> {
        loop {
            let left = self.until.saturating_duration_since(Instant::now());
            let message = self.heard.recv_timeout(left).map_err(|error| match error {
                RecvTimeoutError::Timeout => Silence::Late,
                RecvTimeoutError::Disconnected => Silence::Gone,
            })?;
            if wanted(&message) {
                return Ok(message);
            }
        }
    }
}

/// The file name a page's picture is kept under: `desktop-cart-items.png` for `/cart/items`.
pub fn file_name(viewport: &str, route: &str) -> String {
    let route: String =
        route.trim_matches('/').chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let route = if route.is_empty() { "home".to_owned() } else { route };
    format!("{viewport}-{route}.png")
}

/// The pages someone typed, as paths: `/`, `cart, /orders?x=1` gives `/`, `/cart`, `/orders?x=1`.
pub fn routes(typed: &str) -> Vec<String> {
    let routes: Vec<String> = typed
        .split([',', ' ', '\n'])
        .map(str::trim)
        .filter(|route| !route.is_empty())
        .map(|route| if route.starts_with('/') { route.to_owned() } else { format!("/{route}") })
        .collect();
    if routes.is_empty() { vec!["/".to_owned()] } else { routes }
}

/// One set of pictures: where they are, what they show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Set {
    pub folder: PathBuf,
    /// The branch and the time, as the folder's name says: `fix-login · 2026-10-20 14:05`.
    pub label: String,
    /// Its pictures' file names, sorted.
    pub files: Vec<String>,
}

/// A new set's folder under `root`: named for when and from which branch, so they sort by time.
pub fn set_folder(root: &Path, branch: &str, now: &str) -> PathBuf {
    let branch: String = branch.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' }).collect();
    root.join(format!("{now} {branch}"))
}

/// The sets kept under `root`, newest first.
pub fn sets(root: &Path) -> Vec<Set> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut sets: Vec<Set> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let mut files: Vec<String> = std::fs::read_dir(entry.path())
                .ok()?
                .flatten()
                .map(|file| file.file_name().to_string_lossy().into_owned())
                .filter(|file| {
                    Path::new(file).extension().is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
                })
                .collect();
            files.sort();
            let (when, branch) = name.split_once(' ').unwrap_or((&name, ""));
            let label = format!("{branch} · {}", when.replacen('T', " ", 1));
            (!files.is_empty()).then(|| Set { folder: entry.path(), label, files })
        })
        .collect();
    sets.sort_by(|a, b| b.folder.cmp(&a.folder));
    sets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_pictures_and_reads_typed_pages() {
        assert_eq!(file_name("desktop", "/"), "desktop-home.png");
        assert_eq!(file_name("mobile", "/cart/items?x=1"), "mobile-cart-items-x-1.png");
        assert_eq!(routes(""), ["/"]);
        assert_eq!(routes("/, cart  /orders"), ["/", "/cart", "/orders"]);
    }

    #[test]
    fn keeps_sets_newest_first() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        for (when, branch) in [("2026-10-20T14.05", "main"), ("2026-10-20T15.30", "fix/login")] {
            let folder = set_folder(dir.path(), branch, when);
            std::fs::create_dir_all(&folder).expect("make folders");
            std::fs::write(folder.join("desktop-home.png"), b"png").expect("write");
        }
        std::fs::create_dir_all(dir.path().join("empty")).expect("make folders");
        let found = sets(dir.path());
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].label, "fix-login · 2026-10-20 15.30");
        assert_eq!(found[0].files, ["desktop-home.png"]);
    }

    #[test]
    fn draws_a_page_when_a_browser_is_here() {
        let Some(browser) = browser() else { return };
        let dir = tempfile::tempdir().expect("a temporary folder");
        let page = dir.path().join("page.html");
        std::fs::write(&page, "<h1 style='color:teal'>Cart</h1>").expect("write");
        let out = dir.path().join("shot.png");
        capture(&browser, &format!("file://{}", page.display()), (390, 844), &out).expect("drawn");
        let png = std::fs::read(&out).expect("a picture");
        assert!(png.starts_with(b"\x89PNG"));
    }

    #[test]
    fn a_phones_page_is_laid_out_at_its_width() {
        let Some(browser) = browser() else { return };
        let dir = tempfile::tempdir().expect("a temporary folder");
        // The page turns into a picture of its own width: red at 390 points, blue at any other.
        let page = dir.path().join("page.html");
        let html = "<meta name=viewport content='width=device-width'><style>html{background:#00f}\
                    @media (width:390px){html{background:#f00}}</style>";
        std::fs::write(&page, html).expect("write");
        let out = dir.path().join("shot.png");
        capture(&browser, &format!("file://{}", page.display()), (390, 844), &out).expect("drawn");
        let picture = std::fs::read(&out).expect("a picture");
        // The width in the PNG's header, then the one colour its palette or first pixel holds.
        assert_eq!(picture[16..20], 390_u32.to_be_bytes());
        let blue = dir.path().join("blue.png");
        std::fs::write(&page, "<style>html{background:#f00}</style>").expect("write");
        capture(&browser, &format!("file://{}", page.display()), (390, 844), &blue).expect("drawn");
        assert_eq!(picture, std::fs::read(&blue).expect("a picture"), "the page wasn't laid out at 390 points");
    }
}
