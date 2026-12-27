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
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use eframe::{
    CreationContext, Storage,
    egui::{
        self, Align, Button, CentralPanel, Color32, ColorImage, Context, DragValue, Frame, Grid,
        Id, Image, Layout, Modal, Panel, ProgressBar, ScrollArea, Slider, TextEdit, TextureHandle,
        TextureOptions, Ui, Vec2, ViewportCommand,
    },
};

use crate::{
    gcode,
    picture::{self, Picture},
    preview,
    raster::Raster,
    settings::{MinMax, Settings},
    toolpath,
};

const THUMBNAIL_SIDE: u32 = 1024;
const SETTINGS_KEY: &str = "settings";
/// Shorter calculations are not announced, because the text would only flicker.
const NOTICEABLE: Duration = Duration::from_millis(300);

pub struct App {
    settings: Settings,
    /// Output file without the `.ngc` extension.
    file_name: String,
    opened: Option<Opened>,
    preview: Option<Preview>,
    /// When the running preview calculation started. The controls stay usable.
    rendering: Option<Instant>,
    /// A file is being opened or saved; the controls are locked.
    busy: bool,
    progress: f32,
    status: String,
    /// An existing file that the user has to agree to replace.
    replace: Option<PathBuf>,
    sender: Sender<Event>,
    receiver: Receiver<Event>,
}

struct Opened {
    path: PathBuf,
    picture: Arc<Picture>,
    thumbnail: TextureHandle,
}

struct Preview {
    /// The settings it was calculated with.
    settings: Settings,
    /// `None`: the picture cannot be engraved with these settings.
    result: Option<Engraving>,
}

struct Engraving {
    raster: Arc<Raster>,
    toolpath: TextureHandle,
    minutes: f64,
}

/// Sent by the worker threads.
enum Event {
    /// `None`: the file dialog was cancelled.
    Opened(Result<Option<Opened>>),
    Rendered {
        picture: Arc<Picture>,
        settings: Settings,
        result: Result<Engraving>,
    },
    Progress(f32),
    Saved(Result<PathBuf>),
}

impl App {
    pub fn new(cc: &CreationContext<'_>) -> Self {
        cc.egui_ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = Vec2::new(10.0, 9.0);
            style.spacing.button_padding = Vec2::new(12.0, 6.0);
            style.spacing.interact_size = Vec2::new(64.0, 28.0);
            style.spacing.slider_width = 130.0;
        });
        let settings = cc
            .storage
            .and_then(|storage| eframe::get_value(storage, SETTINGS_KEY))
            .unwrap_or_default();
        let (sender, receiver) = channel();
        Self {
            settings,
            file_name: "picture".to_owned(),
            opened: None,
            preview: None,
            rendering: None,
            busy: false,
            progress: 0.0,
            status: "Choose a picture to start.".to_owned(),
            replace: None,
            sender,
            receiver,
        }
    }

    /// Loads a picture in the background.
    pub fn open(&mut self, ctx: &Context, path: PathBuf) {
        self.busy = true;
        let worker_ctx = ctx.clone();
        self.spawn(ctx, move |_| {
            Event::Opened(open(&worker_ctx, path).map(Some))
        });
    }

    fn browse(&mut self, ctx: &Context) {
        self.busy = true;
        let worker_ctx = ctx.clone();
        self.spawn(ctx, move |_| {
            let path = rfd::FileDialog::new()
                .set_title("Open picture")
                .add_filter("Pictures", &["jpg", "jpeg", "png"])
                .pick_file();
            Event::Opened(path.map(|path| open(&worker_ctx, path)).transpose())
        });
    }

    /// Starts a new preview if the settings or the picture have changed since the last one.
    /// Changes during a calculation are picked up when it is finished.
    fn update_preview(&mut self, ctx: &Context) {
        let Some(opened) = &self.opened else {
            return;
        };
        if self.rendering.is_some() || self.current_preview().is_some() {
            return;
        }
        self.rendering = Some(Instant::now());
        ctx.request_repaint_after(NOTICEABLE);
        let picture = Arc::clone(&opened.picture);
        let settings = self.settings.clone();
        let worker_ctx = ctx.clone();
        self.spawn(ctx, move |_| Event::Rendered {
            result: render(&worker_ctx, &picture, &settings),
            picture,
            settings,
        });
    }

    fn current_preview(&self) -> Option<&Preview> {
        self.preview
            .as_ref()
            .filter(|preview| preview.settings == self.settings)
    }

    /// The finished engraving for exactly the settings in the window.
    fn engraving(&self) -> Option<&Engraving> {
        self.current_preview()?.result.as_ref()
    }

    fn output_path(&self) -> Option<PathBuf> {
        let name = self.file_name.trim();
        let opened = self.opened.as_ref().filter(|_| !name.is_empty())?;
        // Not `with_extension`: that would cut a name like "photo.small" at the dot.
        Some(opened.path.with_file_name(format!("{name}.ngc")))
    }

    fn save_gcode(&mut self, ctx: &Context, path: PathBuf) {
        let Some(engraving) = self.engraving() else {
            return;
        };
        let raster = Arc::clone(&engraving.raster);
        let settings = self.settings.clone();
        self.busy = true;
        self.progress = 0.0;
        self.spawn(ctx, move |report| {
            Event::Saved(
                save(&path, &raster, &settings, report)
                    .with_context(|| format!("Cannot save {}", path.display()))
                    .map(|()| path),
            )
        });
    }

    /// Runs `work` on a thread. It can report progress and ends with its result.
    fn spawn(&self, ctx: &Context, work: impl FnOnce(&dyn Fn(f32)) -> Event + Send + 'static) {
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
                Event::Progress(progress) => self.progress = progress,
                Event::Opened(result) => {
                    self.busy = false;
                    match result {
                        Ok(Some(opened)) => self.show(opened),
                        Ok(None) => {}
                        Err(error) => self.fail(&error),
                    }
                }
                Event::Rendered {
                    picture,
                    settings,
                    result,
                } => {
                    self.rendering = None;
                    let shown = self.opened.as_ref();
                    if shown.is_some_and(|opened| Arc::ptr_eq(&opened.picture, &picture)) {
                        self.show_preview(settings, result);
                    }
                }
                Event::Saved(result) => {
                    self.busy = false;
                    match result {
                        Ok(path) => self.status = format!("Saved as {}", path.display()),
                        Err(error) => self.fail(&error),
                    }
                }
            }
        }
    }

    fn show(&mut self, opened: Opened) {
        let name = opened.path.file_stem().unwrap_or_default();
        self.file_name = name.to_string_lossy().into_owned();
        self.opened = Some(opened);
        self.preview = None;
        self.progress = 0.0;
        self.settings.brightness = 0;
        self.settings.contrast = 0;
    }

    fn show_preview(&mut self, settings: Settings, result: Result<Engraving>) {
        self.progress = 0.0;
        let result = match result {
            Ok(engraving) => {
                let (width, height) = (engraving.raster.width(), engraving.raster.height());
                self.status = format!(
                    "{width} × {height} pixels, {} × {} mm, {}",
                    settings.width_mm,
                    height / settings.pixels_per_mm,
                    duration(engraving.minutes)
                );
                Some(engraving)
            }
            Err(error) => {
                self.fail(&error);
                None
            }
        };
        self.preview = Some(Preview { settings, result });
    }

    fn fail(&mut self, error: &anyhow::Error) {
        self.progress = 0.0;
        self.status = format!("Error: {error:#}");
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
            ui.checkbox(&mut settings.invert, "Invert")
                .on_hover_text("For materials that turn lighter, such as slate");
            ui.end_row();

            slider_row(ui, "Brightness", &mut settings.brightness);
            slider_row(ui, "Contrast", &mut settings.contrast);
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
        if ui.button("Reset settings").clicked() {
            self.settings = Settings::default();
        }
    }

    fn actions(&mut self, ui: &mut Ui) {
        // A fixed height: a centered layout would otherwise claim the whole window.
        let size = Vec2::new(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Close").clicked() {
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
            let path = self
                .output_path()
                .filter(|_| !self.busy && self.engraving().is_some());
            let button = ui.add_enabled(path.is_some(), Button::new("Save G-code"));
            if let Some(path) = path.filter(|_| button.clicked()) {
                if path.exists() {
                    self.replace = Some(path);
                } else {
                    self.save_gcode(ui.ctx(), path);
                }
            }
            ui.add(ProgressBar::new(self.progress).show_percentage());
        });
    }

    fn ask_to_replace(&mut self, ctx: &Context) {
        let Some(path) = self.replace.take() else {
            return;
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let modal = Modal::new(Id::unique("replace")).show(ctx, |ui| {
            ui.label(format!("{name} already exists. Replace it?"));
            ui.horizontal(|ui| {
                let replace = ui.button("Replace").clicked();
                (replace, ui.button("Cancel").clicked())
            })
            .inner
        });
        let (replace, cancel) = modal.inner;
        if replace {
            self.save_gcode(ctx, path);
        } else if !cancel && !modal.should_close() {
            self.replace = Some(path);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.receive();

        Panel::bottom("actions").show(ui, |ui| {
            ui.add_space(6.0);
            self.actions(ui);
            let slow = |start: Instant| start.elapsed() >= NOTICEABLE;
            if self.rendering.is_some_and(slow) {
                ui.label("Calculating …");
            } else {
                ui.label(&self.status);
            }
            ui.add_space(2.0);
        });
        Panel::left("controls").resizable(false).show(ui, |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(8.0);
                ui.add_enabled_ui(!self.busy, |ui| self.controls(ui));
            });
        });
        CentralPanel::default().show(ui, |ui| {
            let height = (ui.available_height() - ui.spacing().item_spacing.y) / 2.0;
            let size = Vec2::new(ui.available_width(), height);
            let thumbnail = self.opened.as_ref().map(|opened| &opened.thumbnail);
            // Stays visible while the next preview is calculated.
            let engraving = self.preview.as_ref().and_then(|p| p.result.as_ref());
            preview_box(ui, size, thumbnail, "Picture");
            preview_box(ui, size, engraving.map(|e| &e.toolpath), "G-code");
        });
        self.ask_to_replace(ui.ctx());
        self.update_preview(ui.ctx());
    }

    fn save(&mut self, storage: &mut dyn Storage) {
        eframe::set_value(storage, SETTINGS_KEY, &self.settings);
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

fn duration(minutes: f64) -> String {
    let minutes = minutes.round() as u64;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "less than 1 min".to_owned(),
        (0, minutes) => format!("about {minutes} min"),
        (hours, minutes) => format!("about {hours} h {minutes} min"),
    }
}

fn number_row(ui: &mut Ui, label: &str, value: &mut u32, range: RangeInclusive<u32>, unit: &str) {
    number(ui, label, value, range);
    ui.label(unit);
    ui.end_row();
}

fn slider_row(ui: &mut Ui, label: &str, value: &mut i32) {
    let label = ui.label(label).id;
    ui.add(Slider::new(value, -100..=100)).labelled_by(label);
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

fn open(ctx: &Context, path: PathBuf) -> Result<Opened> {
    let image = picture::read(&path)?;
    let thumbnail = image.thumbnail(THUMBNAIL_SIDE, THUMBNAIL_SIDE).into_rgba8();
    let size = [thumbnail.width() as usize, thumbnail.height() as usize];
    let thumbnail = ColorImage::from_rgba_unmultiplied(size, &thumbnail);
    Ok(Opened {
        path,
        picture: Arc::new(Picture::new(image)),
        thumbnail: ctx.load_texture("picture", thumbnail, TextureOptions::LINEAR),
    })
}

fn render(ctx: &Context, picture: &Picture, settings: &Settings) -> Result<Engraving> {
    let raster = Raster::new(picture, settings)?;
    let toolpath = preview::render(&raster, settings);
    Ok(Engraving {
        minutes: toolpath::minutes(&raster, settings),
        raster: Arc::new(raster),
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
