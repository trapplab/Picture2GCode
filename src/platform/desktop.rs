use std::{
    fs::File,
    path::PathBuf,
    sync::mpsc::{Sender, channel},
    thread,
};

use anyhow::{Context as _, Result};
use image::DynamicImage;

use crate::{
    app::{Event, Events},
    picture,
    worker::{Request, Worker},
};

pub type Source = PathBuf;
pub type Target = PathBuf;
pub type Saved = PathBuf;

pub(crate) const SETTINGS_KEY: &str = "settings";
/// The title bar shows the version, and the window can be closed.
pub(crate) const OWN_WINDOW: bool = true;
pub(crate) const WELCOME: &str = "Choose a picture to start.";
pub(crate) const SAVE_HINT: &str = "Writes the .ngc file to the folder of the picture";

/// Answers with `Event::Picked`.
pub(crate) fn pick(events: Events) {
    thread::spawn(move || {
        let path = rfd::FileDialog::new()
            .set_title("Open picture")
            .add_filter("Pictures", &["jpg", "jpeg", "png"])
            .pick_file();
        events.send(Event::Picked(path));
    });
}

/// The file name without its extension.
pub(crate) fn stem(source: &Source) -> String {
    let stem = source.file_stem().unwrap_or_default();
    stem.to_string_lossy().into_owned()
}

/// The G-code is saved next to the picture.
pub(crate) fn target(source: &Source, file_name: String) -> Target {
    source.with_file_name(file_name)
}

pub(crate) fn exists(target: &Target) -> bool {
    target.exists()
}

pub(crate) fn describe(target: &Target) -> String {
    target.display().to_string()
}

pub(crate) fn read(source: &Source) -> Result<DynamicImage> {
    picture::read(source)
}

pub(crate) fn create(target: &Target) -> Result<File> {
    File::create(target).with_context(|| format!("Cannot create {}", target.display()))
}

pub(crate) fn finish(_: File, target: &Target) -> Result<Saved> {
    Ok(target.clone())
}

/// Returns the message for the user.
pub(crate) fn deliver(saved: Saved) -> String {
    format!("Saved as {}", saved.display())
}

pub(crate) struct Background(Sender<Request>);

impl Background {
    pub fn new(events: Events) -> Self {
        let (sender, requests) = channel();
        thread::spawn(move || {
            let mut worker = Worker::default();
            for request in requests {
                worker.handle(request, &|reply| events.send(Event::Reply(reply)));
            }
        });
        Self(sender)
    }

    pub fn send(&self, request: Request) {
        self.0.send(request).expect("the worker thread has crashed");
    }
}
