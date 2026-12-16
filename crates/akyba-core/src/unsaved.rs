//! What Akyba asks before files with unsaved changes close: one question, however many they are.

/// How many files a question names before it counts the rest.
const NAMED: usize = 4;

/// The question for the files called `names`, and what's at stake under it.
pub fn question(names: &[String]) -> (String, String) {
    match names {
        [name] => (format!("Save the changes to {name}?"), "They're lost if you don't save them.".to_owned()),
        names => {
            let shown = names.iter().take(NAMED).cloned().collect::<Vec<_>>().join(", ");
            let more = match names.len().saturating_sub(NAMED) {
                0 => String::new(),
                rest => format!(" and {rest} more"),
            };
            (
                format!("Save the changes to {} files?", names.len()),
                format!("{shown}{more}. Their changes are lost if you don't save them."),
            )
        }
    }
}

/// Why a file couldn't be written, in macOS's words without its number: "Permission denied".
pub fn reason(error: &std::io::Error) -> String {
    let said = error.to_string();
    said.split(" (os error").next().unwrap_or(&said).to_owned()
}

/// Which file is in front once the one at `closed` is gone, `left` still open: the same one, or
/// when it was the one that closed, the next, or the last.
pub fn front_after(front: usize, closed: usize, left: usize) -> usize {
    let front = if closed < front { front - 1 } else { front };
    front.min(left.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(names: &[&str]) -> (String, String) {
        question(&names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn one_file_is_named_and_several_are_counted() {
        assert_eq!(ask(&["tour.rs"]).0, "Save the changes to tour.rs?");
        let (title, stake) = ask(&["tour.rs", "area.rs"]);
        assert_eq!(title, "Save the changes to 2 files?");
        assert_eq!(stake, "tour.rs, area.rs. Their changes are lost if you don't save them.");
        let (title, stake) = ask(&["a", "b", "c", "d", "e", "f"]);
        assert_eq!(title, "Save the changes to 6 files?");
        assert!(stake.starts_with("a, b, c, d and 2 more. "), "{stake}");
    }

    #[test]
    fn a_failed_save_says_why_without_a_number() {
        assert_eq!(reason(&std::io::Error::from_raw_os_error(13)), "Permission denied");
        assert_eq!(reason(&std::io::Error::other("the disk is full")), "the disk is full");
    }

    #[test]
    fn closing_a_file_keeps_the_one_in_front() {
        // One before it, the one in front, the last one while in front, and the only one.
        assert_eq!(front_after(2, 0, 2), 1);
        assert_eq!(front_after(1, 1, 2), 1);
        assert_eq!(front_after(2, 2, 2), 1);
        assert_eq!(front_after(0, 2, 2), 0);
        assert_eq!(front_after(0, 0, 0), 0);
    }
}
