use std::{
    ops::RangeInclusive,
    sync::mpsc::{Receiver, Sender, channel},
    time::Duration,
};

use eframe::{
    CreationContext, Storage,
    egui::{
        self, Align, Align2, Button, CentralPanel, Color32, Context, DragValue, Frame, Grid,
        Hyperlink, Id, Image, Label, Layout, Modal, Panel, Popup, ProgressBar, Response,
        ScrollArea, Sense, Sides, Slider, TextEdit, TextureHandle, TextureOptions, Ui, Vec2,
        ViewportCommand, style::ScrollAnimation,
    },
};
use web_time::Instant;

use crate::{
    platform::{self, Background, Source, Target},
    settings::{MinMax, Settings},
    worker::{self, Rendered, Reply, Request},
};

/// Shorter calculations are not announced, because the text would only flicker.
const NOTICEABLE: Duration = Duration::from_millis(300);

/// In narrower windows, the preview is above the settings instead of beside them.
const BESIDE_MIN_WIDTH: f32 = 640.0;
/// Lower windows have room for only one preview at a time.
const BOTH_MIN_HEIGHT: f32 = 500.0;

pub struct App {
    settings: Settings,
    /// Output file without the `.ngc` extension.
    file_name: String,
    opened: Option<Opened>,
    preview: Option<Preview>,
    /// Which of the two images is visible if there is room for only one.
    shown: Shown,
    /// When the running preview calculation started. The controls stay usable.
    rendering: Option<Instant>,
    /// A file is being opened or saved; the controls are locked.
    busy: bool,
    progress: f32,
    status: String,
    /// An existing file that the user has to agree to replace.
    replace: Option<Target>,
    background: Background,
    events: Events,
    receiver: Receiver<Event>,
}

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Picture,
    Toolpath,
}

struct Opened {
    source: Source,
    thumbnail: TextureHandle,
}

struct Preview {
    /// The settings it was calculated with.
    settings: Settings,
    /// `None`: the picture cannot be engraved with these settings.
    toolpath: Option<TextureHandle>,
}

pub(crate) enum Event {
    /// `None`: the file dialog was cancelled.
    Picked(Option<Source>),
    Reply(Reply),
    /// The worker is gone, and the picture with it. Happens only in the browser.
    #[cfg_attr(not(target_arch = "wasm32"), expect(dead_code))]
    Crashed,
}

/// Sends events to the window and wakes it up.
#[derive(Clone)]
pub(crate) struct Events {
    sender: Sender<Event>,
    ctx: Context,
}

impl Events {
    pub fn send(&self, event: Event) {
        // The receiver is gone only once the window is closed.
        _ = self.sender.send(event);
        self.ctx.request_repaint();
    }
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
            .and_then(|storage| eframe::get_value(storage, platform::SETTINGS_KEY))
            .unwrap_or_default();
        let (sender, receiver) = channel();
        let events = Events {
            sender,
            ctx: cc.egui_ctx.clone(),
        };
        Self {
            settings,
            file_name: "picture".to_owned(),
            opened: None,
            preview: None,
            shown: Shown::Toolpath,
            rendering: None,
            busy: false,
            progress: 0.0,
            status: platform::WELCOME.to_owned(),
            replace: None,
            background: Background::new(events.clone()),
            events,
            receiver,
        }
    }

    /// Loads a picture in the background.
    pub fn open(&mut self, source: Source) {
        self.busy = true;
        self.background.send(Request::Open(source));
    }

    /// Starts a new preview if the settings or the picture have changed since the last one.
    /// Changes during a calculation are picked up when it is finished.
    fn update_preview(&mut self, ctx: &Context) {
        if self.opened.is_none() || self.rendering.is_some() || self.current_preview().is_some() {
            return;
        }
        self.rendering = Some(Instant::now());
        ctx.request_repaint_after(NOTICEABLE);
        self.background.send(Request::Render(self.settings.clone()));
    }

    fn current_preview(&self) -> Option<&Preview> {
        self.preview
            .as_ref()
            .filter(|preview| preview.settings == self.settings)
    }

    /// `None` until there is an engraving for exactly the settings in the window.
    fn target(&self) -> Option<Target> {
        self.current_preview()?.toolpath.as_ref()?;
        let name = self.file_name.trim();
        let opened = self.opened.as_ref().filter(|_| !name.is_empty())?;
        Some(platform::target(&opened.source, format!("{name}.ngc")))
    }

    fn save_gcode(&mut self, target: Target) {
        self.busy = true;
        self.progress = 0.0;
        self.background.send(Request::Save(target));
    }

    fn receive(&mut self, ctx: &Context) {
        while let Ok(event) = self.receiver.try_recv() {
            match event {
                Event::Picked(Some(source)) => self.open(source),
                Event::Picked(None) => self.busy = false,
                Event::Reply(Reply::Progress(progress)) => self.progress = progress,
                Event::Reply(Reply::Opened(result)) => {
                    self.busy = false;
                    match result {
                        Ok(opened) => self.show(ctx, opened),
                        Err(error) => self.fail(&error),
                    }
                }
                Event::Reply(Reply::Rendered(settings, result)) => {
                    self.rendering = None;
                    self.show_preview(ctx, settings, result);
                }
                Event::Reply(Reply::Saved(result)) => {
                    self.busy = false;
                    match result {
                        Ok(saved) => self.status = platform::deliver(saved),
                        Err(error) => self.fail(&error),
                    }
                }
                Event::Crashed => {
                    self.background = Background::new(self.events.clone());
                    self.opened = None;
                    self.preview = None;
                    self.rendering = None;
                    self.busy = false;
                    self.fail(
                        "The browser probably ran out of memory. Choose a smaller width or \
                         resolution, then open the picture again.",
                    );
                }
            }
        }
    }

    fn show(&mut self, ctx: &Context, opened: worker::Opened) {
        let worker::Opened { source, thumbnail } = opened;
        self.file_name = platform::stem(&source);
        self.opened = Some(Opened {
            source,
            thumbnail: ctx.load_texture("picture", thumbnail, TextureOptions::LINEAR),
        });
        self.preview = None;
        self.progress = 0.0;
        self.settings.brightness = 0;
        self.settings.contrast = 0;
    }

    fn show_preview(
        &mut self,
        ctx: &Context,
        settings: Settings,
        result: Result<Rendered, String>,
    ) {
        self.progress = 0.0;
        let toolpath = match result {
            Ok(rendered) => {
                let Rendered { width, height, .. } = rendered;
                self.status = format!(
                    "{width} × {height} pixels, {} × {} mm, {}",
                    settings.width_mm,
                    height / settings.pixels_per_mm,
                    duration(rendered.minutes)
                );
                Some(ctx.load_texture("toolpath", rendered.toolpath, TextureOptions::LINEAR))
            }
            Err(error) => {
                self.fail(&error);
                None
            }
        };
        self.preview = Some(Preview { settings, toolpath });
    }

    fn fail(&mut self, error: &str) {
        self.progress = 0.0;
        self.status = format!("Error: {error}");
    }

    fn controls(&mut self, ui: &mut Ui) {
        Grid::new("settings").num_columns(3).show(ui, |ui| {
            ui.label("Picture");
            let browse = ui.button("Browse …");
            if browse
                .on_hover_text("Choose a JPG or PNG picture")
                .clicked()
            {
                self.busy = true;
                platform::pick(self.events.clone());
            }
            ui.end_row();

            let hint = "Name of the G-code file";
            let label = name(ui, "File name", hint);
            let spacing = ui.spacing();
            // As wide as a slider with its number.
            let width = spacing.slider_width + spacing.item_spacing.x + spacing.interact_size.x;
            let edit = TextEdit::singleline(&mut self.file_name)
                .desired_width(width)
                .align(Align2::LEFT_CENTER);
            ui.add(edit).labelled_by(label).on_hover_text(hint);
            ui.label(".ngc");
            ui.end_row();

            let settings = &mut self.settings;
            number_row(
                ui,
                "Width",
                &mut settings.width_mm,
                1..=500,
                "mm",
                "Width of the engraving. The height follows from the picture.",
            );
            number_row(
                ui,
                "Resolution",
                &mut settings.pixels_per_mm,
                1..=20,
                "px/mm",
                "More pixels show finer details, but the engraving takes longer. \
                 A pixel should not be narrower than the laser spot.",
            );
            let hint = "Number of shades from light to black";
            let label = name(ui, "Gray levels", hint);
            ui.horizontal(|ui| {
                let enabled = !settings.dithering;
                swipe_scrolls(ui, &mut settings.gray_levels, |ui, value| {
                    ui.add_enabled(enabled, DragValue::new(value).range(1..=20))
                })
                .labelled_by(label)
                .on_hover_text(hint)
                .on_disabled_hover_text("Not used with dithering, which engraves only black");
                ui.checkbox(&mut settings.dithering, "Dithering")
                    .on_hover_text(
                        "Shows gray as a pattern of black dots. \
                         For materials that hardly show gray levels.",
                    );
            });
            ui.checkbox(&mut settings.invert, "Invert").on_hover_text(
                "Engraves the light areas instead of the dark ones. \
                 For materials that turn lighter, such as slate.",
            );
            ui.end_row();

            slider_row(
                ui,
                "Brightness",
                &mut settings.brightness,
                "Makes the shades between black and white lighter or darker",
            );
            slider_row(
                ui,
                "Contrast",
                &mut settings.contrast,
                "Makes the shades between black and white differ more or less",
            );
            range_row(
                ui,
                "Intensity",
                &mut settings.intensity,
                1..=100,
                "%",
                ["Laser power for light areas", "Laser power for black areas"],
            );
            range_row(
                ui,
                "Speed",
                &mut settings.speed,
                1..=10_000,
                "mm/min",
                [
                    "Speed for black areas. Slower burns darker.",
                    "Speed for light areas. Faster burns lighter.",
                ],
            );

            ui.label("Offset");
            ui.horizontal(|ui| {
                let hint = "Moves the engraving to the right, away from X0";
                number(ui, "X", &mut settings.offset_x_mm, 0..=1000, hint);
                let hint = "Moves the engraving up, away from Y0";
                number(ui, "Y", &mut settings.offset_y_mm, 0..=1000, hint);
            });
            ui.label("mm");
            ui.end_row();

            number_row(
                ui,
                "Run-up",
                &mut settings.run_up_mm,
                0..=50,
                "mm",
                "Distance before and after each row in which the laser is off. \
                 It gives the machine time to reach its speed, which avoids dark edges.",
            );
            number_row(
                ui,
                "Full power",
                &mut settings.max_power,
                1..=100_000,
                "S ($30)",
                "S value for 100 % laser power. It must match the grbl setting $30.",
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
        let reset = ui.button("Reset settings");
        if reset
            .on_hover_text("Restores the defaults, which suit engraving wood")
            .clicked()
        {
            self.settings = Settings::default();
        }
    }

    /// `fill`: takes the whole width instead of only what the settings need.
    fn scrolling_controls(&mut self, ui: &mut Ui, fill: bool) {
        let area = ScrollArea::vertical().auto_shrink([!fill, true]);
        area.show(ui, |ui| {
            ui.add_space(8.0);
            ui.add_enabled_ui(!self.busy, |ui| self.controls(ui));
        });
    }

    fn previews(&mut self, ui: &mut Ui, mut size: Vec2, both: bool) {
        if !both {
            let switch = ui.horizontal(|ui| {
                ui.selectable_value(&mut self.shown, Shown::Toolpath, "G-code")
                    .on_hover_text("Shows what the laser does");
                ui.selectable_value(&mut self.shown, Shown::Picture, "Picture")
                    .on_hover_text("Shows the picture you opened");
            });
            size.y -= switch.response.rect.height();
        }
        size.y -= ui.spacing().item_spacing.y;
        if both {
            size.y /= 2.0;
        }
        if both || self.shown == Shown::Picture {
            let thumbnail = self.opened.as_ref().map(|opened| &opened.thumbnail);
            preview_box(ui, size, thumbnail, "Picture");
        }
        if both || self.shown == Shown::Toolpath {
            // Stays visible while the next preview is calculated.
            let toolpath = self.preview.as_ref().and_then(|p| p.toolpath.as_ref());
            preview_box(ui, size, toolpath, "G-code");
        }
    }

    fn actions(&mut self, ui: &mut Ui) {
        // A fixed height: a centered layout would otherwise claim the whole window.
        let size = Vec2::new(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
            if platform::OWN_WINDOW {
                let close = ui.button("Close").on_hover_text("Closes the program");
                if close.clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            }
            let target = self.target().filter(|_| !self.busy);
            let button = ui
                .add_enabled(target.is_some(), Button::new("Save G-code"))
                .on_hover_text(platform::SAVE_HINT)
                .on_disabled_hover_text("Possible once a picture is open and its preview is ready");
            if let Some(target) = target.filter(|_| button.clicked()) {
                if platform::exists(&target) {
                    self.replace = Some(target);
                } else {
                    self.save_gcode(target);
                }
            }
            ui.add(ProgressBar::new(self.progress).show_percentage());
        });
    }

    fn ask_to_replace(&mut self, ctx: &Context) {
        let Some(target) = self.replace.take() else {
            return;
        };
        let name = self.file_name.trim();
        let modal = Modal::new(Id::unique("replace")).show(ctx, |ui| {
            ui.label(format!("{name}.ngc already exists. Replace it?"));
            ui.horizontal(|ui| {
                let replace = ui.button("Replace");
                let replace = replace.on_hover_text("Overwrites the existing file");
                let cancel = ui.button("Cancel");
                let cancel = cancel.on_hover_text("Keeps the existing file");
                (replace.clicked(), cancel.clicked())
            })
            .inner
        });
        let (replace, cancel) = modal.inner;
        if replace {
            self.save_gcode(target);
        } else if !cancel && !modal.should_close() {
            self.replace = Some(target);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.receive(ui.ctx());

        let window = ui.available_size();
        let beside = window.x >= BESIDE_MIN_WIDTH;
        if !beside {
            // Fits phones from 320 points width, but high enough for fingers.
            let spacing = ui.spacing_mut();
            spacing.item_spacing.x = 6.0;
            spacing.interact_size = Vec2::new(52.0, 36.0);
            spacing.slider_width = 114.0;
        }

        show_fitted(ui, Panel::bottom("actions"), |ui| {
            ui.add_space(6.0);
            self.actions(ui);
            let slow = |start: Instant| start.elapsed() >= NOTICEABLE;
            let status = if self.rendering.is_some_and(slow) {
                "Calculating …"
            } else {
                &self.status
            };
            if platform::OWN_WINDOW {
                ui.label(status);
            } else {
                Sides::new().height(0.0).shrink_left().wrap().show(
                    ui,
                    |ui| ui.label(status),
                    version,
                );
            }
            ui.add_space(2.0);
        });
        if beside {
            Panel::left("controls")
                .resizable(false)
                .show(ui, |ui| self.scrolling_controls(ui, false));
            CentralPanel::default().show(ui, |ui| {
                self.previews(ui, ui.available_size(), window.y >= BOTH_MIN_HEIGHT);
            });
        } else {
            show_fitted(ui, Panel::top("previews").resizable(false), |ui| {
                ui.add_space(4.0);
                let width = ui.available_width();
                self.previews(ui, Vec2::new(width, width.min(window.y * 0.4)), false);
                ui.add_space(4.0);
            });
            CentralPanel::default().show(ui, |ui| {
                // Swipes beside the settings scroll, too.
                self.scrolling_controls(ui, true);
            });
        }
        self.ask_to_replace(ui.ctx());
        self.update_preview(ui.ctx());
    }

    fn save(&mut self, storage: &mut dyn Storage) {
        // These two belong to one picture.
        let settings = Settings {
            brightness: 0,
            contrast: 0,
            ..self.settings.clone()
        };
        eframe::set_value(storage, platform::SETTINGS_KEY, &settings);
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

/// Panels get the height that their content had in the last frame. If it has changed, this draws
/// the frame again, because the wrong height would otherwise stay until the next input.
fn show_fitted(ui: &mut Ui, panel: Panel, add_contents: impl FnOnce(&mut Ui)) {
    let response = panel.show(ui, add_contents).response;
    let id = response.id.with("height");
    let height = response.rect.height();
    if ui.data(|data| data.get_temp(id)) != Some(height) {
        ui.data_mut(|data| data.insert_temp(id, height));
        ui.ctx().request_discard("a panel has a new height");
    }
}

/// The name of a setting. A tap on it opens the hint, because touch screens have no mouse over.
fn name(ui: &mut Ui, name: &str, hint: &str) -> Id {
    let label = ui
        .add(Label::new(name).sense(Sense::CLICK))
        .on_hover_text(hint);
    Popup::from_toggle_button_response(&label)
        .width(ui.spacing().tooltip_width)
        .show(|ui| ui.label(hint));
    label.id
}

/// Leads to the release with its changes and the desktop programs.
fn version(ui: &mut Ui) {
    const RELEASE: &str = concat!(
        env!("CARGO_PKG_REPOSITORY"),
        "/releases/tag/v",
        env!("CARGO_PKG_VERSION")
    );
    let link = Hyperlink::from_label_and_url(concat!("v", env!("CARGO_PKG_VERSION")), RELEASE);
    ui.add(link.open_in_new_tab(true))
        .on_hover_text("Shows what is new and the programs for Windows and Linux");
}

fn duration(minutes: f64) -> String {
    let minutes = minutes.round() as u64;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "less than 1 min".to_owned(),
        (0, minutes) => format!("about {minutes} min"),
        (hours, minutes) => format!("about {hours} h {minutes} min"),
    }
}

fn number_row(
    ui: &mut Ui,
    label: &str,
    value: &mut u32,
    range: RangeInclusive<u32>,
    unit: &str,
    hint: &str,
) {
    number(ui, label, value, range, hint);
    ui.label(unit);
    ui.end_row();
}

fn slider_row(ui: &mut Ui, label: &str, value: &mut i32, hint: &str) {
    let label = name(ui, label, hint);
    swipe_scrolls(ui, value, |ui, value| {
        ui.add(Slider::new(value, -100..=100))
    })
    .labelled_by(label)
    .on_hover_text(hint);
    ui.end_row();
}

/// `hints` are for the minimum and the maximum.
fn range_row(
    ui: &mut Ui,
    label: &str,
    value: &mut MinMax,
    range: RangeInclusive<u32>,
    unit: &str,
    hints: [&str; 2],
) {
    ui.label(label);
    ui.horizontal(|ui| {
        number(ui, "Min.", &mut value.min, range.clone(), hints[0]);
        number(ui, "Max.", &mut value.max, range, hints[1]);
    });
    ui.label(unit);
    ui.end_row();
}

fn number(ui: &mut Ui, label: &str, value: &mut u32, range: RangeInclusive<u32>, hint: &str) {
    let label = name(ui, label, hint);
    swipe_scrolls(ui, value, |ui, value| {
        ui.add(DragValue::new(value).range(range))
    })
    .labelled_by(label)
    .on_hover_text(hint);
}

/// Lets a vertical swipe on a touch screen scroll even if it starts on a setting. The setting
/// would otherwise change unnoticed.
fn swipe_scrolls<T: Copy + Send + Sync + 'static>(
    ui: &mut Ui,
    value: &mut T,
    add: impl FnOnce(&mut Ui, &mut T) -> Response,
) -> Response {
    #[derive(Clone, Copy)]
    struct Swipe<T> {
        start: T,
        /// Decided once per swipe, as soon as the finger has clearly moved.
        vertical: Option<bool>,
    }

    let before = *value;
    let response = add(ui, value);
    if !response.dragged() && !response.drag_stopped() {
        return response;
    }
    let id = response.id.with("swipe");
    let mut swipe = ui
        .data(|data| data.get_temp::<Swipe<T>>(id))
        .filter(|_| !response.drag_started())
        .unwrap_or(Swipe {
            start: before,
            vertical: None,
        });
    if swipe.vertical.is_none()
        && ui.input(|input| input.any_touches() && input.pointer.is_decidedly_dragging())
        && let Some(moved) = response.total_drag_delta()
    {
        swipe.vertical = Some(moved.y.abs() > moved.x.abs());
    }
    if swipe.vertical == Some(true) {
        *value = swipe.start;
        let delta = Vec2::new(0.0, response.drag_delta().y);
        ui.scroll_with_delta_animation(delta, ScrollAnimation::none());
    }
    ui.data_mut(|data| data.insert_temp(id, swipe));
    response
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
