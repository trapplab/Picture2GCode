use std::io::BufWriter;

use anyhow::{Context as _, Result};
use eframe::egui::ColorImage;
use serde::{Deserialize, Serialize};

use crate::{
    gcode,
    picture::Picture,
    platform::{self, Saved, Source, Target},
    preview,
    raster::Raster,
    settings::Settings,
    toolpath,
};

const THUMBNAIL_SIDE: u32 = 1024;
/// In the browser each full buffer crosses into JavaScript, so it is larger than the default.
const BUFFER_SIZE: usize = 1 << 20;

/// Does everything that takes time, one request after the other: on a thread on the desktop, in
/// a Web Worker in the browser.
#[derive(Default)]
pub(crate) struct Worker {
    picture: Option<Picture>,
    /// The last successful `Request::Render`.
    engraving: Option<(Raster, Settings)>,
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Request {
    Open(Source),
    Render(Settings),
    /// Writes the G-code of the last rendered engraving.
    Save(Target),
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Reply {
    Opened(Result<Opened, String>),
    Rendered(Settings, Result<Rendered, String>),
    Progress(f32),
    Saved(Result<Saved, String>),
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Opened {
    pub source: Source,
    #[serde(with = "image_bytes")]
    pub thumbnail: ColorImage,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Rendered {
    pub width: u32,
    pub height: u32,
    pub minutes: f64,
    #[serde(with = "image_bytes")]
    pub toolpath: ColorImage,
}

impl Worker {
    pub fn handle(&mut self, request: Request, reply: &dyn Fn(Reply)) {
        reply(match request {
            Request::Open(source) => Reply::Opened(self.open(source).map_err(message)),
            Request::Render(settings) => {
                let result = self.render(&settings).map_err(message);
                Reply::Rendered(settings, result)
            }
            Request::Save(target) => Reply::Saved(
                self.save(target, &|progress| reply(Reply::Progress(progress)))
                    .map_err(message),
            ),
        });
    }

    /// Keeps the previous picture if the new one is not readable.
    fn open(&mut self, source: Source) -> Result<Opened> {
        let image = platform::read(&source)?;
        let thumbnail = image.thumbnail(THUMBNAIL_SIDE, THUMBNAIL_SIDE).into_rgba8();
        let size = [thumbnail.width() as usize, thumbnail.height() as usize];
        let thumbnail = ColorImage::from_rgba_unmultiplied(size, &thumbnail);
        self.engraving = None;
        self.picture = Some(Picture::new(image));
        Ok(Opened { source, thumbnail })
    }

    fn render(&mut self, settings: &Settings) -> Result<Rendered> {
        // Frees the memory of the last raster before the next one is built.
        self.engraving = None;
        let picture = self.picture.as_ref().context("No picture is open")?;
        let raster = Raster::new(picture, settings)?;
        let rendered = Rendered {
            width: raster.width(),
            height: raster.height(),
            minutes: toolpath::minutes(&raster, settings),
            toolpath: preview::render(&raster, settings),
        };
        self.engraving = Some((raster, settings.clone()));
        Ok(rendered)
    }

    fn save(&self, target: Target, report: &dyn Fn(f32)) -> Result<Saved> {
        let (raster, settings) = self.engraving.as_ref().context("Nothing to save")?;
        let created = chrono::Local::now().format("%d. %B %Y, %H:%M").to_string();
        let mut out = BufWriter::with_capacity(BUFFER_SIZE, platform::create(&target)?);
        let mut reported = 0;
        gcode::write(&mut out, raster, settings, &created, |progress| {
            let percent = (progress * 100.0) as u32;
            if percent > reported {
                reported = percent;
                report(progress);
            }
        })
        .and_then(|()| out.into_inner().map_err(|error| error.into_error()))
        .map_err(anyhow::Error::from)
        .and_then(|out| platform::finish(out, &target))
        .with_context(|| format!("Cannot save {}", platform::describe(&target)))
    }
}

fn message(error: anyhow::Error) -> String {
    format!("{error:#}")
}

/// Sends an image as one block of bytes instead of one value per pixel.
mod image_bytes {
    use eframe::egui::ColorImage;
    use serde::{Deserialize as _, Deserializer, Serialize as _, Serializer};
    use serde_bytes::{ByteBuf, Bytes};

    pub fn serialize<S: Serializer>(image: &ColorImage, serializer: S) -> Result<S::Ok, S::Error> {
        (image.resolution(), Bytes::new(image.as_raw())).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ColorImage, D::Error> {
        let (size, pixels) = <([usize; 2], ByteBuf)>::deserialize(deserializer)?;
        Ok(ColorImage::from_rgba_premultiplied(size, &pixels))
    }
}
