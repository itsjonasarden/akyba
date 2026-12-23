//! Plays an assistant's sounds in the app: its character's, from the app bundle, on a thread of its own so
//! the window never waits on the file. Which sound goes with what, and when one may play, is
//! `akyba_core::assistants::sounds`; this only finds the file and plays it.

use std::collections::HashMap;
use std::path::PathBuf;

use akyba_core::assistants::on_screen::quiet_now;
use akyba_core::assistants::service::Event;
use akyba_core::assistants::sounds::{self, Sound};
use gpui_kit::{App, AppContext as _};
use objc2::AllocAnyThread as _;
use objc2_app_kit::NSSound;
use objc2_foundation::NSString;

/// Plays assistant `id`'s own sound for `sound`, when its sounds are on (Settings, then its own), it
/// isn't in quiet hours, and this run may make sounds at all.
#[profiling::function]
pub fn play(id: &str, sound: Sound, cx: &App) {
    if crate::spike::is_hidden() {
        return;
    }
    let Some(shown) = cx.try_global::<super::Shown>() else { return };
    let Some(assistant) = shown.list.iter().find(|assistant| assistant.id == id) else { return };
    let global = crate::settings::load().assistant_sounds;
    let Some((persona, sound)) = sounds::of_assistant(assistant, global, sound, quiet_now(&assistant.notify)) else {
        return;
    };
    let Some(path) = path(&sound.file(persona)) else { return };
    let _ = std::thread::Builder::new().name("akyba-assistant-sound".into()).spawn(move || {
        let Some(sound) = NSSound::initWithContentsOfFile_byReference(
            NSSound::alloc(),
            &NSString::from_str(&path.to_string_lossy()),
            true,
        ) else {
            return;
        };
        if sound.play() {
            // Kept until it has played: a sound let go stops.
            std::thread::sleep(std::time::Duration::from_secs_f64(sound.duration().clamp(0., 10.) + 0.1));
        }
    });
}

/// Plays what the service's news sounds like, while Akyba is in front (behind it, a notification carries
/// the sound, as Focus allows): one sound per assistant, its loudest. Its messages are read off the main
/// thread.
pub fn news(events: &[Event], cx: &App) {
    let Some(service) = super::service(cx) else { return };
    let events = events.to_vec();
    let reading = cx.background_spawn(async move {
        let mut heard: HashMap<String, Vec<Sound>> = HashMap::new();
        for event in &events {
            let sound = match event {
                Event::Said { assistant, message } => service
                    .thread(assistant, Some(message + 1), 1)
                    .0
                    .iter()
                    .find(|said| said.id == *message)
                    .and_then(Sound::of_message),
                other => sounds::of_event(other),
            };
            if let Some(sound) = sound {
                heard.entry(event.assistant().to_owned()).or_default().push(sound);
            }
        }
        heard.into_iter().filter_map(|(id, heard)| Some((id, sounds::loudest(heard)?))).collect::<Vec<_>>()
    });
    cx.spawn(async move |cx| {
        let heard = reading.await;
        cx.update(|cx| {
            for (id, sound) in heard {
                play(&id, sound, cx);
            }
        });
    })
    .detach();
}

/// Where a sound's file is: in the app's `Contents/Library/Sounds`, where notifications find it too, or
/// beside the code for a debug build run from source (a release build doesn't know where its source was).
fn path(file: &str) -> Option<PathBuf> {
    let bundled =
        std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.parent()?.join("Library/Sounds").join(file)));
    let source =
        cfg!(debug_assertions).then(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/sounds")).join(file));
    bundled.filter(|path| path.is_file()).or_else(|| source.filter(|path| path.is_file()))
}
