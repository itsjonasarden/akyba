//! The list of a review's files, as the Mac's sidebar and the iPhone both draw it: the code flat and
//! sorted by path, each row with its tick; then the tests and the generated files, each folded
//! under a header that sums them, as neither is counted in what's left to read. The counts at a
//! row's end are written here too, so every row's two columns hold the same width of figures.

use std::collections::BTreeMap;

use super::model::{FileKind, ReviewFile};

/// A group of files at the bottom of the list, left out of what's left to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    Tests,
    Generated,
}

impl Group {
    /// The groups, in the order they sit at the bottom of the list.
    pub const ALL: [Self; 2] = [Self::Tests, Self::Generated];

    /// Its header's name.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Tests => "Tests",
            Self::Generated => "Generated",
        }
    }

    /// The group a kind of file goes in; none for code, which leads the list. A lock file is made by
    /// a tool, so it's read as generated.
    #[must_use]
    pub fn of(kind: FileKind) -> Option<Self> {
        match kind {
            FileKind::Code => None,
            FileKind::Test => Some(Self::Tests),
            FileKind::Generated | FileKind::Lockfile => Some(Self::Generated),
        }
    }
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row<'a> {
    /// A file. `quiet` for a file in a group: faint, with no tick.
    File { file: &'a ReviewFile, quiet: bool },
    /// A group's header: how many files, what they add and remove together, and whether they show.
    Group { group: Group, files: usize, added: usize, removed: usize, open: bool },
}

/// The files in the list's order, folded or not: the code sorted by path, then each group's files
/// sorted by path. The first is what a review without a guide opens on.
#[must_use]
pub fn order(files: &[ReviewFile]) -> Vec<&ReviewFile> {
    let mut ordered: Vec<&ReviewFile> = files.iter().collect();
    // By path without regard to case, as a person reads a list; the exact path breaks a tie, so the
    // order never depends on the patch's.
    ordered.sort_by(|a, b| {
        Group::of(a.kind)
            .cmp(&Group::of(b.kind))
            .then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase()))
            .then_with(|| a.path.cmp(&b.path))
    });
    ordered
}

/// The rows of the list. `opened` holds the groups a person opened or closed; the rest are closed,
/// unless the tests and generated files are all that changed, when they're what there is to read.
#[must_use]
pub fn rows<'a>(files: &'a [ReviewFile], opened: &BTreeMap<Group, bool>) -> Vec<Row<'a>> {
    let ordered = order(files);
    let only_groups = !files.iter().any(|file| file.kind.counted());
    let mut rows: Vec<Row<'a>> =
        ordered.iter().take_while(|file| file.kind.counted()).map(|file| Row::File { file, quiet: false }).collect();
    for group in Group::ALL {
        let members: Vec<&ReviewFile> =
            ordered.iter().copied().filter(|file| Group::of(file.kind) == Some(group)).collect();
        if members.is_empty() {
            continue;
        }
        let open = opened.get(&group).copied().unwrap_or(only_groups);
        rows.push(Row::Group {
            group,
            files: members.len(),
            added: members.iter().map(|file| file.added).sum(),
            removed: members.iter().map(|file| file.removed).sum(),
            open,
        });
        if open {
            rows.extend(members.into_iter().map(|file| Row::File { file, quiet: true }));
        }
    }
    rows
}

/// The most characters a count at a row's end takes: its sign and five more, "+9999" up to
/// "+1000k", so the columns are sized for that and every row's figures end on one edge.
pub const COUNT_WIDTH: u8 = 6;

/// A number of lines as a row shows it: whole up to 9999, then in thousands, "12k", so it fits its
/// column.
#[must_use]
pub fn figure(lines: usize) -> String {
    if lines >= 10_000 { format!("{}k", (lines + 500) / 1000) } else { lines.to_string() }
}

/// Lines added, as a row shows them: "+412", or a bare "0" for none.
#[must_use]
pub fn added(lines: usize) -> String {
    if lines == 0 { "0".to_owned() } else { format!("+{}", figure(lines)) }
}

/// Lines removed, as a row shows them: "−88" with a true minus, or a bare "0" for none.
#[must_use]
pub fn removed(lines: usize) -> String {
    if lines == 0 { "0".to_owned() } else { format!("−{}", figure(lines)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::FileStatus;

    fn file(path: &str, kind: FileKind, added: usize, removed: usize) -> ReviewFile {
        ReviewFile {
            path: path.to_owned(),
            moved_from: None,
            kind,
            added,
            removed,
            status: FileStatus::Modified,
            reviewed: false,
        }
    }

    /// What a row says, to compare whole lists by hand.
    fn said(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::File { file, quiet } => format!("{}{}", if *quiet { "  " } else { "" }, file.path),
                Row::Group { group, files, added, removed, open } => {
                    format!("{} {files} +{added} -{removed}{}", group.label(), if *open { " open" } else { "" })
                }
            })
            .collect()
    }

    #[test]
    fn code_is_sorted_by_path_and_tests_and_generated_fold_below_it() {
        let files = [
            file("src/b/zeta.ts", FileKind::Code, 1, 0),
            file("pnpm-lock.yaml", FileKind::Lockfile, 13_874, 9620),
            file("src/b/zeta.test.ts", FileKind::Test, 77, 31),
            file("Scripts/check.ts", FileKind::Code, 64, 9),
            file("src/a/Alpha.ts", FileKind::Code, 3, 1),
            file("dist/schema.d.ts", FileKind::Generated, 318, 96),
            file("src/a/alpha.test.ts", FileKind::Test, 540, 0),
        ];
        // Closed by default while there's code to read; sorted without regard to case.
        assert_eq!(
            said(&rows(&files, &BTreeMap::new())),
            ["Scripts/check.ts", "src/a/Alpha.ts", "src/b/zeta.ts", "Tests 2 +617 -31", "Generated 2 +14192 -9716",]
        );
        // A group a person opened shows its files, faint, under its header; the other stays closed.
        let opened = BTreeMap::from([(Group::Tests, true)]);
        assert_eq!(
            said(&rows(&files, &opened))[3..],
            ["Tests 2 +617 -31 open", "  src/a/alpha.test.ts", "  src/b/zeta.test.ts", "Generated 2 +14192 -9716"]
        );
        // The order a review opens on runs through the groups, folded or not.
        assert_eq!(order(&files).last().map(|file| file.path.as_str()), Some("pnpm-lock.yaml"));
    }

    #[test]
    fn groups_open_when_they_are_all_that_changed() {
        let files = [file("tests/upload.test.ts", FileKind::Test, 2, 0), file("Cargo.lock", FileKind::Lockfile, 4, 4)];
        assert_eq!(
            said(&rows(&files, &BTreeMap::new())),
            ["Tests 1 +2 -0 open", "  tests/upload.test.ts", "Generated 1 +4 -4 open", "  Cargo.lock"]
        );
        // Closing one holds.
        let closed = BTreeMap::from([(Group::Generated, false)]);
        assert_eq!(said(&rows(&files, &closed))[2..], ["Generated 1 +4 -4"]);
        assert_eq!(said(&rows(&[], &BTreeMap::new())), Vec::<String>::new());
    }

    #[test]
    fn counts_fit_their_column() {
        assert_eq!(added(0), "0");
        assert_eq!(removed(0), "0");
        assert_eq!(added(412), "+412");
        assert_eq!(removed(88), "−88");
        assert_eq!(added(9999), "+9999");
        assert_eq!(added(10_000), "+10k");
        assert_eq!(added(10_499), "+10k");
        assert_eq!(added(10_500), "+11k");
        assert_eq!(added(13_874), "+14k");
        assert_eq!(removed(999_499), "−999k");
        for lines in [0, 7, 9999, 10_000, 99_999, 999_999] {
            assert!(added(lines).chars().count() <= usize::from(COUNT_WIDTH), "{lines} overflows");
        }
    }
}
