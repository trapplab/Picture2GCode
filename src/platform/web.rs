use std::{
    cell::{OnceCell, RefCell},
    io::{self, Cursor, Write},
    path::Path,
};

use anyhow::{Context as _, Result, anyhow};
use image::DynamicImage;
use js_sys::{Array, Uint8Array};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;
use web_sys::{
    Blob, BlobPropertyBag, DedicatedWorkerGlobalScope, Document, File, FileReaderSync,
    HtmlAnchorElement, HtmlCanvasElement, HtmlInputElement, MessageEvent, Url, WorkerOptions,
    WorkerType,
};

use crate::{
    app::{App, Event, Events},
    picture,
    worker::{Reply, Request, Worker},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Source(#[serde(with = "serde_wasm_bindgen::preserve")] File);

/// The name of the download.
pub type Target = String;

#[derive(Serialize, Deserialize)]
pub struct Saved {
    name: String,
    #[serde(with = "serde_wasm_bindgen::preserve")]
    content: Blob,
}

/// All sites of a GitHub user share one storage, so the key names the program.
pub(crate) const SETTINGS_KEY: &str = "picture2gcode";
pub(crate) const OWN_WINDOW: bool = false;
pub(crate) const WELCOME: &str = "Choose a picture to start. It stays on your computer.";
pub(crate) const SAVE_HINT: &str = "Downloads the .ngc file";

/// How long a download may take to start before its data is released.
const DOWNLOAD_START_MS: i32 = 60_000;

thread_local! {
    static WORKER_URL: OnceCell<String> = const { OnceCell::new() };
    static WORKER: RefCell<Worker> = RefCell::default();
}

/// Called by the page: opens the window in `canvas`.
#[wasm_bindgen]
pub async fn start(canvas: HtmlCanvasElement, worker_url: String) -> Result<(), JsValue> {
    WORKER_URL.with(|url| url.set(worker_url))?;
    eframe::WebRunner::new()
        .start(
            canvas,
            eframe::WebOptions::default(),
            Box::new(|cc| Ok(Box::new(App::new(cc)))),
        )
        .await
}

/// Called by the Web Worker for each message from the page.
#[wasm_bindgen]
pub fn handle(request: JsValue) -> Result<(), JsValue> {
    let page: DedicatedWorkerGlobalScope = js_sys::global().unchecked_into();
    let request = serde_wasm_bindgen::from_value(request)?;
    WORKER.with_borrow_mut(|worker| {
        worker.handle(request, &|reply| {
            serde_wasm_bindgen::to_value(&reply)
                .map_err(JsValue::from)
                .and_then(|reply| page.post_message(&reply))
                .expect("replies can be sent to the page");
        });
    });
    Ok(())
}

/// Answers with `Event::Picked`.
pub(crate) fn pick(events: Events) {
    let input: HtmlInputElement = element("input");
    input.set_type("file");
    input.set_accept(".jpg,.jpeg,.png");
    let picked = {
        let input = input.clone();
        move || {
            let file = input.files().and_then(|files| files.get(0));
            events.send(Event::Picked(file.map(Source)));
        }
    };
    // The browser fires exactly one of the two.
    let picked = Closure::once_into_js(picked);
    input.set_onchange(Some(picked.unchecked_ref()));
    input.set_oncancel(Some(picked.unchecked_ref()));
    input.click();
}

/// The file name without its extension.
pub(crate) fn stem(source: &Source) -> String {
    let name = source.0.name();
    let stem = Path::new(&name).file_stem().unwrap_or_default();
    stem.to_string_lossy().into_owned()
}

pub(crate) fn target(_: &Source, file_name: String) -> Target {
    file_name
}

/// The browser never replaces a download; it numbers the new one.
pub(crate) fn exists(_: &Target) -> bool {
    false
}

pub(crate) fn describe(target: &Target) -> String {
    target.clone()
}

/// Works only in a Web Worker.
pub(crate) fn read(source: &Source) -> Result<DynamicImage> {
    let name = source.0.name();
    let buffer = FileReaderSync::new()
        .and_then(|reader| reader.read_as_array_buffer(&source.0))
        .map_err(js_error)
        .with_context(|| format!("Cannot read {name}"))?;
    picture::decode(Cursor::new(Uint8Array::new(&buffer).to_vec()), &name)
}

/// Collects the file in the browser's memory, outside of the limited WebAssembly memory.
pub(crate) struct Download(Array);

impl Write for Download {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.push(&Uint8Array::from(data));
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) fn create(_: &Target) -> Result<Download> {
    Ok(Download(Array::new()))
}

pub(crate) fn finish(download: Download, target: &Target) -> Result<Saved> {
    let options = BlobPropertyBag::new();
    // Not `text/plain`: some browsers would add `.txt` to the name.
    options.set_type("application/octet-stream");
    let content = Blob::new_with_u8_array_sequence_and_options(&download.0, &options);
    Ok(Saved {
        name: target.clone(),
        content: content.map_err(js_error)?,
    })
}

/// Hands the file to the browser as a download. Returns the message for the user.
pub(crate) fn deliver(saved: Saved) -> String {
    let url = Url::create_object_url_with_blob(&saved.content).expect("a blob has a URL");
    let link: HtmlAnchorElement = element("a");
    link.set_href(&url);
    link.set_download(&saved.name);
    link.click();
    let release = Closure::once_into_js(move || Url::revoke_object_url(&url));
    window()
        .set_timeout_with_callback_and_timeout_and_arguments_0(
            release.unchecked_ref(),
            DOWNLOAD_START_MS,
        )
        .expect("the page has timers");
    format!("Downloaded as {}", saved.name)
}

/// The Web Worker, a second instance of this program. It starts with the first request.
pub(crate) struct Background {
    worker: OnceCell<web_sys::Worker>,
    events: Events,
}

impl Background {
    pub fn new(events: Events) -> Self {
        Self {
            worker: OnceCell::new(),
            events,
        }
    }

    pub fn send(&self, request: Request) {
        let worker = self.worker.get_or_init(|| start_worker(&self.events));
        serde_wasm_bindgen::to_value(&request)
            .map_err(JsValue::from)
            .and_then(|request| worker.post_message(&request))
            .expect("requests can be sent to the worker");
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.get() {
            worker.terminate();
        }
    }
}

fn start_worker(events: &Events) -> web_sys::Worker {
    let options = WorkerOptions::new();
    options.set_type(WorkerType::Module);
    let worker = WORKER_URL
        .with(|url| {
            let url = url.get().expect("set by `start`");
            web_sys::Worker::new_with_options(url, &options)
        })
        .expect("the browser has Web Workers");

    let on_reply = events.clone();
    let on_reply = Closure::<dyn Fn(MessageEvent)>::new(move |message: MessageEvent| {
        let reply: Reply = serde_wasm_bindgen::from_value(message.data())
            .expect("the worker is the same version of the program");
        on_reply.send(Event::Reply(reply));
    });
    worker.set_onmessage(Some(on_reply.into_js_value().unchecked_ref()));

    let on_crash = events.clone();
    let on_crash = Closure::<dyn Fn()>::new(move || on_crash.send(Event::Crashed));
    worker.set_onerror(Some(on_crash.into_js_value().unchecked_ref()));
    worker
}

fn window() -> web_sys::Window {
    web_sys::window().expect("runs in the page, not in the worker")
}

fn element<T: JsCast>(tag: &str) -> T {
    let document: Document = window().document().expect("the page has a document");
    let element = document.create_element(tag).expect("the tag is valid");
    element.unchecked_into()
}

fn js_error(error: JsValue) -> anyhow::Error {
    match error.dyn_into::<js_sys::Error>() {
        Ok(error) => anyhow!("{}", String::from(error.message())),
        Err(other) => anyhow!("{other:?}"),
    }
}
