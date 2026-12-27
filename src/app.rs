use std::{
    fs::File,
    io::{BufWriter, Write},
    ops::RangeInclusive,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use anyhow::{Context as _, Result};
use eframe::egui::{
    self, Align, Button, CentralPanel, Color32, ColorImage, Context, DragValue, Frame, Grid, Image,
    Layout, Panel, ProgressBar, TextEdit, TextureHandle, TextureOptions, Ui, Vec2, ViewportCommand,
};
use image::{GrayImage, ImageReader};

use crate::{
    gcode, preview,
    raster::{self, Raster},
    settings::{MinMax, Settings},
};

const THUMBNAIL_SIDE: u32 = 1024;

pub struct App {
    settings: Settings,
    /// Output file without the `.ngc` extension.
    file_name: String,
    picture: Option<Picture>,
    toolpath: Option<TextureHandle>,
    progress: f32,
    /// A worker is running; the controls are locked until it reports back.
    busy: bool,
    status: String,
    sender: Sender<Event>,
    receiver: Receiver<Event>,
}

struct Picture {
    path: PathBuf,
    gray: Arc<GrayImage>,
    thumbnail: TextureHandle,
}

struct Conversion {
    path: PathBuf,
    size: [u32; 2],
    toolpath: TextureHandle,
}

/// Sent by the worker threads.
enum Event {
    /// `None`: the file dialog was cancelled.
    Opened(Result<Option<Picture>>),
    Progress(f32),
    Converted(Result<Conversion>),
}

impl App {
    pub fn new(ctx: &Context) -> Self {
        ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = Vec2::new(10.0, 10.0);
            style.spacing.button_padding = Vec2::new(12.0, 6.0);
            style.spacing.interact_size = Vec2::new(64.0, 28.0);
        });
        let (sender, receiver) = channel();
        Self {
            settings: Settings::default(),
            file_name: "picture".to_owned(),
            picture: None,
            toolpath: None,
            progress: 0.0,
            busy: false,
            status: "Choose a picture to start.".to_owned(),
            sender,
            receiver,
        }
    }

    /// Loads a picture in the background.
    pub fn open(&mut self, ctx: &Context, path: PathBuf) {
        let worker_ctx = ctx.clone();
        self.spawn(ctx, move |_| {
            Event::Opened(load_picture(&worker_ctx, path).map(Some))
        });
    }

    fn browse(&mut self, ctx: &Context) {
        let worker_ctx = ctx.clone();
        self.spawn(ctx, move |_| {
            let path = rfd::FileDialog::new()
                .set_title("Open picture")
                .add_filter("Pictures", &["jpg", "jpeg", "png"])
                .pick_file();
            Event::Opened(path.map(|path| load_picture(&worker_ctx, path)).transpose())
        });
    }

    fn convert(&mut self, ctx: &Context) {
        let Some(picture) = &self.picture else {
            return;
        };
        let gray = Arc::clone(&picture.gray);
        // Not `with_extension`: that would cut a name like "photo.small" at the dot.
        let path = picture
            .path
            .with_file_name(format!("{}.ngc", self.file_name.trim()));
        let settings = self.settings.clone();
        let worker_ctx = ctx.clone();
        self.progress = 0.0;
        self.status = "Converting …".to_owned();
        self.spawn(ctx, move |report| {
            Event::Converted(convert(&worker_ctx, &gray, &settings, path, report))
        });
    }

    /// Runs `work` on a thread. It can report progress and ends with its result.
    fn spawn(&mut self, ctx: &Context, work: impl FnOnce(&dyn Fn(f32)) -> Event + Send + 'static) {
        self.busy = true;
        let sender = self.sender.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            // The receiver is gone only once the window is closed.
            let send = |event| {
                _ = sender.send(event);
                ctx.request_repaint();
            };
            let result = work(&|progress| send(Event::Progress(progress)));
            send(result);
        });
    }

    fn receive(&mut self) {
        while let Ok(event) = self.receiver.try_recv() {
            match event {
                Event::Progress(progress) => {
                    self.progress = progress;
                    continue;
                }
                Event::Opened(Ok(None)) => {}
                Event::Opened(Ok(Some(picture))) => {
                    self.file_name = picture
                        .path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    self.status = picture.path.display().to_string();
                    self.picture = Some(picture);
                    self.toolpath = None;
                    self.progress = 0.0;
                }
                Event::Converted(Ok(conversion)) => {
                    let [width, height] = conversion.size;
                    self.status = format!(
                        "{width} × {height} pixels, saved as {}",
                        conversion.path.display()
                    );
                    self.toolpath = Some(conversion.toolpath);
                }
                Event::Opened(Err(error)) | Event::Converted(Err(error)) => {
                    self.progress = 0.0;
                    self.status = format!("Error: {error:#}");
                }
            }
            self.busy = false;
        }
    }

    fn controls(&mut self, ui: &mut Ui) {
        Grid::new("settings").num_columns(3).show(ui, |ui| {
            ui.label("Picture");
            if ui.button("Browse …").clicked() {
                self.browse(ui.ctx());
            }
            ui.end_row();

            let label = ui.label("File name").id;
            ui.add(TextEdit::singleline(&mut self.file_name).desired_width(200.0))
                .labelled_by(label);
            ui.label(".ngc");
            ui.end_row();

            let settings = &mut self.settings;
            number_row(ui, "Width", &mut settings.width_mm, 1..=500, "mm");
            number_row(
                ui,
                "Resolution",
                &mut settings.pixels_per_mm,
                1..=20,
                "pixels/mm",
            );
            let label = ui.label("Gray levels").id;
            ui.horizontal(|ui| {
                ui.add_enabled(
                    !settings.dithering,
                    DragValue::new(&mut settings.gray_levels).range(1..=20),
                )
                .labelled_by(label);
                ui.checkbox(&mut settings.dithering, "Dithering")
                    .on_hover_text("Shows gray as a pattern of black dots");
            });
            ui.end_row();
            range_row(ui, "Intensity", &mut settings.intensity, 1..=100, "%");
            range_row(ui, "Speed", &mut settings.speed, 1..=10_000, "mm/min");

            ui.label("Offset");
            ui.horizontal(|ui| {
                number(ui, "X", &mut settings.offset_x_mm, 0..=1000);
                number(ui, "Y", &mut settings.offset_y_mm, 0..=1000);
            });
            ui.label("mm");
            ui.end_row();

            number_row(ui, "Run-up", &mut settings.run_up_mm, 0..=50, "mm");
            number_row(
                ui,
                "Full power",
                &mut settings.max_power,
                1..=100_000,
                "S ($30)",
            );
        });
        let Settings {
            offset_x_mm,
            run_up_mm,
            ..
        } = self.settings;
        if offset_x_mm < run_up_mm {
            ui.weak(format!(
                "On the left only {offset_x_mm} mm run-up: the laser stays\n\
                 right of X0. Set the X offset to {run_up_mm} mm or more."
            ));
        }
    }

    fn actions(&mut self, ui: &mut Ui) {
        // A fixed height: a centered layout would otherwise claim the whole window.
        let size = Vec2::new(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Close").clicked() {
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
            let ready = self.picture.is_some() && !self.busy && !self.file_name.trim().is_empty();
            if ui.add_enabled(ready, Button::new("Convert")).clicked() {
                self.convert(ui.ctx());
            }
            ui.add(ProgressBar::new(self.progress).show_percentage());
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.receive();

        Panel::bottom("actions").show(ui, |ui| {
            ui.add_space(6.0);
            self.actions(ui);
            ui.label(&self.status);
            ui.add_space(2.0);
        });
        Panel::left("controls").resizable(false).show(ui, |ui| {
            ui.add_space(8.0);
            ui.add_enabled_ui(!self.busy, |ui| self.controls(ui));
        });
        CentralPanel::default().show(ui, |ui| {
            let height = (ui.available_height() - ui.spacing().item_spacing.y) / 2.0;
            let size = Vec2::new(ui.available_width(), height);
            let thumbnail = self.picture.as_ref().map(|picture| &picture.thumbnail);
            preview_box(ui, size, thumbnail, "Picture");
            preview_box(ui, size, self.toolpath.as_ref(), "G-code");
        });
    }
}

fn number_row(ui: &mut Ui, label: &str, value: &mut u32, range: RangeInclusive<u32>, unit: &str) {
    let label = ui.label(label).id;
    ui.add(DragValue::new(value).range(range))
        .labelled_by(label);
    ui.label(unit);
    ui.end_row();
}

fn range_row(ui: &mut Ui, label: &str, value: &mut MinMax, range: RangeInclusive<u32>, unit: &str) {
    ui.label(label);
    ui.horizontal(|ui| {
        number(ui, "Min.", &mut value.min, range.clone());
        number(ui, "Max.", &mut value.max, range);
    });
    ui.label(unit);
    ui.end_row();
}

fn number(ui: &mut Ui, label: &str, value: &mut u32, range: RangeInclusive<u32>) {
    let label = ui.label(label).id;
    ui.add(DragValue::new(value).range(range))
        .labelled_by(label);
}

/// White like the material, so the previews look the same in light and dark mode.
fn preview_box(ui: &mut Ui, size: Vec2, texture: Option<&TextureHandle>, title: &str) {
    let frame = Frame::canvas(ui.style())
        .fill(Color32::WHITE)
        .inner_margin(8.0);
    let size = size - frame.total_margin().sum();
    frame.show(ui, |ui| {
        ui.allocate_ui_with_layout(
            size,
            Layout::centered_and_justified(egui::Direction::TopDown),
            |ui| {
                ui.set_min_size(size);
                match texture {
                    Some(texture) => {
                        ui.add(Image::new(texture).fit_to_exact_size(size).alt_text(title))
                    }
                    None => ui.colored_label(Color32::GRAY, title),
                }
            },
        );
    });
}

fn load_picture(ctx: &Context, path: PathBuf) -> Result<Picture> {
    let image = ImageReader::open(&path)
        .and_then(ImageReader::with_guessed_format)
        .with_context(|| format!("Cannot read {}", path.display()))?
        .decode()
        .with_context(|| format!("{} is not a readable picture", path.display()))?;
    let thumbnail = image.thumbnail(THUMBNAIL_SIDE, THUMBNAIL_SIDE).into_rgba8();
    let size = [thumbnail.width() as usize, thumbnail.height() as usize];
    let thumbnail = ColorImage::from_rgba_unmultiplied(size, &thumbnail);
    Ok(Picture {
        path,
        gray: Arc::new(raster::flatten(image)),
        thumbnail: ctx.load_texture("picture", thumbnail, TextureOptions::LINEAR),
    })
}

fn convert(
    ctx: &Context,
    picture: &GrayImage,
    settings: &Settings,
    path: PathBuf,
    report: &dyn Fn(f32),
) -> Result<Conversion> {
    let raster = Raster::new(picture, settings)?;
    save(&path, &raster, settings, report)
        .with_context(|| format!("Cannot save {}", path.display()))?;
    let toolpath = preview::render(&raster, settings);
    Ok(Conversion {
        path,
        size: [raster.width(), raster.height()],
        toolpath: ctx.load_texture("toolpath", toolpath, TextureOptions::LINEAR),
    })
}

fn save(path: &Path, raster: &Raster, settings: &Settings, report: &dyn Fn(f32)) -> Result<()> {
    let created = chrono::Local::now().format("%d. %B %Y, %H:%M").to_string();
    let mut file = BufWriter::new(File::create(path)?);
    let mut reported = 0;
    gcode::write(&mut file, raster, settings, &created, |progress| {
        let percent = (progress * 100.0) as u32;
        if percent > reported {
            reported = percent;
            report(progress);
        }
    })?;
    file.flush()?;
    Ok(())
}
