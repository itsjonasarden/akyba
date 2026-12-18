//! Prints every icon's sharp version as JSON (name → svg), for tools outside the app.
fn main() {
    let dir = std::env::args().nth(1).expect("the icons folder");
    let mut out = serde_json::Map::new();
    for entry in std::fs::read_dir(dir).expect("the icons") {
        let path = entry.expect("an icon").path();
        if path.extension().is_some_and(|extension| extension == "svg") {
            let svg = std::fs::read_to_string(&path).expect("an icon's text");
            let name = path.file_stem().expect("a name").to_string_lossy().into_owned();
            out.insert(name, serde_json::Value::String(akyba_core::files::sharp_icon::sharpen(&svg)));
        }
    }
    println!("{}", serde_json::Value::Object(out));
}
