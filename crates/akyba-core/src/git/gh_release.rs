//! GitHub's command line tool, `gh`: signing in with it, and installing it on a Mac without Homebrew: GitHub's own latest release
//! for the Mac's chip, put in the person's home. It needs no password, touches no shell's files and
//! never replaces a `gh` that's there. Nothing is installed unless the download matches the release's
//! published checksum and the program in it is signed by GitHub.

/// The chip a release is built for, as its file names say it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chip {
    AppleSilicon,
    Intel,
}

impl Chip {
    /// From what `sysctl -n hw.optional.arm64` answers: 1 on Apple Silicon, also to an Intel program
    /// run there; 0 or nothing on Intel.
    #[must_use]
    pub fn of(answer: &str) -> Self {
        if answer.trim() == "1" { Self::AppleSilicon } else { Self::Intel }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::AppleSilicon => "arm64",
            Self::Intel => "amd64",
        }
    }
}

/// Where releases come from and who has to have signed them.
struct Source<'a> {
    /// Leads to the latest release's page, whose address ends in its version.
    latest: &'a str,
    /// The folder of each release's files, by version.
    downloads: &'a str,
    /// The protocols `curl` may use, for redirects too.
    protocols: &'a str,
    /// What `codesign` has to find true of the program.
    signed: &'a str,
}

/// GitHub's. Their Developer ID's team is VEKTX9H2N7: read with `codesign -dvv` on 2026-12-15 from
/// both chips' `gh` in release 2.107.0 ("Developer ID Application: GitHub (VEKTX9H2N7)"), after
/// checking the downloads against the release's checksums.
const GITHUB: Source<'static> = Source {
    latest: "https://github.com/cli/cli/releases/latest",
    downloads: "https://github.com/cli/cli/releases/download",
    protocols: "=https",
    signed: r#"=anchor apple generic and certificate leaf[subject.OU] = "VEKTX9H2N7""#,
};

/// What signs `gh` in, for any shell. It prints a one-time code and waits for the browser, asking
/// nothing (`GH_PROMPT_DISABLED`). `git` then gets the sign-in too, which cloning and pushing private
/// repositories needs and `gh` otherwise offers by itself, unless the person set a credential helper
/// for github.com: theirs stays.
pub const SIGN_IN: &str = concat!(
    "GH_PROMPT_DISABLED=1 gh auth login --hostname github.com --git-protocol https --web && /bin/sh -c '",
    r#"git config --get-regexp "^credential\.(https://)?github\.com/?\.helper$" >/dev/null || "#,
    "gh auth setup-git --hostname github.com'"
);

/// What its terminal shows in place of the script.
pub const SHOWN: &str = "Installing gh from github.com/cli/cli into ~/.local/bin";

/// The command that installs `gh` for `chip`, for any shell.
#[must_use]
pub fn install(chip: Chip) -> String {
    command(chip, &GITHUB)
}

fn command(chip: Chip, source: &Source) -> String {
    format!("/bin/sh -c {}", quoted(&script(chip, source)))
}

/// `text` as one word of a shell's command.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Every tool by its full path: this Mac's own, whatever is on the person's `PATH`.
fn script(chip: Chip, source: &Source) -> String {
    let Source { latest, downloads, protocols, signed } = source;
    let (chip, signed) = (chip.name(), quoted(signed));
    format!(
        r#"set -eu
fail() {{ echo "$1"; exit 1; }}
get() {{ /usr/bin/curl -q --proto {protocols} --tlsv1.2 -fSL --connect-timeout 20 "$@"; }}
to="$HOME/.local/bin/gh"
if [ -e "$to" ] || [ -L "$to" ]; then fail "There is a gh in ~/.local/bin already."; fi
work=$(/usr/bin/mktemp -d)
staged="$HOME/.local/bin/.gh-$$"
trap '/bin/rm -rf "$work" "$staged"' EXIT
trap 'exit 1' HUP INT TERM
latest=$(get -sI -o /dev/null -w '%{{url_effective}}' {latest})
version=${{latest##*/v}}
case "$version" in ''|*[!0-9.]*) fail "GitHub did not say which release is the latest.";; esac
file="gh_${{version}}_macOS_{chip}.zip"
echo "Downloading $file"
get -s -o "$work/checksums" "{downloads}/v$version/gh_${{version}}_checksums.txt"
get -# -o "$work/gh.zip" "{downloads}/v$version/$file"
want=$(/usr/bin/awk -v file="$file" '$2 == file {{ print $1 }}' "$work/checksums")
have=$(/usr/bin/shasum -a 256 "$work/gh.zip" | /usr/bin/awk '{{ print $1 }}')
if [ -z "$want" ] || [ "$want" != "$have" ]; then fail "Checksum verification failed, nothing was installed."; fi
/usr/bin/unzip -q -j "$work/gh.zip" '*/bin/gh' -d "$work/program"
/usr/bin/codesign --verify --strict -R {signed} "$work/program/gh" || fail "The download is not signed by GitHub, nothing was installed."
/bin/mkdir -p "$HOME/.local/bin"
/bin/cp "$work/program/gh" "$staged"
/bin/chmod 755 "$staged"
/bin/ln "$staged" "$to" || fail "There is a gh in ~/.local/bin already."
echo "Installed gh $version.""#
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;

    use super::*;

    const APPLES: &str = "=anchor apple";

    /// A made-up release 9.9.9 in `folder`, its `gh` one of this Mac's own programs: signed, though
    /// not by GitHub.
    fn release(folder: &Path, chip: Chip, sums: impl Fn(&str) -> String) {
        let name = format!("gh_9.9.9_macOS_{}", chip.name());
        let files = folder.join("download/v9.9.9");
        std::fs::create_dir_all(files.join(&name).join("bin")).expect("a folder");
        std::fs::create_dir_all(folder.join("tag")).expect("a folder");
        std::fs::write(folder.join("tag/v9.9.9"), "").expect("its page");
        std::fs::copy("/bin/ls", files.join(&name).join("bin/gh")).expect("a program");
        let zip = format!("{name}.zip");
        let zipped = Command::new("/usr/bin/zip").args(["-qr", &zip, &name]).current_dir(&files).status();
        assert!(zipped.expect("zip runs").success());
        let sum = Command::new("/usr/bin/shasum").args(["-a", "256", &zip]).current_dir(&files).output();
        let sum = String::from_utf8(sum.expect("shasum runs").stdout).expect("text");
        std::fs::write(files.join("gh_9.9.9_checksums.txt"), sums(&sum)).expect("its checksums");
    }

    /// Runs the install from `folder` with `home`: whether it worked, and what it printed.
    fn run(folder: &Path, home: &Path, chip: Chip, signed: &str) -> (bool, String) {
        let at = format!("file://{}", folder.display());
        let (latest, downloads) = (format!("{at}/tag/v9.9.9"), format!("{at}/download"));
        let source = Source { latest: &latest, downloads: &downloads, protocols: "=file", signed };
        let output = Command::new("/bin/zsh")
            .args(["-fc", &command(chip, &source)])
            .env("HOME", home)
            .output()
            .expect("a shell runs");
        let printed = [output.stdout, output.stderr].concat();
        (output.status.success(), String::from_utf8_lossy(&printed).into_owned())
    }

    fn in_bin(home: &Path) -> usize {
        std::fs::read_dir(home.join(".local/bin")).map_or(0, Iterator::count)
    }

    #[test]
    fn the_chip_picks_the_file() {
        assert_eq!(Chip::of("1\n"), Chip::AppleSilicon);
        assert_eq!(Chip::of("0"), Chip::Intel);
        assert_eq!(Chip::of(""), Chip::Intel, "an Intel Mac doesn't know the name");
        assert!(script(Chip::AppleSilicon, &GITHUB).contains("gh_${version}_macOS_arm64.zip"));
        assert!(script(Chip::Intel, &GITHUB).contains("gh_${version}_macOS_amd64.zip"));
    }

    #[test]
    fn a_release_that_checks_out_is_installed() {
        for chip in [Chip::AppleSilicon, Chip::Intel] {
            let folder = tempfile::tempdir().expect("a folder");
            let home = tempfile::tempdir().expect("a home");
            release(folder.path(), chip, str::to_owned);
            let (worked, printed) = run(folder.path(), home.path(), chip, APPLES);
            assert!(worked, "{printed}");
            assert!(printed.contains("Installed gh 9.9.9."), "{printed}");
            assert_eq!(in_bin(home.path()), 1, "gh and nothing else");
            assert_eq!(std::fs::read_dir(home.path()).expect("the home").count(), 1, "no shell's file");
        }
    }

    #[test]
    fn a_wrong_or_missing_checksum_installs_nothing() {
        // The first digit flipped, so the wrong sum is never the right one by chance.
        let wrongs: [fn(&str) -> String; 2] =
            [|sum| format!("{}{}", if sum.starts_with('0') { '1' } else { '0' }, &sum[1..]), |_| String::new()];
        for wrong in wrongs {
            let folder = tempfile::tempdir().expect("a folder");
            let home = tempfile::tempdir().expect("a home");
            release(folder.path(), Chip::Intel, wrong);
            let (worked, printed) = run(folder.path(), home.path(), Chip::Intel, APPLES);
            assert!(!worked && printed.contains("Checksum verification failed"), "{printed}");
            assert_eq!(in_bin(home.path()), 0);
        }
    }

    #[test]
    fn a_program_github_didnt_sign_is_not_installed() {
        let folder = tempfile::tempdir().expect("a folder");
        let home = tempfile::tempdir().expect("a home");
        release(folder.path(), Chip::Intel, str::to_owned);
        let (worked, printed) = run(folder.path(), home.path(), Chip::Intel, GITHUB.signed);
        assert!(!worked && printed.contains("not signed by GitHub"), "{printed}");
        assert_eq!(in_bin(home.path()), 0);
    }

    #[test]
    fn a_gh_that_is_there_stays() {
        let folder = tempfile::tempdir().expect("a folder");
        let home = tempfile::tempdir().expect("a home");
        release(folder.path(), Chip::Intel, str::to_owned);
        let theirs = home.path().join(".local/bin/gh");
        std::fs::create_dir_all(home.path().join(".local/bin")).expect("a folder");
        std::fs::write(&theirs, "theirs").expect("their gh");
        let (worked, printed) = run(folder.path(), home.path(), Chip::Intel, APPLES);
        assert!(!worked && printed.contains("already"), "{printed}");
        assert_eq!(std::fs::read_to_string(theirs).expect("their gh"), "theirs");
    }

    #[test]
    fn signing_in_leaves_a_credential_helper_alone() {
        use std::os::unix::fs::PermissionsExt as _;
        let runs = |config: &str| {
            let home = tempfile::tempdir().expect("a home");
            std::fs::write(home.path().join(".gitconfig"), config).expect("a config");
            let gh = home.path().join("gh");
            std::fs::write(&gh, "#!/bin/sh\necho \"$GH_PROMPT_DISABLED $1 $2\" >> \"$HOME/ran\"\n").expect("a gh");
            std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).expect("it runs");
            let path = format!("{}:/usr/bin:/bin", home.path().display());
            let status = Command::new("/bin/zsh")
                .args(["-fc", SIGN_IN])
                .env("HOME", home.path())
                .env("PATH", path)
                .env_remove("GIT_CONFIG_GLOBAL")
                .status();
            assert!(status.expect("a shell runs").success());
            std::fs::read_to_string(home.path().join("ran")).expect("gh ran")
        };
        assert_eq!(runs(""), "1 auth login\n auth setup-git\n");
        assert_eq!(runs("[credential]\n\thelper = osxkeychain\n"), "1 auth login\n auth setup-git\n");
        assert_eq!(runs("[credential \"https://github.com\"]\n\thelper = theirs\n"), "1 auth login\n");
    }
}
