//! Which function, class or block a line is in, for the line a diff's hunk opens with and the
//! sticky line over it: the nearest line above that opens a function or a type and is indented less
//! than the line (or the line itself, when it opens one). It goes by indent and keywords, not by
//! parsing, so it works the same on every language and on code that doesn't compile yet; where it
//! finds nothing, the line is at the top of the file.

/// The languages it knows, as families that open functions alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Rust,
    /// TypeScript and JavaScript, with JSX.
    Script,
    Python,
    Go,
    Swift,
    Ruby,
    /// Java, Kotlin, Scala, C#.
    Jvm,
    /// C, C++, Objective-C.
    C,
    /// Anything else: every family's keywords.
    Other,
}

impl Family {
    /// The family of a file's extension or a language's name.
    fn of(language: &str) -> Self {
        match language.trim_start_matches('.').to_lowercase().as_str() {
            "rs" | "rust" => Self::Rust,
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts" | "typescript" | "javascript" | "vue"
            | "svelte" => Self::Script,
            "py" | "pyi" | "python" => Self::Python,
            "go" => Self::Go,
            "swift" => Self::Swift,
            "rb" | "rake" | "ruby" => Self::Ruby,
            "java" | "kt" | "kts" | "kotlin" | "scala" | "cs" | "csharp" => Self::Jvm,
            "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "m" | "mm" => Self::C,
            _ => Self::Other,
        }
    }

    /// The words that open a function or a type, after any modifiers.
    fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::Rust => &["fn", "impl", "trait", "mod", "struct", "enum", "union", "macro_rules!"],
            Self::Script => &["function", "function*", "class", "interface", "namespace", "module", "enum"],
            Self::Python => &["def", "class"],
            Self::Go => &["func", "type"],
            Self::Swift => {
                &["func", "class", "struct", "enum", "extension", "protocol", "actor", "init", "init?", "deinit"]
            }
            Self::Ruby => &["def", "class", "module"],
            Self::Jvm => &["class", "interface", "object", "enum", "fun", "record", "trait", "def", "namespace"],
            Self::C => &["class", "struct", "namespace", "enum", "union", "@interface", "@implementation"],
            Self::Other => &[
                "fn",
                "impl",
                "trait",
                "mod",
                "function",
                "class",
                "interface",
                "def",
                "func",
                "fun",
                "struct",
                "enum",
                "extension",
                "protocol",
                "module",
                "namespace",
                "object",
            ],
        }
    }

    /// Whether a method is written as its name and arguments alone (`name(a) {`), or a C-style
    /// return type and name (`int name(a)`).
    fn bare_methods(self) -> bool {
        matches!(self, Self::Script | Self::Jvm | Self::C | Self::Other)
    }
}

/// Words that may come before the keyword (`pub async fn`, `export default class`).
const MODIFIERS: [&str; 39] = [
    "pub",
    "async",
    "unsafe",
    "const",
    "extern",
    "default",
    "export",
    "static",
    "private",
    "public",
    "protected",
    "internal",
    "fileprivate",
    "open",
    "final",
    "override",
    "abstract",
    "virtual",
    "inline",
    "mutating",
    "nonmutating",
    "convenience",
    "required",
    "sealed",
    "data",
    "suspend",
    "inner",
    "operator",
    "infix",
    "tailrec",
    "synchronized",
    "native",
    "declare",
    "readonly",
    "partial",
    "lazy",
    "dynamic",
    "get",
    "set",
];

/// Words that open a block that isn't a function: `if (a) {` looks like `name(a) {`.
const CONTROL: [&str; 30] = [
    "if", "else", "for", "while", "switch", "match", "loop", "catch", "try", "do", "return", "case", "when", "guard",
    "defer", "unless", "until", "with", "elif", "except", "finally", "foreach", "select", "go", "new", "throw",
    "await", "yield", "using", "lock",
];

/// The line that opens the function, type or block around the one-based `line` of `text`, written in
/// `language` (a file's extension, or a language's name), trimmed. `None` at the top of the file.
#[must_use]
pub fn enclosing(text: &str, line: usize, language: &str) -> Option<String> {
    let family = Family::of(language);
    let lines: Vec<&str> = text.lines().collect();
    let at = line.checked_sub(1).filter(|at| *at < lines.len())?;
    if opens(lines[at].trim(), family) {
        return Some(lines[at].trim().to_owned());
    }
    // A blank line belongs with the code after it.
    let mut inside = lines[at..].iter().find(|line| !line.trim().is_empty()).map_or(0, |line| indent(line));
    for line in lines[..at].iter().rev() {
        let trimmed = line.trim();
        if inside == 0 {
            break;
        }
        if trimmed.is_empty() || indent(line) >= inside {
            continue;
        }
        if opens(trimmed, family) {
            return Some(trimmed.to_owned());
        }
        if continues(trimmed) {
            continue;
        }
        // A block that isn't a function (an `if`), or the end of one above (`}`): what's around it
        // is less indented still.
        inside = indent(line);
    }
    None
}

/// How far a line is indented, a tab as four spaces.
fn indent(line: &str) -> usize {
    line.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

/// Whether a line carries on what the one before it began rather than standing alone: the end of a
/// signature over several lines (`) -> Cart {`), a comment, a decorator.
fn continues(line: &str) -> bool {
    [")", "]", "->", "where", "//", "/*", "*", "#[", "@", "&&", "||", "."].iter().any(|start| line.starts_with(start))
        || (line.starts_with('#') && !line.starts_with("#define"))
}

/// Whether a trimmed line opens a function or a type in its family.
fn opens(line: &str, family: Family) -> bool {
    if line.is_empty() || line.starts_with('}') || line.ends_with(';') {
        return false;
    }
    let mut words = line.split_whitespace().peekable();
    while let Some(word) = words.peek() {
        let modifier = MODIFIERS.contains(word)
            || word.starts_with("pub(")
            || word.starts_with('"')
            || (word.starts_with('@') && !family.keywords().contains(word))
            || (word.starts_with('#') && family != Family::Python);
        if !modifier {
            break;
        }
        words.next();
    }
    let rest: Vec<&str> = words.collect();
    let Some(first) = rest.first() else { return false };
    let keyword = first.split(['(', '<', '{', ':']).next().unwrap_or(first);
    if family.keywords().contains(&keyword) || family.keywords().contains(first) {
        return true;
    }
    if CONTROL.contains(&keyword) {
        return false;
    }
    // A function held in a name (`const total = (cart) => {`, `onSave: async () => {`) opens one; one
    // passed to a call (`items.map((item) => {`) doesn't.
    if (family == Family::Script || family == Family::Other) && line.contains("=>") {
        let assigned = line.split("=>").next().is_some_and(|before| {
            let name = before.split('(').next().unwrap_or(before);
            name.contains('=') || name.contains(':')
        });
        return assigned && (line.ends_with('{') || line.ends_with('('));
    }
    family.bare_methods() && method(&rest, line)
}

/// Whether the words after the modifiers are a method's head: a name and its arguments, perhaps after a
/// return type, opening a block (or ending the line, the brace on the next one).
fn method(words: &[&str], line: &str) -> bool {
    let joined = words.join(" ");
    let Some(open) = joined.find('(') else { return false };
    let head = joined[..open].trim();
    if head.is_empty() || head.contains(['=', '.', ',', '"', '\'']) {
        return false;
    }
    let tokens: Vec<&str> = head.split_whitespace().collect();
    let Some(name) = tokens.last() else { return false };
    let named = name.chars().all(|c| c.is_alphanumeric() || "_:~*&<>$".contains(c));
    let ends_block = line.ends_with('{') || line.ends_with(')') || line.ends_with("const");
    named && ends_block && (tokens.len() >= 2 || line.ends_with('{'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(lines: &[&str], line: usize, language: &str) -> Option<String> {
        enclosing(&lines.join("\n"), line, language)
    }

    #[test]
    fn rust() {
        let code = [
            "use std::fmt;",
            "",
            "pub struct Cart {",
            "    items: Vec<Item>,",
            "}",
            "",
            "impl Cart {",
            "    pub fn total(&self) -> u32 {",
            "        let mut sum = 0;",
            "        for item in &self.items {",
            "            sum += item.price;",
            "        }",
            "        sum",
            "    }",
            "",
            "    fn long(",
            "        a: u8,",
            "    ) -> u8 {",
            "        a",
            "    }",
            "}",
        ];
        let total = Some("pub fn total(&self) -> u32 {".to_owned());
        assert_eq!(at(&code, 11, "rs"), total, "inside a loop");
        assert_eq!(at(&code, 13, "rs"), total, "after the loop");
        assert_eq!(at(&code, 8, "rs"), total, "its own first line");
        assert_eq!(at(&code, 4, "rs").as_deref(), Some("pub struct Cart {"));
        assert_eq!(at(&code, 19, "rust").as_deref(), Some("fn long("), "a signature over several lines");
        assert_eq!(at(&code, 15, "rs").as_deref(), Some("impl Cart {"), "between two methods");
        assert_eq!(at(&code, 1, "rs"), None, "the top of the file");
        assert_eq!(at(&code, 99, "rs"), None);
    }

    #[test]
    fn typescript_and_tsx() {
        let code = [
            "import { db } from \"./db\";",
            "",
            "export class Orders {",
            "  async load(id: string): Promise<Order> {",
            "    if (!id) {",
            "      throw new Error(\"no id\");",
            "    }",
            "    return db.find(id);",
            "  }",
            "}",
            "",
            "export const total = (items: Item[]) => {",
            "  return items.map((item) => {",
            "    return item.price;",
            "  });",
            "};",
        ];
        assert_eq!(at(&code, 6, "ts").as_deref(), Some("async load(id: string): Promise<Order> {"));
        assert_eq!(
            at(&code, 14, "ts").as_deref(),
            Some("export const total = (items: Item[]) => {"),
            "not the callback"
        );
        assert_eq!(at(&code, 1, "ts"), None);
        let page = [
            "export default function Page({ id }: Props) {",
            "  const [open, setOpen] = useState(false);",
            "  return (",
            "    <div>",
            "      <Button onClick={() => setOpen(true)} />",
            "    </div>",
            "  );",
            "}",
        ];
        assert_eq!(at(&page, 5, "tsx").as_deref(), Some("export default function Page({ id }: Props) {"));
    }

    #[test]
    fn python() {
        let code = [
            "import os",
            "",
            "class Cart:",
            "    def total(self):",
            "        sum = 0",
            "        for item in self.items:",
            "            sum += item.price",
            "        return sum",
            "",
            "@app.route(\"/cart\")",
            "def show():",
            "    return render()",
        ];
        assert_eq!(at(&code, 7, "py").as_deref(), Some("def total(self):"));
        assert_eq!(at(&code, 12, "py").as_deref(), Some("def show():"));
        assert_eq!(at(&code, 1, "python"), None);
    }

    #[test]
    fn go_and_swift() {
        let go = [
            "package cart",
            "",
            "func (c *Cart) Total() int {",
            "\tsum := 0",
            "\tfor _, item := range c.Items {",
            "\t\tsum += item.Price",
            "\t}",
            "\treturn sum",
            "}",
        ];
        assert_eq!(at(&go, 6, "go").as_deref(), Some("func (c *Cart) Total() int {"));
        let swift = [
            "import SwiftUI",
            "",
            "struct CartView: View {",
            "    @State private var open = false",
            "",
            "    private func total() -> Int {",
            "        guard !items.isEmpty else { return 0 }",
            "        return items.reduce(0) { $0 + $1.price }",
            "    }",
            "}",
        ];
        assert_eq!(at(&swift, 8, "swift").as_deref(), Some("private func total() -> Int {"));
        assert_eq!(at(&swift, 4, "swift").as_deref(), Some("struct CartView: View {"));
    }

    #[test]
    fn java_and_ruby() {
        let java = [
            "public class Orders {",
            "    @Override",
            "    public String toString() {",
            "        return name;",
            "    }",
            "}",
        ];
        assert_eq!(at(&java, 4, "java").as_deref(), Some("public String toString() {"));
        let ruby = ["class Cart", "  def total", "    items.sum(&:price)", "  end", "end"];
        assert_eq!(at(&ruby, 3, "rb").as_deref(), Some("def total"));
    }
}
