//! Undo and redo for what's done to files in the file tree: a file or folder made, renamed or moved,
//! or moved to the Trash. Each step is undone by its reverse (a move back, a restore from where the
//! Trash put it, a new file moved to the Trash), and only while the disk still looks as the step
//! left it: what was there is still there, and nothing has taken its old place. Otherwise the step
//! says why it can't, and nothing is touched.
//!
//! Applying a step touches the disk: the app runs it off the main thread. Trashing is the
//! platform's, so it's passed in (`Trash`).

use std::path::{Path, PathBuf};

/// How many steps are kept to undo.
const KEPT: usize = 100;

/// Moves a file or folder to the Trash and answers where it went.
pub type Trash<'a> = &'a dyn Fn(&Path) -> Result<PathBuf, String>;

/// One thing done to a file or folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Renamed, or moved into another folder.
    Moved { from: PathBuf, to: PathBuf },
    /// Made, as an empty file or folder; `trashed` is where undoing it put it.
    Made { path: PathBuf, folder: bool, trashed: Option<PathBuf> },
    /// Moved to the Trash, and where the Trash put it.
    Trashed { path: PathBuf, at: PathBuf },
}

/// What one action did: several files moved or trashed at once are one step.
pub type Step = Vec<Change>;

/// The steps to undo, newest last, and those undone that can be redone.
#[derive(Debug, Default)]
pub struct History {
    done: Vec<Step>,
    undone: Vec<Step>,
}

impl History {
    /// Notes a step just done: it can be undone, and what was undone can't be redone any more.
    pub fn record(&mut self, step: Step) {
        if step.is_empty() {
            return;
        }
        self.done.push(step);
        let extra = self.done.len().saturating_sub(KEPT);
        self.done.drain(..extra);
        self.undone.clear();
    }

    /// The step to undo, taken off the list; `undid` puts it back as one to redo once it's done.
    pub fn take_undo(&mut self) -> Option<Step> {
        self.done.pop()
    }

    /// The step to redo, taken off the list; `redid` puts it back as one to undo once it's done.
    pub fn take_redo(&mut self) -> Option<Step> {
        self.undone.pop()
    }

    /// A step undone, as `undo` answered it: it can be redone.
    pub fn undid(&mut self, step: Step) {
        self.undone.push(step);
    }

    /// A step redone, as `redo` answered it: it can be undone again.
    pub fn redid(&mut self, step: Step) {
        self.done.push(step);
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }
}

fn name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// Whether something, even a link that leads nowhere, is at `path`.
fn there(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Moves `from` back to `to`, when `from` is still there and nothing has taken `to`.
fn move_back(from: &Path, to: &Path) -> Result<(), String> {
    if !there(from) {
        return Err(format!("{} isn't where it was left any more", name(from)));
    }
    if there(to) {
        return Err(format!("{} is there again", to.display()));
    }
    std::fs::rename(from, to).map_err(|error| format!("{} can't be moved back: {error}", name(from)))
}

/// Whether a file or folder made empty is still as it was made: nothing written in it since.
fn untouched(path: &Path, folder: bool) -> Result<(), String> {
    let empty = if folder {
        std::fs::read_dir(path).map(|mut entries| entries.next().is_none())
    } else {
        std::fs::metadata(path).map(|meta| meta.is_file() && meta.len() == 0)
    };
    match empty {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!("{} has changed since it was made", name(path))),
        Err(_) => Err(format!("{} isn't there any more", name(path))),
    }
}

/// Checks a change can be undone as the disk is now, without touching it.
fn check_undo(change: &Change) -> Result<(), String> {
    match change {
        Change::Moved { from, to } => {
            if !there(to) {
                return Err(format!("{} isn't where it was left any more", name(to)));
            }
            if there(from) {
                return Err(format!("{} is there again", from.display()));
            }
            Ok(())
        }
        Change::Made { path, folder, .. } => untouched(path, *folder),
        Change::Trashed { path, at } => {
            if !there(at) {
                return Err(format!("{} isn't in the Trash any more", name(path)));
            }
            if there(path) {
                return Err(format!("{} is there again", path.display()));
            }
            Ok(())
        }
    }
}

/// Checks a change can be redone as the disk is now.
fn check_redo(change: &Change) -> Result<(), String> {
    match change {
        Change::Moved { from, to } => check_undo(&Change::Moved { from: to.clone(), to: from.clone() }),
        Change::Made { path, trashed, .. } => match trashed {
            Some(at) if !there(at) => Err(format!("{} isn't in the Trash any more", name(path))),
            _ if there(path) => Err(format!("{} is there again", path.display())),
            _ => Ok(()),
        },
        Change::Trashed { path, .. } => {
            if there(path) {
                Ok(())
            } else {
                Err(format!("{} isn't there any more", name(path)))
            }
        }
    }
}

/// Undoes `step`, its changes newest first, and answers it as it can be redone (where the Trash
/// put what undoing moved there). Every change is checked first, so a step that can't be undone
/// leaves the disk as it was.
pub fn undo(step: &[Change], trash: Trash) -> Result<Step, String> {
    for change in step {
        check_undo(change)?;
    }
    let mut undone = Vec::with_capacity(step.len());
    for change in step.iter().rev() {
        undone.push(match change {
            Change::Moved { from, to } => {
                move_back(to, from)?;
                change.clone()
            }
            Change::Made { path, folder, .. } => {
                let at = trash(path)?;
                Change::Made { path: path.clone(), folder: *folder, trashed: Some(at) }
            }
            Change::Trashed { path, at } => {
                move_back(at, path)?;
                change.clone()
            }
        });
    }
    undone.reverse();
    Ok(undone)
}

/// Does `step` again after it was undone, oldest first, and answers it as it can be undone.
pub fn redo(step: &[Change], trash: Trash) -> Result<Step, String> {
    for change in step {
        check_redo(change)?;
    }
    let mut redone = Vec::with_capacity(step.len());
    for change in step {
        redone.push(match change {
            Change::Moved { from, to } => {
                move_back(from, to)?;
                change.clone()
            }
            Change::Made { path, folder, trashed } => {
                match trashed {
                    Some(at) => move_back(at, path)?,
                    None if *folder => std::fs::create_dir_all(path).map_err(|error| error.to_string())?,
                    None => std::fs::write(path, "").map_err(|error| error.to_string())?,
                }
                Change::Made { path: path.clone(), folder: *folder, trashed: None }
            }
            Change::Trashed { path, .. } => Change::Trashed { path: path.clone(), at: trash(path)? },
        });
    }
    Ok(redone)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// A project and a Trash beside it, which takes what's trashed by its name.
    fn place() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (project, bin) = (dir.path().join("acme-web"), dir.path().join("Trash"));
        fs::create_dir_all(project.join("src")).expect("a folder");
        fs::create_dir_all(&bin).expect("a folder");
        fs::write(project.join("notes.md"), "# Notes").expect("a file");
        (dir, project, bin)
    }

    fn trash_into(bin: &Path) -> impl Fn(&Path) -> Result<PathBuf, String> + '_ {
        move |path: &Path| {
            let at = bin.join(path.file_name().expect("a name"));
            fs::rename(path, &at).map_err(|error| error.to_string())?;
            Ok(at)
        }
    }

    #[test]
    fn a_rename_is_undone_and_redone() {
        let (_dir, project, bin) = place();
        let (from, to) = (project.join("notes.md"), project.join("readme.md"));
        fs::rename(&from, &to).expect("renamed");
        let mut history = History::default();
        history.record(vec![Change::Moved { from: from.clone(), to: to.clone() }]);
        let step = history.take_undo().expect("a step to undo");
        history.undid(undo(&step, &trash_into(&bin)).expect("undone"));
        assert!(from.exists() && !to.exists());
        let step = history.take_redo().expect("a step to redo");
        history.redid(redo(&step, &trash_into(&bin)).expect("redone"));
        assert!(!from.exists() && to.exists());
        assert!(history.can_undo() && !history.can_redo());
    }

    #[test]
    fn several_moved_at_once_come_back_together() {
        let (_dir, project, bin) = place();
        fs::write(project.join("todo.md"), "").expect("a file");
        let moved: Step = ["notes.md", "todo.md"]
            .iter()
            .map(|file| {
                let (from, to) = (project.join(file), project.join("src").join(file));
                fs::rename(&from, &to).expect("moved");
                Change::Moved { from, to }
            })
            .collect();
        undo(&moved, &trash_into(&bin)).expect("undone");
        assert!(project.join("notes.md").exists() && project.join("todo.md").exists());
        assert!(!project.join("src/notes.md").exists());
    }

    #[test]
    fn a_file_back_from_the_trash_and_trashed_again() {
        let (_dir, project, bin) = place();
        let path = project.join("notes.md");
        let at = trash_into(&bin)(&path).expect("trashed");
        let step = vec![Change::Trashed { path: path.clone(), at }];
        let undone = undo(&step, &trash_into(&bin)).expect("restored");
        assert_eq!(fs::read_to_string(&path).expect("back"), "# Notes");
        let redone = redo(&undone, &trash_into(&bin)).expect("trashed again");
        assert!(!path.exists());
        let Change::Trashed { at, .. } = &redone[0] else { panic!("still a trashing") };
        assert!(at.exists(), "the step knows where the Trash put it this time");
    }

    #[test]
    fn a_new_file_goes_to_the_trash_only_while_it_is_empty() {
        let (_dir, project, bin) = place();
        let path = project.join("new.md");
        fs::write(&path, "").expect("made");
        let step = vec![Change::Made { path: path.clone(), folder: false, trashed: None }];
        fs::write(&path, "written since").expect("written");
        let why = undo(&step, &trash_into(&bin)).expect_err("it changed since");
        assert!(why.contains("changed since"), "{why}");
        assert!(path.exists(), "nothing touched");
        fs::write(&path, "").expect("emptied");
        let undone = undo(&step, &trash_into(&bin)).expect("trashed");
        assert!(!path.exists());
        redo(&undone, &trash_into(&bin)).expect("back from the Trash");
        assert!(path.exists());
    }

    #[test]
    fn says_why_when_the_disk_moved_on_and_touches_nothing() {
        let (_dir, project, bin) = place();
        let (from, to) = (project.join("notes.md"), project.join("readme.md"));
        fs::rename(&from, &to).expect("renamed");
        // Something new took the old name since.
        fs::write(&from, "new").expect("a new file");
        let why = undo(&[Change::Moved { from: from.clone(), to: to.clone() }], &trash_into(&bin)).expect_err("taken");
        assert!(why.contains("is there again"), "{why}");
        assert_eq!(fs::read_to_string(&from).expect("kept"), "new");
        assert!(to.exists());
        // And one that's gone can't come back.
        fs::remove_file(&to).expect("removed");
        fs::remove_file(&from).expect("removed");
        let why = undo(&[Change::Moved { from, to }], &trash_into(&bin)).expect_err("gone");
        assert!(why.contains("isn't where it was left"), "{why}");
    }

    #[test]
    fn a_new_step_ends_what_could_be_redone() {
        let mut history = History::default();
        let step = |name: &str| vec![Change::Moved { from: PathBuf::from(name), to: PathBuf::from("x") }];
        history.record(step("a"));
        let undone = history.take_undo().expect("a step");
        history.undid(undone);
        assert!(history.can_redo());
        history.record(step("b"));
        assert!(!history.can_redo());
        history.record(Vec::new());
        assert_eq!(history.take_undo(), Some(step("b")));
        assert_eq!(history.take_undo(), None);
    }
}
