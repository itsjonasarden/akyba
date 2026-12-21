//! Which Akyba this is: the released one, or Akyba Test, a second app built to be tried for a day
//! before a release while the released one goes on working beside it. Everything that must differ so
//! the two never meet (the data folder, the phone's port, names in places both write) is decided
//! here, from the app's own bundle: an environment variable would reach the panes' shells, and
//! anything started there would take itself for the test app.

pub mod copy;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The released app's bundle identifier, and Akyba Test's (`scripts/bundle.sh`).
const RELEASED_ID: &str = "dev.akyba.workbench";
const TEST_ID: &str = "dev.akyba.workbench.test";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// Akyba.app, and any build run from source.
    Released,
    /// Akyba Test.app.
    Test,
}

impl Channel {
    /// The channel of the app running, read from its bundle once: ask it as the app starts, before
    /// anything could move the bundle.
    #[must_use]
    pub fn current() -> Self {
        static CURRENT: OnceLock<Channel> = OnceLock::new();
        *CURRENT.get_or_init(|| std::env::current_exe().map_or(Self::Released, |program| Self::of_program(&program)))
    }

    /// The channel of the bundle `program` is in (`….app/Contents/MacOS/akyba`), by the identifier in
    /// its `Info.plist`, so a renamed or moved copy is still itself; released outside a bundle.
    #[must_use]
    pub fn of_program(program: &Path) -> Self {
        let program = program.canonicalize().unwrap_or_else(|_| program.to_owned());
        let plist = program.parent().and_then(Path::parent).map(|contents| contents.join("Info.plist"));
        let text = plist.and_then(|plist| std::fs::read_to_string(plist).ok()).unwrap_or_default();
        if identifier(&text) == Some(TEST_ID) { Self::Test } else { Self::Released }
    }

    #[must_use]
    pub fn is_test(self) -> bool {
        self == Self::Test
    }

    /// What the app is called, in its menu, its window and its folder.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Released => "Akyba",
            Self::Test => "Akyba Test",
        }
    }

    /// The bundle identifier, by which macOS keeps the app's permissions and notifications.
    #[must_use]
    pub fn bundle_id(self) -> &'static str {
        match self {
            Self::Released => RELEASED_ID,
            Self::Test => TEST_ID,
        }
    }

    /// The app's name in files and records both apps leave in one place: the temporary folder, an
    /// agent's own folder, a repository's refs.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::Released => "akyba",
            Self::Test => "akyba-test",
        }
    }

    /// Where the app keeps what it remembers, under the person's `home`.
    #[must_use]
    pub fn data_dir(self, home: &Path) -> PathBuf {
        home.join("Library/Application Support").join(self.name())
    }

    /// The port phones reach the app at on this Mac's loopback, which both apps share. On the tailnet
    /// each has a node with an address of its own, so there both listen where phones look.
    #[must_use]
    pub fn phone_port(self) -> u16 {
        match self {
            Self::Released => 7377,
            Self::Test => 7378,
        }
    }

    /// What phones and other Macs call this Mac, from its own name: the test app says which it is.
    #[must_use]
    pub fn mac_name(self, mac: String) -> String {
        match self {
            Self::Released => mac,
            Self::Test => format!("{mac} Test"),
        }
    }
}

/// The bundle identifier in an `Info.plist`, as `scripts/bundle.sh` writes it.
fn identifier(plist: &str) -> Option<&str> {
    let (_, after) = plist.split_once("<key>CFBundleIdentifier</key>")?;
    let (value, _) = after.trim_start().strip_prefix("<string>")?.split_once("</string>")?;
    Some(value.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An app in `dir` with that bundle identifier; its program.
    fn app(dir: &Path, name: &str, id: &str) -> PathBuf {
        let contents = dir.join(name).join("Contents");
        std::fs::create_dir_all(contents.join("MacOS")).expect("folders");
        let plist = format!(
            "<dict>\n  <key>CFBundleName</key><string>x</string>\n  <key>CFBundleIdentifier</key><string>{id}</string>\n</dict>"
        );
        std::fs::write(contents.join("Info.plist"), plist).expect("a plist");
        let program = contents.join("MacOS/akyba");
        std::fs::write(&program, "").expect("a program");
        program
    }

    #[test]
    fn the_bundle_says_which_akyba_it_is() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let released = app(dir.path(), "Akyba.app", "dev.akyba.workbench");
        let test = app(dir.path(), "Akyba Test.app", "dev.akyba.workbench.test");
        assert_eq!(Channel::of_program(&released), Channel::Released);
        assert_eq!(Channel::of_program(&test), Channel::Test);
        // Its helpers run from the same folder, and a renamed copy is still the test app.
        assert_eq!(Channel::of_program(&test.with_file_name("akyba-mcp")), Channel::Test);
        let renamed = app(dir.path(), "Akyba copy.app", "dev.akyba.workbench.test");
        assert_eq!(Channel::of_program(&renamed), Channel::Test);
        // Through a link to the program, and with no bundle around it.
        let link = dir.path().join("akyba");
        std::os::unix::fs::symlink(&test, &link).expect("a link");
        assert_eq!(Channel::of_program(&link), Channel::Test);
        assert_eq!(Channel::of_program(Path::new("/code/akyba/target/debug/akyba")), Channel::Released);
    }

    /// The released app's own names are where everyone's data already is: they never change.
    #[test]
    fn the_two_share_no_folder_port_or_name() {
        let home = Path::new("/Users/sam");
        let (released, test) = (Channel::Released, Channel::Test);
        assert_eq!(released.data_dir(home), Path::new("/Users/sam/Library/Application Support/Akyba"));
        assert_eq!(test.data_dir(home), Path::new("/Users/sam/Library/Application Support/Akyba Test"));
        assert_eq!((released.phone_port(), test.phone_port()), (7377, 7378));
        assert_eq!((released.slug(), test.slug()), ("akyba", "akyba-test"));
        assert_eq!(released.mac_name("Studio".into()), "Studio");
        assert_eq!(test.mac_name("Studio".into()), "Studio Test");
    }
}
