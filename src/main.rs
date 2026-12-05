#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Image Models: download / switch / delete local image models for stable-diffusion.cpp
//! and generate images with the active one. The active model is written to
//! %USERPROFILE%\sd-cpp\active.cmd, which gen-image.cmd (used by OpenCode and the terminal) also reads.

mod catalog;
mod history;
mod jobs;
mod story;

use catalog::{DURATIONS, ENGINE, PRESETS, Preset, SIZES, VIDEO_SIZES, gb};
use eframe::egui::{self, Color32, RichText, Stroke, vec2};
use history::{History, Meta};
use jobs::{Download, Enhance, Gen, Reference, Shared, Update};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const BG: Color32 = Color32::from_rgb(20, 20, 26);
const SIDEBAR: Color32 = Color32::from_rgb(25, 25, 32);
const CARD: Color32 = Color32::from_rgb(33, 33, 42);
const BORDER: Color32 = Color32::from_rgb(52, 52, 64);
const INPUT: Color32 = Color32::from_rgb(15, 15, 20);
const ACCENT: Color32 = Color32::from_rgb(118, 92, 255);
const ACCENT_SOFT: Color32 = Color32::from_rgb(175, 158, 255);
const OK: Color32 = Color32::from_rgb(90, 205, 130);
const WARN: Color32 = Color32::from_rgb(240, 185, 80);
const ERR: Color32 = Color32::from_rgb(245, 110, 110);
const TAG: Color32 = Color32::from_rgb(150, 175, 210);
const THUMB: f32 = 150.0;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Create,
    History,
    Story,
    Browse,
}

fn setup_style(ctx: &egui::Context) {
    use egui::{FontId, TextStyle};
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.text_styles.insert(TextStyle::Heading, FontId::proportional(21.0));
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.5));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.5));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.extreme_bg_color = INPUT;
        v.faint_bg_color = CARD;
        v.hyperlink_color = ACCENT_SOFT;
        v.selection.bg_fill = ACCENT.gamma_multiply(0.6);
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        v.window_corner_radius = 10.into();
        v.menu_corner_radius = 8.into();
        let w = &mut v.widgets;
        for wv in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            wv.corner_radius = 8.into();
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER); // panel borders and separators
        w.inactive.weak_bg_fill = Color32::from_rgb(46, 46, 58);
        w.inactive.bg_fill = Color32::from_rgb(46, 46, 58);
        w.hovered.weak_bg_fill = Color32::from_rgb(62, 62, 78);
        w.hovered.bg_fill = Color32::from_rgb(62, 62, 78);
        w.active.weak_bg_fill = ACCENT;
        w.active.bg_fill = ACCENT;
    });
}

fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).strong().color(Color32::WHITE)).fill(ACCENT)
}

fn card(highlight: Option<Color32>) -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(if highlight.is_some() { 1.5 } else { 1.0 }, highlight.unwrap_or(BORDER)))
        .corner_radius(12)
        .inner_margin(14)
}

fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.18))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(7, 2))
        .show(ui, |ui| ui.label(RichText::new(text).small().strong().color(color)));
}

fn dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

/// Lay out `add` in the middle of the remaining space.
fn centered(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let h = ui.available_height();
    ui.vertical_centered(|ui| {
        ui.add_space((h / 2.0 - 50.0).max(0.0));
        add(ui);
    });
}

fn texture(ctx: &egui::Context, name: &str, img: image::RgbaImage) -> egui::TextureHandle {
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    ctx.load_texture(name, color, egui::TextureOptions::LINEAR)
}

/// An image, or a video's first frame.
fn load_texture(ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
    Some(texture(ctx, "preview", history::picture(path)?.to_rgba8()))
}

fn duration_text(secs: f64) -> String {
    if secs < 90.0 { format!("{secs:.0} dtk") } else { format!("{:.0} mnt", secs / 60.0) }
}

/// Progress bar, speed and a cancel button while a download runs; its error once it failed.
/// Returns true while it runs.
fn download_progress(ui: &mut egui::Ui, dl: Option<&Shared<Download>>, dir: &Path) -> bool {
    let Some(dl) = dl else { return false };
    let mut d = dl.lock().unwrap();
    if let Some(e) = &d.error {
        let color = if d.cancelled() { ui.visuals().weak_text_color() } else { ERR };
        ui.label(RichText::new(e).small().color(color));
        return false;
    }
    if !d.running() {
        return false;
    }
    let got = d.progress(dir);
    let speed = d.speed(got);
    let frac = if d.total > 0 { got as f32 / d.total as f32 } else { 0.0 };
    let mut text = format!("{:.0}%  ·  {:.2} / {:.2} GB", frac * 100.0, gb(got), gb(d.total));
    if speed > 0.0 {
        let left = d.total.saturating_sub(got) as f64 / speed;
        text += &format!("  ·  {:.1} MB/s  ·  sisa ~{}", speed / 1e6, duration_text(left));
    }
    ui.add(egui::ProgressBar::new(frac).fill(ACCENT).text(RichText::new(text).small()));
    if ui.button("Batal").on_hover_text("Bagian yang sudah terunduh disimpan, bisa dilanjutkan nanti").clicked() {
        d.cancel();
    }
    true
}

struct App {
    base: PathBuf,
    models: PathBuf,
    active: Option<String>,
    downloads: HashMap<&'static str, Shared<Download>>,
    engine: Option<Shared<Download>>,
    job: Shared<Gen>,
    update: Shared<Update>,
    enhance: Shared<Enhance>,
    /// The prompt before Claude rewrote it, for "Kembalikan".
    prompt_before: Option<String>,
    enhance_error: Option<String>,
    prompt: String,
    size: usize,
    outdir: String,
    preview: Option<(PathBuf, egui::TextureHandle)>,
    logo: egui::TextureHandle,
    confirm_delete: Option<&'static str>,
    msg: String,
    tab: Tab,
    history: Option<History>,
    /// Image picked in Riwayat.
    selected: Option<PathBuf>,
    confirm_delete_image: bool,
    /// "Gambar acuan": the file and a small preview.
    reference: Option<(PathBuf, egui::TextureHandle)>,
    /// img2img: how much the picture may change.
    strength: f32,
    /// Set by the file dialog's thread.
    picked: Shared<Option<PathBuf>>,
    /// Buat gambar makes a clip with the video model instead of a picture.
    video: bool,
    /// Index into DURATIONS.
    duration: usize,
    story: story::Story,
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        let base = catalog::base_dir();
        let update = Arc::new(Mutex::new(Update::Checking));
        jobs::check_update(ctx.clone(), update.clone());
        let logo = image::load_from_memory(include_bytes!("../assets/icon.png")).expect("embedded icon").to_rgba8();
        let app = Self {
            active: catalog::read_active(&base),
            outdir: base.join("output").display().to_string(),
            models: base.join("models"),
            base,
            downloads: HashMap::new(),
            engine: None,
            job: Arc::default(),
            update,
            enhance: Arc::default(),
            prompt_before: None,
            enhance_error: None,
            prompt: String::new(),
            size: 0,
            preview: None,
            logo: texture(ctx, "logo", logo),
            confirm_delete: None,
            msg: String::new(),
            tab: Tab::Create,
            history: None,
            selected: None,
            confirm_delete_image: false,
            reference: None,
            strength: 0.75,
            picked: Arc::default(),
            video: false,
            duration: 0,
            story: Default::default(),
        };
        // Rewrite active.cmd so gen-image picks up argument changes from a newer app version.
        if let Some(p) = app.active_preset() {
            let _ = app.write_active(p);
        }
        app
    }

    fn write_active(&self, p: &Preset) -> std::io::Result<()> {
        fs::create_dir_all(&self.base)?;
        fs::write(self.base.join("active.cmd"), catalog::active_cmd(&self.models, p))
    }

    fn active_preset(&self) -> Option<&'static Preset> {
        self.active.as_deref().and_then(catalog::find)
    }

    /// The model Buat gambar uses: the video model in Video mode, else the active image model.
    fn create_model(&self) -> Option<&'static Preset> {
        if self.video { catalog::video_model(&self.models) } else { self.active_preset() }
    }

    fn out_size(&self) -> (u32, u32) {
        if self.video { VIDEO_SIZES[self.size] } else { (SIZES[self.size].2, SIZES[self.size].3) }
    }

    fn engine_ok(&self) -> bool {
        catalog::sd_cli(&self.base).exists()
    }

    fn any_download(&self) -> bool {
        self.downloads.values().chain(self.engine.iter()).any(|d| d.lock().unwrap().running())
    }

    fn set_active(&mut self, p: &'static Preset) {
        match self.write_active(p) {
            Ok(()) => {
                self.active = Some(p.id.to_string());
                self.msg = format!("{} sekarang aktif. OpenCode ikut memakai model ini.", p.name);
            }
            Err(e) => self.msg = format!("Gagal menyimpan model aktif: {e}"),
        }
    }

    /// Use `path` as "Gambar acuan" and pick the size closest to its shape.
    fn set_reference(&mut self, ctx: &egui::Context, path: PathBuf) {
        let ext_ok = path.extension().is_some_and(|x| ["png", "jpg", "jpeg"].iter().any(|e| x.eq_ignore_ascii_case(e)));
        let Some(img) = ext_ok.then(|| image::open(&path).ok()).flatten() else {
            self.msg = "Gambar acuan harus file PNG atau JPG.".into();
            return;
        };
        let aspect = img.width() as f32 / img.height() as f32;
        let off = |i: usize| ((SIZES[i].2 as f32 / SIZES[i].3 as f32) / aspect).ln().abs();
        self.size = (0..SIZES.len()).min_by(|&a, &b| off(a).total_cmp(&off(b))).unwrap_or(0);
        self.reference = Some((path, texture(ctx, "reference", img.thumbnail(160, 160).to_rgba8())));
        self.tab = Tab::Create;
        self.msg = "Gambar acuan dipasang; ukuran disesuaikan dengan bentuknya.".into();
    }

    /// Why Generate can't run right now, if it can't.
    fn blocker(&self, active: Option<&Preset>) -> Option<&'static str> {
        if !self.engine_ok() {
            return Some("Pasang mesin gambar dulu (panel kiri).");
        }
        match active {
            None if self.video => Some("Pasang Wan 2.2 di tab Jelajahi model untuk membuat video."),
            None => Some("Unduh model dulu di tab Jelajahi model."),
            Some(p) if !catalog::installed(&self.models, p) => Some("Model aktif belum terunduh lengkap."),
            _ if self.prompt.trim().is_empty() => Some("Tulis prompt dulu."),
            _ if self.enhance.lock().unwrap().running => Some("Tunggu Claude selesai menulis prompt."),
            _ => None,
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let logo = egui::load::SizedTexture::new(self.logo.id(), vec2(26.0, 26.0));
            ui.add(egui::Image::from_texture(logo));
            ui.label(RichText::new("Image Models").size(18.0).strong());
            ui.label(RichText::new(format!("v{VERSION}")).small().weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.link("GitHub").on_hover_text("Kode sumber dan rilis").clicked() {
                    jobs::open(format!("https://github.com/{}", jobs::REPO));
                }
                let update = self.update.lock().unwrap().clone();
                if let Update::Available(tag) = update {
                    let btn = ui.add(primary(&format!("Update {tag} tersedia")));
                    if btn.on_hover_text("Buka halaman rilis untuk mengunduh versi baru").clicked() {
                        jobs::open(format!("https://github.com/{}/releases/latest", jobs::REPO));
                    }
                }
            });
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let engine = self.engine_ok();
            dot(ui, if engine { OK } else { WARN });
            ui.label(RichText::new(if engine { "Mesin siap" } else { "Mesin belum terpasang" }).small());
            ui.separator();
            let active = match self.active_preset() {
                Some(p) => format!("Model aktif: {}", p.name),
                None => "Belum ada model aktif".into(),
            };
            ui.label(RichText::new(active).small());
            if !self.msg.is_empty() {
                ui.separator();
                ui.label(RichText::new(&self.msg).small().weak());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let text = match &*self.update.lock().unwrap() {
                    Update::Checking => "Mengecek update...",
                    Update::Latest => "Versi terbaru",
                    Update::Available(_) => "Ada versi baru",
                    Update::Unknown => "",
                };
                ui.label(RichText::new(text).small().weak());
            });
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Model saya").heading());
        ui.label(RichText::new("Model aktif juga dipakai OpenCode lewat gen-image.").small().weak());
        ui.add_space(6.0);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let installing = self.engine.as_ref().is_some_and(|e| e.lock().unwrap().running());
            if !self.engine_ok() || installing {
                self.engine_card(ui);
                ui.add_space(10.0);
            }
            let mine: Vec<&'static Preset> = PRESETS
                .iter()
                .filter(|p| {
                    catalog::installed(&self.models, p)
                        || self.downloads.get(p.id).is_some_and(|d| d.lock().unwrap().running())
                })
                .collect();
            if mine.is_empty() {
                card(None).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Belum ada model").size(15.5).strong());
                    ui.label(RichText::new("Pilih dan unduh model di tab Jelajahi model.").weak());
                    if ui.add(primary("Jelajahi model")).clicked() {
                        self.open_tab(Tab::Browse, ui.ctx());
                    }
                });
                return;
            }
            for p in mine {
                self.preset_card(ui, p, false);
                ui.add_space(10.0);
            }
            let more = PRESETS.len() - PRESETS.iter().filter(|p| catalog::installed(&self.models, p)).count();
            if more > 0 && ui.button(format!("Jelajahi {more} model lain")).clicked() {
                self.open_tab(Tab::Browse, ui.ctx());
            }
        });
    }

    fn open_tab(&mut self, tab: Tab, ctx: &egui::Context) {
        self.tab = tab;
        if tab == Tab::History {
            self.refresh_history(ctx);
        }
    }

    /// Reload Riwayat when the folder's PNGs changed.
    fn refresh_history(&mut self, ctx: &egui::Context) {
        let paths = history::list(Path::new(self.outdir.trim()));
        if self.history.as_ref().map(History::paths) != Some(paths.clone()) {
            self.history = Some(History::load(ctx, paths));
        }
    }

    fn engine_card(&mut self, ui: &mut egui::Ui) {
        card(Some(WARN)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Pasang mesin gambar dulu").size(15.5).strong());
            let size = ENGINE.size as f64 / 1e6;
            ui.label(
                RichText::new(format!("stable-diffusion.cpp (Vulkan) menjalankan model di GPU. Cukup sekali, {size:.0} MB."))
                    .weak(),
            );
            if download_progress(ui, self.engine.as_ref(), &self.base) {
                return;
            }
            if ui.add(primary("Pasang mesin")).clicked() {
                let st = Arc::new(Mutex::new(Download::default()));
                self.engine = Some(st.clone());
                jobs::install_engine(ui.ctx().clone(), self.base.clone(), st);
            }
        });
    }

    /// `detailed`: the Jelajahi version, with tags, license and a link to the model page.
    fn preset_card(&mut self, ui: &mut egui::Ui, p: &'static Preset, detailed: bool) {
        let is_installed = catalog::installed(&self.models, p);
        let is_active = self.active.as_deref() == Some(p.id);
        let dl = self.downloads.get(p.id).cloned();
        let missing = catalog::missing_bytes(&self.models, p);
        let can_delete = !is_active && !self.any_download() && !self.job.lock().unwrap().running;

        card(is_active.then_some(ACCENT)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(p.name).size(15.5).strong());
                if is_active {
                    badge(ui, "AKTIF", ACCENT_SOFT);
                }
            });
            if detailed {
                ui.horizontal_wrapped(|ui| p.tags.iter().for_each(|t| badge(ui, t, TAG)));
            }
            ui.label(RichText::new(p.desc).weak());
            ui.horizontal(|ui| {
                let (color, text) = if is_installed {
                    (OK, format!("Terpasang  ·  {:.1} GB", gb(catalog::total_bytes(p))))
                } else {
                    (Color32::GRAY, format!("Belum diunduh  ·  perlu {:.1} GB", gb(missing)))
                };
                dot(ui, color);
                ui.label(RichText::new(text).small());
            });
            if detailed {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Lisensi: {}", p.license)).small().weak());
                    let url = catalog::page_url(p);
                    if ui.link(RichText::new("Halaman model").small()).on_hover_text(url).clicked() {
                        jobs::open(url);
                    }
                });
            }
            if download_progress(ui, dl.as_ref(), &self.models) {
                return;
            }
            ui.horizontal(|ui| {
                if !is_installed {
                    let label = if catalog::has_partial(&self.models, p) { "Lanjutkan download" } else { "Download" };
                    if ui.add(primary(&format!("{label}  ·  {:.1} GB", gb(missing)))).clicked() {
                        let st = Arc::new(Mutex::new(Download::default()));
                        self.downloads.insert(p.id, st.clone());
                        jobs::download_preset(ui.ctx().clone(), self.models.clone(), p, st);
                    }
                    return;
                }
                if p.video {
                    ui.label(RichText::new("Dipakai di mode Video dan tab Cerita").small().color(ACCENT_SOFT));
                } else if is_active {
                    ui.label(RichText::new("Sedang dipakai").small().color(ACCENT_SOFT));
                } else if ui.add(primary("Pakai model ini")).clicked() {
                    self.set_active(p);
                }
                if !can_delete {
                    return;
                }
                if self.confirm_delete == Some(p.id) {
                    ui.label(RichText::new("Hapus file model?").small());
                    let yes = egui::Button::new(RichText::new("Ya, hapus").color(Color32::WHITE)).fill(ERR.gamma_multiply(0.75));
                    if ui.add(yes).clicked() {
                        catalog::delete_preset(&self.models, p);
                        self.confirm_delete = None;
                        self.msg = format!("{} dihapus.", p.name);
                    }
                    if ui.button("Batal").clicked() {
                        self.confirm_delete = None;
                    }
                } else if ui
                    .button("Hapus")
                    .on_hover_text("Hapus file model dari disk. File yang dipakai model lain tetap disimpan.")
                    .clicked()
                {
                    self.confirm_delete = Some(p.id);
                }
            });
        });
    }

    fn main_area(&mut self, ui: &mut egui::Ui) {
        let active = self.create_model();
        let (running, result) = {
            let g = self.job.lock().unwrap();
            (g.running, g.result.clone())
        };
        ui.horizontal(|ui| {
            for (video, name) in [(false, "Gambar"), (true, "Video")] {
                if ui.selectable_label(self.video == video, RichText::new(name).strong()).clicked() {
                    self.video = video;
                }
            }
            if self.video {
                let note = "Klip pendek 480p. Pakai gambar acuan sebagai frame pertama, atau tab Cerita untuk video beberapa adegan.";
                ui.label(RichText::new(note).small().weak());
            }
        });

        // Take Ctrl+Enter before the text box would turn it into a newline.
        let submit = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        ui.add(
            egui::TextEdit::multiline(&mut self.prompt)
                .hint_text(match (active, self.reference.is_some()) {
                    (None, _) => "Unduh atau pilih model dulu.",
                    (Some(p), true) if p.video => "Tulis gerakannya, contoh: she turns toward us and smiles, hair moving in the wind, slow push-in",
                    (Some(p), true) if p.edit => {
                        "Tulis perubahannya, contoh: make the background a beach at sunset, keep the person the same"
                    }
                    (Some(_), true) => "Tulis gambar yang diinginkan, contoh: a watercolor painting of this scene",
                    (Some(p), false) => p.prompt_hint,
                })
                .desired_rows(4)
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::same(10)),
        );
        self.enhance_row(ui, active);
        self.reference_row(ui, active);
        ui.horizontal(|ui| {
            ui.label("Ukuran");
            for (i, (name, ratio, w, h)) in SIZES.iter().enumerate() {
                let (w, h) = if self.video { VIDEO_SIZES[i] } else { (*w, *h) };
                let label = if self.video { name.to_string() } else { format!("{name}  {ratio}") };
                if ui.selectable_label(self.size == i, label).on_hover_text(format!("{w} × {h} px")).clicked() {
                    self.size = i;
                }
            }
        });
        if self.video {
            ui.horizontal(|ui| {
                ui.label("Durasi");
                for (i, (label, ..)) in DURATIONS.iter().enumerate() {
                    if ui.selectable_label(self.duration == i, *label).clicked() {
                        self.duration = i;
                    }
                }
                let (w, h) = self.out_size();
                let eta = DURATIONS[self.duration].2;
                ui.label(RichText::new(format!("{w} × {h}, {} fps  ·  {eta} di GPU 16 GB", catalog::FPS)).small().weak());
            });
        }
        ui.horizontal(|ui| {
            ui.label("Simpan ke");
            let width = (ui.available_width() - 120.0).max(160.0);
            ui.add(egui::TextEdit::singleline(&mut self.outdir).desired_width(width));
            if ui.button("Buka folder").clicked() {
                let _ = fs::create_dir_all(self.outdir.trim());
                jobs::open(self.outdir.trim());
            }
        });
        ui.add_space(4.0);

        if running {
            self.progress(ui);
        } else {
            let blocker = self.blocker(active);
            ui.horizontal(|ui| {
                let go = ui.add_enabled(blocker.is_none(), primary("Generate").min_size(vec2(150.0, 36.0)));
                if let (Some(p), None, true) = (active, blocker, go.clicked() || submit) {
                    self.preview = None; // dropping the handle frees the old texture
                    let out = PathBuf::from(self.outdir.trim());
                    let reference = self.reference.as_ref().map(|(path, _)| Reference { path: path.clone(), strength: self.strength });
                    let (ctx, prompt, frames) = (ui.ctx().clone(), self.prompt.clone(), DURATIONS[self.duration].1);
                    jobs::generate(ctx, self.base.clone(), p, prompt, self.out_size(), reference, frames, out, self.job.clone());
                }
                ui.label(RichText::new(blocker.unwrap_or("atau tekan Ctrl+Enter")).small().weak());
            });
        }

        ui.add_space(6.0);
        egui::Frame::new()
            .fill(INPUT)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(12)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                if running {
                    centered(ui, |ui| {
                        ui.add(egui::Spinner::new().size(36.0).color(ACCENT_SOFT));
                        let what = if self.video { "video (beberapa menit)" } else { "gambar" };
                        ui.label(RichText::new(format!("Sedang membuat {what}...")).weak());
                    });
                    return;
                }
                match result {
                    Some(Ok((path, took))) => self.result_view(ui, &path, took),
                    Some(Err(e)) => centered(ui, |ui| {
                        ui.label(RichText::new("Gagal").strong().color(ERR));
                        ui.label(RichText::new(e).color(ERR));
                    }),
                    None => {
                        let logo = egui::load::SizedTexture::new(self.logo.id(), vec2(56.0, 56.0));
                        centered(ui, |ui| {
                            ui.add(egui::Image::from_texture(logo).tint(Color32::from_white_alpha(90)));
                            let what = if self.video { "video" } else { "gambar" };
                            ui.label(RichText::new(format!("Hasil {what} akan muncul di sini")).size(16.0).weak());
                            ui.label(RichText::new("Tulis prompt, pilih ukuran, lalu tekan Generate.").small().weak());
                        });
                    }
                }
            });
    }

    /// Progress and Batal while a generation, or a Cerita batch, runs.
    fn progress(&mut self, ui: &mut egui::Ui) {
        let (status, step, started, batch) = {
            let g = self.job.lock().unwrap();
            (g.status.clone(), g.step, g.started, g.batch)
        };
        ui.horizontal(|ui| {
            let secs = duration_text(started.map_or(0.0, |t| t.elapsed().as_secs_f64()));
            let item = batch.map_or(String::new(), |(i, n)| format!("{i} dari {n}  ·  "));
            let (frac, text) = match step {
                Some((a, b)) => (a as f32 / b as f32, format!("{item}Langkah {a}/{b}  ·  {secs}")),
                None => (0.0, format!("{item}Menyiapkan  ·  {secs}")),
            };
            let bar = egui::ProgressBar::new(frac).fill(ACCENT).text(text).desired_width(ui.available_width() - 90.0);
            ui.add(bar);
            if ui.button("Batal").clicked() {
                self.job.lock().unwrap().cancel();
            }
        });
        ui.label(RichText::new(&status).small().weak());
    }

    fn tab_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let tabs = [(Tab::Create, "Buat"), (Tab::Story, "Cerita"), (Tab::History, "Riwayat"), (Tab::Browse, "Jelajahi model")];
            for (tab, name) in tabs {
                if ui.selectable_label(self.tab == tab, RichText::new(name).size(16.0)).clicked() {
                    self.open_tab(tab, ui.ctx());
                }
            }
            if let (Tab::Create, Some(p)) = (self.tab, self.create_model()) {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| badge(ui, p.name, ACCENT_SOFT));
            }
        });
        ui.add_space(4.0);
    }

    fn browse_view(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("Semua model jalan lokal di GPU kamu. Ukuran = unduhan sekali; file yang sama dipakai bersama.")
                .small()
                .weak(),
        );
        ui.add_space(4.0);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.columns(2, |cols| {
                for (i, p) in PRESETS.iter().enumerate() {
                    // columns() lays out justified, which would also justify the wrapped description text
                    cols[i % 2].with_layout(egui::Layout::top_down(egui::Align::Min), |ui| self.preset_card(ui, p, true));
                    cols[i % 2].add_space(10.0);
                }
            });
        });
    }

    fn history_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(h) = &mut self.history else { return };
        h.poll(&ctx);
        let count = h.items.len();
        let picked = h.items.iter().find(|i| Some(&i.path) == self.selected.as_ref());
        let picked = picked.map(|i| (i.path.clone(), i.meta.clone()));
        let mut refresh = false;
        ui.horizontal(|ui| {
            let n = if count == history::MAX_ITEMS { format!("{count} hasil terbaru") } else { format!("{count} hasil") };
            ui.label(RichText::new(format!("{n} di {}", self.outdir.trim())).small().weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                refresh = ui.button("Muat ulang").clicked();
            });
        });
        if let Some((path, meta)) = picked {
            refresh |= self.history_detail(ui, &path, meta);
            ui.add_space(6.0);
        }
        if refresh {
            self.refresh_history(&ctx);
        }
        let Some(h) = &self.history else { return };
        if h.items.is_empty() {
            centered(ui, |ui| {
                ui.label(RichText::new("Belum ada gambar atau video di folder ini").size(16.0).weak());
                ui.label(RichText::new("Hasil yang kamu buat akan muncul di sini.").small().weak());
            });
            return;
        }
        let mut clicked = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for item in &h.items {
                    let (rect, resp) = ui.allocate_exact_size(vec2(THUMB, THUMB), egui::Sense::click());
                    let name = item.path.file_name().unwrap_or_default().to_string_lossy();
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                    let painter = ui.painter();
                    painter.rect_filled(rect, 8, CARD);
                    match &item.thumb {
                        Some(tex) => {
                            let s = tex.resolution_vec2();
                            let fit = (rect.width() - 6.0) / s.x.max(s.y);
                            let img = egui::Image::from_texture(egui::load::SizedTexture::from_handle(tex)).corner_radius(6);
                            img.paint_at(ui, egui::Rect::from_center_size(rect.center(), s * fit));
                        }
                        None if !item.loaded => {
                            ui.put(rect, egui::Spinner::new().color(ACCENT_SOFT));
                        }
                        None => {
                            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(24.0), ERR);
                        }
                    }
                    if history::is_video(&item.path) {
                        let tag = egui::Rect::from_min_size(rect.left_bottom() + vec2(6.0, -26.0), vec2(30.0, 20.0));
                        ui.painter().rect_filled(tag, 5, Color32::from_black_alpha(170));
                        let c = tag.center(); // a play triangle: the default fonts have no ▶
                        let play = vec![c + vec2(-4.0, -6.0), c + vec2(6.0, 0.0), c + vec2(-4.0, 6.0)];
                        ui.painter().add(egui::Shape::convex_polygon(play, Color32::WHITE, Stroke::NONE));
                    }
                    let selected = self.selected.as_ref() == Some(&item.path);
                    let hovered = resp.hovered();
                    if selected || hovered {
                        let color = if selected { ACCENT } else { BORDER };
                        ui.painter().rect_stroke(rect, 8, Stroke::new(2.0, color), egui::StrokeKind::Inside);
                    }
                    let tip = item.meta.as_ref().map_or(name.to_string(), |m| m.prompt.chars().take(160).collect());
                    if resp.on_hover_text(tip).clicked() {
                        clicked = Some(item.path.clone());
                    }
                }
            });
        });
        if let Some(path) = clicked {
            self.selected = (self.selected.as_ref() != Some(&path)).then_some(path);
            self.confirm_delete_image = false;
        }
    }

    /// The picked image: bigger preview, its prompt and actions. Returns true when the file was deleted.
    fn history_detail(&mut self, ui: &mut egui::Ui, path: &Path, meta: Option<Meta>) -> bool {
        if self.preview.as_ref().map(|(p, _)| p.as_path()) != Some(path) {
            self.preview = load_texture(ui.ctx(), path).map(|t| (path.to_path_buf(), t));
        }
        let mut deleted = false;
        card(None).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                if let Some((_, tex)) = &self.preview {
                    let img = egui::Image::from_texture(egui::load::SizedTexture::from_handle(tex))
                        .max_size(vec2(240.0, 240.0))
                        .corner_radius(8)
                        .sense(egui::Sense::click());
                    if ui.add(img).on_hover_text("Klik untuk membuka").clicked() {
                        jobs::open(path);
                    }
                }
                ui.vertical(|ui| {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    ui.label(RichText::new(name).strong());
                    let Some(meta) = meta else {
                        ui.label(RichText::new("Tidak ada info prompt di file ini.").small().weak());
                        deleted = self.image_actions(ui, path, None);
                        return;
                    };
                    let model = catalog::by_file(&meta.model).map_or(meta.model.as_str(), |p| p.name);
                    ui.label(RichText::new(format!("{model}  ·  {}", meta.size.replace('x', " × "))).small().weak());
                    egui::ScrollArea::vertical().max_height(120.0).id_salt("prompt").show(ui, |ui| {
                        ui.label(&meta.prompt);
                    });
                    deleted = self.image_actions(ui, path, Some(&meta));
                });
            });
        });
        deleted
    }

    fn image_actions(&mut self, ui: &mut egui::Ui, path: &Path, meta: Option<&Meta>) -> bool {
        let mut deleted = false;
        ui.horizontal_wrapped(|ui| {
            if let Some(meta) = meta {
                let hint = "Isi prompt, ukuran dan model gambar ini ke tab Buat gambar";
                if ui.add(primary("Pakai lagi")).on_hover_text(hint).clicked() {
                    self.reuse(meta);
                }
                if ui.button("Salin prompt").clicked() {
                    ui.ctx().copy_text(meta.prompt.clone());
                    self.msg = "Prompt disalin.".into();
                }
            }
            let video = history::is_video(path);
            if !video && ui.button("Jadikan acuan").on_hover_text("Edit, gambar ulang, atau animasikan gambar ini").clicked() {
                self.set_reference(ui.ctx(), path.to_path_buf());
            }
            if ui.button(if video { "Putar" } else { "Buka" }).clicked() {
                jobs::open(path);
            }
            if ui.button("Tampilkan di folder").clicked() {
                jobs::reveal(path);
            }
            if !self.confirm_delete_image {
                self.confirm_delete_image = ui.button("Hapus").clicked();
                return;
            }
            let yes = egui::Button::new(RichText::new("Ya, hapus file").color(Color32::WHITE)).fill(ERR.gamma_multiply(0.75));
            if ui.add(yes).clicked() {
                match fs::remove_file(path) {
                    Ok(()) => {
                        self.msg = "File dihapus.".into();
                        self.selected = None;
                        self.preview = None;
                        deleted = true;
                    }
                    Err(e) => self.msg = format!("Gagal menghapus: {e}"),
                }
                self.confirm_delete_image = false;
            }
            if ui.button("Batal").clicked() {
                self.confirm_delete_image = false;
            }
        });
        deleted
    }

    /// "Pakai lagi": prompt, size and (if installed) model of an earlier image.
    fn reuse(&mut self, meta: &Meta) {
        let preset = catalog::by_file(&meta.model);
        let suffix = preset.map_or("", |p| p.prompt_suffix);
        let prompt = meta.prompt.as_str();
        self.prompt = prompt.strip_suffix(suffix).filter(|_| !suffix.is_empty()).unwrap_or(prompt).to_string();
        self.prompt_before = None;
        self.video = preset.is_some_and(|p| p.video);
        let sizes: Vec<(u32, u32)> = if self.video { VIDEO_SIZES.to_vec() } else { SIZES.iter().map(|s| (s.2, s.3)).collect() };
        if let Some(i) = sizes.iter().position(|(w, h)| meta.size == format!("{w}x{h}")) {
            self.size = i;
        }
        self.msg = "Prompt dipakai lagi.".into();
        let other = |p: &&Preset| !p.video && catalog::installed(&self.models, p) && self.active.as_deref() != Some(p.id);
        if let Some(p) = preset.filter(other) {
            self.set_active(p);
        }
        self.tab = Tab::Create;
    }

    /// "Gambar acuan": edit it (FLUX Klein) or redraw it (img2img) instead of starting from noise.
    fn reference_row(&mut self, ui: &mut egui::Ui, active: Option<&'static Preset>) {
        let mut pick = false;
        ui.horizontal(|ui| {
            ui.label("Gambar acuan");
            let Some((path, tex)) = self.reference.clone() else {
                let tip = "PNG atau JPG. Bisa juga seret file ke jendela ini, atau tekan Jadikan acuan di hasil / Riwayat.";
                pick = ui.button("Pilih gambar...").on_hover_text(tip).clicked();
                ui.label(RichText::new("opsional  ·  atau seret gambar ke jendela ini").small().weak());
                return;
            };
            let thumb = egui::Image::from_texture(egui::load::SizedTexture::from_handle(&tex))
                .max_size(vec2(52.0, 52.0))
                .corner_radius(6);
            ui.add(thumb).on_hover_text(path.display().to_string());
            ui.vertical(|ui| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                ui.label(RichText::new(name).small());
                let mode = match active {
                    Some(p) if p.edit => format!("{} mengedit gambar ini: tulis apa yang diubah.", p.name),
                    Some(p) if p.video => format!("{} memakai gambar ini sebagai frame pertama: tulis gerakannya.", p.name),
                    Some(p) => format!("{} menggambar ulang dari gambar ini (img2img).", p.name),
                    None => String::new(),
                };
                ui.label(RichText::new(mode).small().weak());
            });
            pick = ui.button("Ganti").clicked();
            if ui.button("Lepas").on_hover_text("Buat gambar dari teks saja").clicked() {
                self.reference = None;
            }
        });
        if pick {
            jobs::pick_image(ui.ctx().clone(), self.picked.clone());
        }
        if self.reference.is_some() && active.is_some_and(|p| !p.edit && !p.video) {
            ui.horizontal(|ui| {
                ui.label("Perubahan");
                ui.add(egui::Slider::new(&mut self.strength, 0.3..=0.95).show_value(false));
                let how = match self.strength {
                    s if s < 0.5 => "sedikit: bentuk dan warna tetap",
                    s if s < 0.8 => "sedang: komposisi tetap, detail digambar ulang",
                    _ => "banyak: hanya susunan kasarnya yang tersisa",
                };
                ui.label(RichText::new(format!("{:.0}%  ·  {how}", self.strength * 100.0)).small().weak());
            });
        }
    }

    /// "Perbaiki prompt": Claude Code rewrites the idea into a prompt that suits the active model.
    fn enhance_row(&mut self, ui: &mut egui::Ui, active: Option<&'static Preset>) {
        let (running, result) = {
            let mut e = self.enhance.lock().unwrap();
            (e.running, e.result.take())
        };
        match result {
            Some(Ok(text)) => {
                self.prompt_before = Some(std::mem::replace(&mut self.prompt, text));
                self.enhance_error = None;
            }
            Some(Err(e)) => self.enhance_error = Some(e),
            None => {}
        }
        ui.horizontal(|ui| {
            if running {
                ui.add(egui::Spinner::new().color(ACCENT_SOFT));
                ui.label(RichText::new("Claude sedang menyusun prompt...").small().weak());
                if ui.button("Batal").clicked() {
                    self.enhance.lock().unwrap().cancel();
                }
                return;
            }
            let can = active.is_some() && !self.prompt.trim().is_empty();
            let btn = ui
                .add_enabled(can, egui::Button::new("Perbaiki prompt dengan Claude"))
                .on_hover_text(
                    "Claude menulis ulang ide kamu (boleh bahasa Indonesia) jadi prompt detail \
                     yang cocok untuk model aktif, dan melihat gambar acuan kalau ada. Butuh Claude Code yang sudah login.",
                )
                .on_disabled_hover_text("Tulis ide atau prompt dulu.");
            if let (true, Some(p)) = (btn.clicked(), active) {
                self.enhance_error = None;
                let reference = self.reference.as_ref().map(|(path, _)| path.clone());
                jobs::enhance(ui.ctx().clone(), p, self.prompt.clone(), self.out_size(), reference, self.enhance.clone());
            }
            if self.prompt_before.is_some()
                && ui.button("Kembalikan").on_hover_text("Pakai lagi prompt sebelum diperbaiki").clicked()
            {
                self.prompt = self.prompt_before.take().unwrap_or_default();
            }
            if let Some(e) = &self.enhance_error {
                ui.label(RichText::new(e).small().color(ERR));
            }
        });
    }

    fn result_view(&mut self, ui: &mut egui::Ui, path: &Path, took: Duration) {
        ui.horizontal(|ui| {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            ui.label(RichText::new(name).strong());
            ui.label(RichText::new(format!("selesai dalam {}", duration_text(took.as_secs_f64()))).small().weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Salin path").clicked() {
                    ui.ctx().copy_text(path.display().to_string());
                    self.msg = "Path gambar disalin.".into();
                }
                let video = history::is_video(path);
                if !video && ui.button("Jadikan acuan").on_hover_text("Edit, gambar ulang, atau animasikan gambar ini").clicked() {
                    self.set_reference(ui.ctx(), path.to_path_buf());
                }
                if ui.button("Tampilkan di folder").clicked() {
                    jobs::reveal(path);
                }
                if ui.add(primary(if video { "Putar" } else { "Buka" })).clicked() {
                    jobs::open(path);
                }
            });
        });
        if self.preview.as_ref().map(|(p, _)| p.as_path()) != Some(path) {
            self.preview = load_texture(ui.ctx(), path).map(|t| (path.to_path_buf(), t));
        }
        match &self.preview {
            Some((_, tex)) => {
                let size = ui.available_size();
                ui.vertical_centered(|ui| {
                    let img = egui::Image::from_texture(egui::load::SizedTexture::from_handle(tex))
                        .max_size(size)
                        .corner_radius(8)
                        .sense(egui::Sense::click());
                    if ui.add(img).on_hover_text("Klik untuk membuka").clicked() {
                        jobs::open(path);
                    }
                });
            }
            None => {
                ui.label(RichText::new("Preview gagal dimuat (file tetap tersimpan).").color(ERR));
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.job.lock().unwrap().running || self.any_download() {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        // First model a new user downloads becomes the active one, no extra click needed.
        if self.active_preset().is_none() {
            if let Some(p) = PRESETS.iter().find(|p| !p.video && catalog::installed(&self.models, p)) {
                self.set_active(p);
            }
        }
        let ctx = ui.ctx().clone();
        let (hovering, dropped) =
            ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.first().map(|f| f.path().to_path_buf())));
        let picked = self.picked.lock().unwrap().take();
        if let Some(path) = dropped.or(picked) {
            self.set_reference(&ctx, path);
        }
        let bar = |y| egui::Frame::new().fill(SIDEBAR).inner_margin(egui::Margin::symmetric(16, y));
        egui::Panel::top("top").frame(bar(10)).show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("status").frame(bar(6)).show(ui, |ui| self.status_bar(ui));
        egui::Panel::left("models")
            .resizable(true)
            .default_size(390.0)
            .frame(egui::Frame::new().fill(SIDEBAR).inner_margin(16))
            .show(ui, |ui| self.sidebar(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(20))
            .show(ui, |ui| {
                self.tab_bar(ui);
                match self.tab {
                    Tab::Create => self.main_area(ui),
                    Tab::Story => self.story_view(ui),
                    Tab::History => self.history_view(ui),
                    Tab::Browse => self.browse_view(ui),
                }
            });
        if hovering {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
            let rect = ctx.content_rect();
            painter.rect_filled(rect, 0, Color32::from_black_alpha(190));
            let font = egui::FontId::proportional(22.0);
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Lepas untuk jadikan gambar acuan", font, Color32::WHITE);
        }
    }
}

fn main() -> eframe::Result {
    // Release builds have no console, so a panic would vanish silently: keep it in a log.
    std::panic::set_hook(Box::new(|info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let dir = catalog::base_dir();
        let _ = fs::create_dir_all(&dir);
        let _ = fs::write(dir.join("image-models-crash.log"), format!("{info}\n\n{bt}"));
    }));
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("embedded icon");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Image Models")
            .with_inner_size([1180.0, 800.0])
            .with_min_inner_size([960.0, 640.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "Image Models",
        options,
        Box::new(|cc| {
            setup_style(&cc.egui_ctx);
            Ok(Box::new(App::new(&cc.egui_ctx)))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_texture_loads_from_png_path() {
        let path = std::env::temp_dir().join("image-models-preview-test.png");
        image::RgbaImage::new(3, 2).save(&path).unwrap();
        let tex = load_texture(&egui::Context::default(), &path).expect("png should load");
        assert_eq!(tex.resolution(), [3, 2]);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn embedded_icon_is_a_valid_png() {
        assert!(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).is_ok());
    }
}
