//! The design system's rules, checked over the app's code: sizes, spacing and corners come from
//! the tokens, and no view asks which theme is on. `chrome/` (the components) and `theme.rs`
//! (where tokens meet GPUI) draw the shapes themselves, so they may write a pixel where a shape
//! needs one. Anywhere else, a value off the scale says why on its line, after `// off-scale:`.

use std::path::Path;

/// Every line of the app's code, with its file and line number. Files in folders count too, so a
/// file moved into one doesn't slip out of the rules; they're named by their path under `src`
/// (`chrome/primitives/button.rs`), so two files of one name in different folders never mix.
fn lines() -> Vec<(String, usize, String)> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut lines = Vec::new();
    read_folder(&source, &source, &mut lines);
    lines
}

fn read_folder(source: &Path, folder: &Path, lines: &mut Vec<(String, usize, String)>) {
    for entry in std::fs::read_dir(folder).expect("the app's source") {
        let path = entry.expect("a source file").path();
        if path.is_dir() {
            read_folder(source, &path, lines);
            continue;
        }
        if path.extension().is_none_or(|extension| extension != "rs") {
            continue;
        }
        let name = path.strip_prefix(source).expect("a file under src").to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&path).expect("a readable source file");
        for (index, line) in text.lines().enumerate() {
            lines.push((name.clone(), index + 1, line.to_owned()));
        }
    }
}

/// Whether `line` writes a number straight into `call`, as in `.text_size(px(13.))`.
fn writes_a_number(line: &str, call: &str) -> bool {
    writes_a_number_then(line, call, "))")
}

/// Whether `line` writes a number into `call` that `end` follows, as in `overlay(0.3)`.
fn writes_a_number_then(line: &str, call: &str, end: &str) -> bool {
    line.match_indices(call).any(|(at, _)| {
        let rest = &line[at + call.len()..];
        let rest = rest.strip_prefix('-').unwrap_or(rest);
        let number: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        !number.is_empty() && rest[number.len()..].starts_with(end)
    })
}

fn breaks(rule: impl Fn(&str, &str) -> bool) -> Vec<String> {
    lines()
        .into_iter()
        .filter(|(file, _, line)| {
            let code = line.split("//").next().unwrap_or_default();
            !line.contains("// off-scale:") && rule(file, code)
        })
        .map(|(file, number, line)| format!("{file}:{number}: {}", line.trim()))
        .collect()
}

/// Whether `file` holds the components, which draw the shapes and name the greys themselves.
fn in_chrome(file: &str) -> bool {
    file.starts_with("chrome/")
}

/// A file's name without its folders, for the rules about one kind of file wherever it is.
fn file_name(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file)
}

fn draws_shapes(file: &str) -> bool {
    in_chrome(file) || file == "theme.rs"
}

#[test]
fn text_sizes_come_from_the_type_scale() {
    let found = breaks(|_, line| writes_a_number(line, ".text_size(px("));
    assert!(found.is_empty(), "write `.text_scale(text::…)` instead:\n{}", found.join("\n"));
}

#[test]
fn spacing_comes_from_the_spacing_scale() {
    let calls = ["p", "px", "py", "pt", "pb", "pl", "pr", "m", "mx", "my", "mt", "mb", "ml", "mr", "gap"];
    let found = breaks(|file, line| {
        !draws_shapes(file) && calls.iter().any(|call| writes_a_number(line, &format!(".{call}(px(")))
    });
    assert!(found.is_empty(), "write `len(space::…)`, or say why on the line:\n{}", found.join("\n"));
}

#[test]
fn corners_come_from_the_theme() {
    let found = breaks(|file, line| {
        !draws_shapes(file) && (writes_a_number(line, ".rounded(px(") || line.contains(".rounded_full()"))
    });
    assert!(found.is_empty(), "write `theme::corner(radius::…)`, or `chrome::pill` for a dot:\n{}", found.join("\n"));
}

#[test]
fn line_heights_come_from_the_type_scale() {
    let found = breaks(|file, line| !draws_shapes(file) && writes_a_number(line, ".line_height(px("));
    assert!(found.is_empty(), "write `px(text::….line_height)`:\n{}", found.join("\n"));
}

#[test]
fn icons_come_in_the_icon_sizes() {
    // `icon(name, 13., …)`: a number straight after the name.
    let found = breaks(|_, line| {
        line.match_indices("icon(").any(|(at, _)| {
            let rest = &line[at..];
            rest.split_once(", ").is_some_and(|(_, size)| size.starts_with(|c: char| c.is_ascii_digit()))
        })
    });
    assert!(found.is_empty(), "write `icon::SM` (or XS, MD, LG):\n{}", found.join("\n"));
}

#[test]
fn fills_and_strokes_come_in_the_tones() {
    let found = breaks(|file, line| file != "theme.rs" && writes_a_number_then(line, "overlay(", ")"));
    assert!(found.is_empty(), "write `theme::tone(tone::…)`:\n{}", found.join("\n"));
}

#[test]
fn every_line_is_one_of_the_three_greys() {
    // A stroke is `chrome::line::inside()`, `card()` or `control()` (or a state's colour): no
    // line picks a tone of its own. chrome/ names the three.
    let strokes = ["border_color(theme::tone(", "surface(theme::tone(", ".bg(theme::separator())"];
    let found =
        breaks(|file, line| !in_chrome(file) && strokes.iter().any(|stroke| line.replace(' ', "").contains(stroke)));
    assert!(found.is_empty(), "write `chrome::line::inside()`, `card()` or `control()`:\n{}", found.join("\n"));
}

#[test]
fn colours_come_from_the_tokens() {
    // White, black or a colour written out: a view says which token it means instead.
    let raw = ["gpui_kit::white()", "gpui_kit::black()", "gpui_kit::hsla(", "gpui_kit::rgb(", "rgba(0x"];
    let found = breaks(|file, line| !draws_shapes(file) && raw.iter().any(|colour| line.contains(colour)));
    assert!(found.is_empty(), "write `theme::color(color::…)` or `theme::tone(tone::…)`:\n{}", found.join("\n"));
}

#[test]
fn a_lists_names_and_quiet_words_have_one_colour() {
    // A view never picks the greys itself: `chrome::row_name` leads a row, `chrome::row_quiet`
    // steps back in it. Both, and the two inks they choose between, are named in chrome/ alone.
    let picks = ["color::INK_QUIET", "{ color::INK } else { color::INK_BODY }"];
    let found = breaks(|file, line| !in_chrome(file) && picks.iter().any(|pick| line.contains(pick)));
    assert!(found.is_empty(), "write `chrome::row_name()` or `chrome::row_quiet()`:\n{}", found.join("\n"));
    // Every list's rows are named by it.
    let lists = [
        "files_view.rs",
        "changes_view.rs",
        "tickets_view.rs",
        "ticket_picker.rs",
        "pull_requests_view.rs",
        "sessions_view.rs",
        "history_view.rs",
        "routines_view.rs",
        "worktrees_view.rs",
        "cleanup_view.rs",
        "queue_view.rs",
        "clone_view.rs",
        "palette.rs",
        "menu.rs",
    ];
    let lines = lines();
    let without: Vec<&str> = lists
        .into_iter()
        .filter(|list| {
            !lines.iter().any(|(file, _, line)| file_name(file) == *list && line.contains("chrome::row_name("))
        })
        .collect();
    assert!(without.is_empty(), "these lists name their rows without `chrome::row_name`: {without:?}");
}

#[test]
fn no_view_asks_which_theme_is_on() {
    // A component reads the theme's description (`chrome::look()`); it never compares names.
    let found =
        breaks(|_, line| line.contains("look().id") || line.contains("\"cyberdeck\"") || line.contains("cyberdeck()"));
    assert!(found.is_empty(), "ask `chrome::look()` for the version to draw:\n{}", found.join("\n"));
}

#[test]
fn menu_lines_are_filled_never_outlined() {
    // Every menu, submenu, dropdown and search list draws its lines with `chrome::menu_row` in a
    // `chrome::menu_list`: a fill running the list's width, never an outline round the line under
    // the pointer or the one picked. Outlines (`hover_outline`, `selection`) are for buttons, fields
    // and tracks, drawn in chrome/ alone, and never inside its menu components or a list's row
    // (`list_item`: Settings' sections, the automations).
    let outlines = ["hover_outline(", "selection()"];
    let by_views = breaks(|file, line| !in_chrome(file) && outlines.iter().any(|outline| line.contains(outline)));
    assert!(
        by_views.is_empty(),
        "a line in a list or menu takes `chrome::menu_row`, not an outline:\n{}",
        by_views.join("\n")
    );
    let menu_parts =
        ["fn menu_", "fn dropdown_row", "fn dropdown_list", "fn field_list", "fn picked_fill", "fn list_item"];
    let mut part = String::new();
    let mut in_components = Vec::new();
    for (file, number, line) in lines().into_iter().filter(|(file, _, _)| in_chrome(file)) {
        let trimmed = line.trim_start();
        if trimmed.starts_with("pub fn ") || trimmed.starts_with("fn ") {
            part = trimmed.to_owned();
        }
        let in_menu = menu_parts.iter().any(|name| part.contains(name));
        let draws_an_outline = outlines.iter().any(|outline| line.contains(outline)) || line.contains(".border_1()");
        if in_menu && draws_an_outline {
            in_components.push(format!("{file}:{number}: {}", line.trim()));
        }
    }
    assert!(in_components.is_empty(), "the menu components draw fills, not outlines:\n{}", in_components.join("\n"));
    // The menus' own file draws no line of its own: each goes through `chrome::menu_row`.
    let by_hand = breaks(|file, line| {
        file == "shell/menu.rs"
            && (line.contains(".hover(") || line.contains(".rounded(theme::corner(radius::RADIUS_SM))"))
    });
    assert!(by_hand.is_empty(), "draw a menu's line with `chrome::menu_row`:\n{}", by_hand.join("\n"));
}

#[test]
fn the_review_page_draws_its_controls_with_chrome() {
    // The Review page's buttons, folds, chip and rows are chrome's (`quiet_button`, `quiet_toggle`,
    // `quiet_menu_button`, `fold_line`, `list_item`): a hand-drawn one drifts from the rest in its
    // padding, size or what lights under the pointer. Whatever lights under the pointer there, chrome
    // draws.
    let review = ["review/view.rs", "review/diff.rs", "review/send.rs", "workspace/review.rs"];
    let found = breaks(|file, line| review.contains(&file) && line.contains(".hover("));
    assert!(found.is_empty(), "draw the control with a chrome component:\n{}", found.join("\n"));
}

#[test]
fn fields_have_no_outline_when_focused() {
    // A field and a text area are a quiet fill, and the caret says where the keys go: no outline
    // round the one you type in (red only for one that's wrong). gpui-kit's own fields draw one,
    // so views take `chrome::input`, `chrome::search_field` or `chrome::text_area`, or turn the
    // library's look off on the line itself.
    let lines = lines();
    let found: Vec<String> = lines
        .iter()
        .enumerate()
        .filter(|(_, (file, _, line))| {
            !in_chrome(file) && (line.contains("Input::new(") || line.contains("Textarea::new("))
        })
        // The library's look turned off in the same call, on its line or the few after it.
        .filter(|(at, _)| {
            !lines[*at..lines.len().min(at + 4)].iter().any(|(_, _, line)| line.contains(".appearance(false)"))
        })
        .map(|(_, (file, number, line))| format!("{file}:{number}: {}", line.trim()))
        .collect();
    assert!(found.is_empty(), "write `chrome::input` or `chrome::text_area`:\n{}", found.join("\n"));
}

#[test]
fn one_small_heading() {
    // A part of a list is headed by `chrome::heading`: one size, one grey, one spacing. A view
    // that writes capitals itself in the heading's size is drawing its own.
    let lines = lines();
    let found: Vec<String> = lines
        .iter()
        .enumerate()
        .filter(|(_, (file, _, line))| !in_chrome(file) && line.contains(".to_uppercase()"))
        .filter(|(at, _)| lines[at.saturating_sub(6)..*at].iter().any(|(_, _, line)| line.contains("text::MICRO")))
        .map(|(_, (file, number, line))| format!("{file}:{number}: {}", line.trim()))
        .collect();
    assert!(found.is_empty(), "write `chrome::heading`:\n{}", found.join("\n"));
}
