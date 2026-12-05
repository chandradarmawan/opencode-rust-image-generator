//! "Cerita": a short video in steps. Claude writes the scenes, the image model draws each one,
//! Wan animates each picture, and ffmpeg joins the clips.

use crate::catalog::{self, DURATIONS, Preset, SIZES, VIDEO_SIZES};

/// Scene pictures have the clip's exact shape, 1.5x bigger, so animating them crops nothing.
fn image_size(i: usize) -> (u32, u32) {
    let (w, h) = VIDEO_SIZES[i];
    (w * 3 / 2, h * 3 / 2)
}
use crate::jobs::{self, Enhance, Shared, Task};
use crate::{ACCENT_SOFT, App, ERR, OK, card, primary, texture};
use eframe::egui::{self, RichText, vec2};
use std::path::PathBuf;

#[derive(Default)]
pub struct Scene {
    pub title: String,
    pub image_prompt: String,
    pub motion: String,
    pub image: Option<(PathBuf, egui::TextureHandle)>,
    pub clip: Option<PathBuf>,
}

#[derive(Clone, Copy, PartialEq)]
enum Making {
    Images,
    Clips,
}

pub struct Story {
    idea: String,
    count: usize,
    duration: usize,
    /// Index into SIZES / VIDEO_SIZES, the same for every scene so the clips can be joined.
    size: usize,
    scenes: Vec<Scene>,
    claude: Shared<Enhance>,
    error: Option<String>,
    making: Option<Making>,
    done: Shared<Vec<(usize, Result<PathBuf, String>)>>,
    film: Option<PathBuf>,
}

impl Default for Story {
    fn default() -> Self {
        Self {
            idea: String::new(),
            count: 4,
            duration: 0,
            size: 2, // landscape
            scenes: Vec::new(),
            claude: Default::default(),
            error: None,
            making: None,
            done: Default::default(),
            film: None,
        }
    }
}

fn system_prompt(image: &Preset, video: &Preset, count: usize, secs: &str, (w, h): (u32, u32)) -> String {
    format!(
        "You plan short videos that tell a story in exactly {count} scenes. Each scene is first drawn as one still \
         image by {}, a local text-to-image model, and then animated for about {secs} by {}, a local image-to-video \
         model. The frame is {w}x{h} pixels.\n\
         The user gives a story idea, in any language. Write the scenes in order so together they tell it, with a \
         clear beginning, middle and end.\n\
         Every image is made separately, so repeat the full look of each recurring character and place in every \
         IMAGE line (species, colors, clothes, art style) to keep them consistent from scene to scene.\n\
         For each scene write exactly three lines:\n\
         SCENE: a short title, in the user's language\n\
         IMAGE: the still image prompt, in English, on one line. {}\n\
         MOTION: one English sentence of 15-40 words for the video model: what moves and how during those seconds, \
         then the shot (static shot, slow push-in, slow pan, tracking shot). Never write the word camera: the \
         video model may draw one.\n\
         Put a blank line between scenes. Output nothing else: no numbering, no markdown.",
        image.name, video.name, image.prompt_guide
    )
}

/// Read Claude's SCENE / IMAGE / MOTION lines, forgiving markdown around the labels.
fn parse_scenes(text: &str) -> Vec<Scene> {
    let mut scenes: Vec<Scene> = Vec::new();
    for line in text.lines() {
        let line = line.trim().trim_start_matches(['*', '#', '-', ' ']);
        let value = |label: &str| line.strip_prefix(label).map(|v| v.trim().trim_matches('*').trim().to_string());
        if let Some(t) = value("SCENE:") {
            scenes.push(Scene { title: t, ..Default::default() });
        } else if let (Some(t), Some(s)) = (value("IMAGE:"), scenes.last_mut()) {
            s.image_prompt = t;
        } else if let (Some(t), Some(s)) = (value("MOTION:"), scenes.last_mut()) {
            s.motion = t;
        }
    }
    scenes.retain(|s| !s.image_prompt.is_empty() && !s.motion.is_empty());
    scenes
}

impl App {
    pub(crate) fn story_view(&mut self, ui: &mut egui::Ui) {
        self.story_collect(ui.ctx());
        let running = self.job.lock().unwrap().running;
        let image_model = self.active_preset();
        let video_model = catalog::video_model(&self.models);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let plan = "Langkahnya: 1 ide, 2 gambar tiap adegan, 3 animasikan, 4 gabung jadi satu video. \
                        Cek dan ulangi tiap langkah sebelum lanjut; semua hasil juga ada di Riwayat.";
            ui.label(RichText::new(plan).small().weak());
            ui.add_space(4.0);
            self.story_step1(ui, image_model, video_model, running);
            if running {
                ui.add_space(6.0);
                self.progress(ui);
            }
            if !self.story.scenes.is_empty() {
                ui.add_space(8.0);
                self.story_steps(ui, image_model, video_model, running);
                ui.add_space(8.0);
                for i in 0..self.story.scenes.len() {
                    self.scene_card(ui, i, image_model, video_model, running);
                    ui.add_space(8.0);
                }
            }
        });
    }

    /// Results of a finished batch item go to their scene.
    fn story_collect(&mut self, ctx: &egui::Context) {
        let done: Vec<_> = self.story.done.lock().unwrap().drain(..).collect();
        for (i, result) in done {
            let Some(scene) = self.story.scenes.get_mut(i) else { continue };
            match (result, self.story.making) {
                (Ok(path), Some(Making::Images)) => {
                    let thumb = image::open(&path).ok().map(|img| texture(ctx, "scene", img.thumbnail(320, 320).to_rgba8()));
                    scene.image = thumb.map(|t| (path, t));
                    scene.clip = None; // a new picture makes the old clip stale
                    self.story.film = None;
                }
                (Ok(path), Some(Making::Clips)) => {
                    scene.clip = Some(path);
                    self.story.film = None;
                }
                (Err(e), _) => self.story.error = Some(format!("Adegan {}: {e}", i + 1)),
                (Ok(_), None) => {}
            }
        }
        let reply = self.story.claude.lock().unwrap().result.take();
        match reply {
            Some(Ok(text)) => {
                let scenes = parse_scenes(&text);
                if scenes.is_empty() {
                    self.story.error = Some("Claude tidak memberi daftar adegan yang bisa dibaca. Coba lagi.".into());
                } else {
                    (self.story.scenes, self.story.film, self.story.error) = (scenes, None, None);
                }
            }
            Some(Err(e)) => self.story.error = Some(e),
            None => {}
        }
    }

    fn story_step1(&mut self, ui: &mut egui::Ui, image_model: Option<&Preset>, video_model: Option<&Preset>, running: bool) {
        card(None).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("1  Ide cerita").size(15.5).strong());
            ui.add(
                egui::TextEdit::multiline(&mut self.story.idea)
                    .hint_text("Contoh: seekor kucing oranye takut hujan, lalu berani keluar dan akhirnya bermain di genangan air")
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                ui.label("Adegan");
                for n in 3..=6 {
                    if ui.selectable_label(self.story.count == n, n.to_string()).clicked() {
                        self.story.count = n;
                    }
                }
                ui.separator();
                ui.label("Durasi tiap adegan");
                for (i, (label, _, eta)) in DURATIONS.iter().enumerate() {
                    let r = ui.selectable_label(self.story.duration == i, *label).on_hover_text(format!("{eta} per adegan"));
                    if r.clicked() {
                        self.story.duration = i;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Bentuk");
                for (i, (name, ..)) in SIZES.iter().enumerate() {
                    let (w, h) = VIDEO_SIZES[i];
                    let tip = format!("video {w} × {h} px. Mengganti bentuk melepas gambar dan klip adegan (file tetap di folder).");
                    let r = ui.selectable_label(self.story.size == i, *name).on_hover_text(tip);
                    if r.clicked() && !running && self.story.size != i {
                        self.story.size = i;
                        for s in &mut self.story.scenes {
                            (s.image, s.clip) = (None, None);
                        }
                        self.story.film = None;
                    }
                }
            });
            let claude_busy = self.story.claude.lock().unwrap().running;
            ui.horizontal(|ui| {
                if claude_busy {
                    ui.add(egui::Spinner::new().color(ACCENT_SOFT));
                    ui.label(RichText::new("Claude sedang menyusun adegan...").small().weak());
                    if ui.button("Batal").clicked() {
                        self.story.claude.lock().unwrap().cancel();
                    }
                    return;
                }
                let why = match (image_model, video_model) {
                    (None, _) => Some("Pasang model gambar dulu (Jelajahi model)."),
                    (_, None) => Some("Pasang Wan 2.2 dulu di Jelajahi model untuk membuat video."),
                    _ if self.story.idea.trim().is_empty() => Some("Tulis ide ceritanya dulu."),
                    _ if running => Some("Tunggu proses yang berjalan selesai."),
                    _ => None,
                };
                let label = if self.story.scenes.is_empty() { "Susun adegan dengan Claude" } else { "Susun ulang adegan" };
                let go = ui.add_enabled(why.is_none(), primary(label));
                if let (true, Some(img), Some(vid)) = (go.clicked(), image_model, video_model) {
                    let (w, h) = image_size(self.story.size);
                    let secs = format!("{:.1} seconds", DURATIONS[self.story.duration].1 as f32 / catalog::FPS as f32);
                    let system = system_prompt(img, vid, self.story.count, &secs, (w, h));
                    self.story.error = None;
                    let (ctx, idea) = (ui.ctx().clone(), self.story.idea.clone());
                    jobs::ask_claude(ctx, system, idea, None, false, self.story.claude.clone());
                }
                if let Some(why) = why {
                    ui.label(RichText::new(why).small().weak());
                } else if !self.story.scenes.is_empty() {
                    ui.label(RichText::new("Menyusun ulang mengganti semua adegan di bawah.").small().weak());
                }
            });
            if let Some(e) = &self.story.error {
                ui.label(RichText::new(e).small().color(ERR));
            }
        });
    }

    /// Steps 2-4: whole-story buttons.
    fn story_steps(&mut self, ui: &mut egui::Ui, image_model: Option<&'static Preset>, video_model: Option<&'static Preset>, running: bool) {
        let scenes = &self.story.scenes;
        let need_images: Vec<usize> = (0..scenes.len()).filter(|&i| scenes[i].image.is_none()).collect();
        let need_clips: Vec<usize> = (0..scenes.len()).filter(|&i| scenes[i].image.is_some() && scenes[i].clip.is_none()).collect();
        let all_clips = scenes.iter().all(|s| s.clip.is_some());
        let (_, _, eta) = DURATIONS[self.story.duration];
        let hint = |ui: &mut egui::Ui, text: String| ui.label(RichText::new(text).small().weak());
        card(None).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new("story-steps").num_columns(3).spacing(vec2(14.0, 10.0)).show(ui, |ui| {
                ui.label(RichText::new("2  Gambar").strong());
                let label = match need_images.len() {
                    0 => "Semua gambar siap".to_string(),
                    n => format!("Buat {n} gambar"),
                };
                if ui.add_enabled(!running && !need_images.is_empty() && image_model.is_some(), primary(&label)).clicked() {
                    self.run_scenes(ui.ctx(), Making::Images, &need_images, image_model, video_model);
                }
                let model = image_model.map_or("-", |p| p.name);
                let check = if need_images.is_empty() { "" } else { ". Cek dulu prompt adegan di bawah kalau perlu." };
                hint(ui, format!("pakai model gambar aktif, {model}{check}"));
                ui.end_row();

                ui.label(RichText::new("3  Animasikan").strong());
                let label = match need_clips.len() {
                    _ if all_clips => "Semua klip siap".to_string(),
                    0 => "Animasikan".to_string(),
                    n => format!("Animasikan {n} adegan"),
                };
                if ui.add_enabled(!running && !need_clips.is_empty() && video_model.is_some(), primary(&label)).clicked() {
                    self.run_scenes(ui.ctx(), Making::Clips, &need_clips, image_model, video_model);
                }
                hint(ui, format!("Wan 2.2, {eta} per adegan. Gambar adegan jadi frame pertama."));
                ui.end_row();

                ui.label(RichText::new("4  Gabung").strong());
                if ui.add_enabled(!running && all_clips, primary("Gabung jadi satu video")).clicked() {
                    self.join_story();
                }
                match self.story.film.clone() {
                    Some(film) => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("Jadi: {}", film.file_name().unwrap_or_default().to_string_lossy())).color(OK));
                            if ui.button("Putar").clicked() {
                                jobs::open(&film);
                            }
                            if ui.button("Tampilkan di folder").clicked() {
                                jobs::reveal(&film);
                            }
                        });
                    }
                    None => {
                        hint(ui, "klip disambung berurutan jadi satu MP4".into());
                    }
                }
                ui.end_row();
            });
        });
    }

    fn scene_card(&mut self, ui: &mut egui::Ui, i: usize, image_model: Option<&'static Preset>, video_model: Option<&'static Preset>, running: bool) {
        let mut action = None;
        card(None).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let scene = &mut self.story.scenes[i];
                let (rect, resp) = ui.allocate_exact_size(vec2(150.0, 150.0), egui::Sense::click());
                ui.painter().rect_filled(rect, 8, crate::INPUT);
                match &scene.image {
                    Some((path, tex)) => {
                        let s = tex.resolution_vec2();
                        let fit = (rect.width() - 6.0) / s.x.max(s.y);
                        egui::Image::from_texture(egui::load::SizedTexture::from_handle(tex))
                            .corner_radius(6)
                            .paint_at(ui, egui::Rect::from_center_size(rect.center(), s * fit));
                        if resp.on_hover_text("Klik untuk membuka").clicked() {
                            jobs::open(path);
                        }
                    }
                    None => {
                        let font = egui::FontId::proportional(13.0);
                        let color = ui.visuals().weak_text_color();
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "belum ada gambar", font, color);
                    }
                }
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Adegan {}", i + 1)).strong());
                        ui.add(egui::TextEdit::singleline(&mut scene.title).desired_width(f32::INFINITY));
                    });
                    ui.label(RichText::new("Gambar").small().weak());
                    ui.add(egui::TextEdit::multiline(&mut scene.image_prompt).desired_rows(2).desired_width(f32::INFINITY));
                    ui.label(RichText::new("Gerakan").small().weak());
                    ui.add(egui::TextEdit::multiline(&mut scene.motion).desired_rows(1).desired_width(f32::INFINITY));
                    ui.horizontal(|ui| {
                        let has_image = scene.image.is_some();
                        let label = if has_image { "Buat ulang gambar" } else { "Buat gambar" };
                        if ui.add_enabled(!running && image_model.is_some(), egui::Button::new(label)).clicked() {
                            action = Some(Making::Images);
                        }
                        let label = if scene.clip.is_some() { "Animasikan ulang" } else { "Animasikan" };
                        if ui.add_enabled(!running && has_image && video_model.is_some(), egui::Button::new(label)).clicked() {
                            action = Some(Making::Clips);
                        }
                        if let Some(clip) = &scene.clip {
                            if ui.button("Putar klip").clicked() {
                                jobs::open(clip);
                            }
                            ui.label(RichText::new("klip siap").small().color(OK));
                        }
                    });
                });
            });
        });
        if let Some(making) = action {
            self.run_scenes(ui.ctx(), making, &[i], image_model, video_model);
        }
    }

    fn run_scenes(&mut self, ctx: &egui::Context, making: Making, which: &[usize], image_model: Option<&'static Preset>, video_model: Option<&'static Preset>) {
        let (w, h) = image_size(self.story.size);
        let frames = DURATIONS[self.story.duration].1;
        let tasks: Vec<Task> = which
            .iter()
            .filter_map(|&i| {
                let s = &self.story.scenes[i];
                Some(match making {
                    Making::Images => Task { scene: i, preset: image_model?, prompt: s.image_prompt.clone(), size: (w, h), frames, input: None },
                    Making::Clips => Task {
                        scene: i,
                        preset: video_model?,
                        prompt: s.motion.clone(),
                        size: VIDEO_SIZES[self.story.size],
                        frames,
                        input: Some(s.image.as_ref()?.0.clone()),
                    },
                })
            })
            .collect();
        if tasks.is_empty() {
            return;
        }
        self.story.making = Some(making);
        self.story.error = None;
        let out = PathBuf::from(self.outdir.trim());
        jobs::generate_batch(ctx.clone(), self.base.clone(), tasks, out, self.job.clone(), self.story.done.clone());
    }

    fn join_story(&mut self) {
        let clips: Vec<PathBuf> = self.story.scenes.iter().filter_map(|s| s.clip.clone()).collect();
        let out = PathBuf::from(self.outdir.trim()).join(format!("cerita-{}.mp4", jobs::local_stamp()));
        match jobs::join_clips(&clips, &out) {
            Ok(()) => {
                self.msg = "Video cerita jadi.".into();
                self.story.film = Some(out);
            }
            Err(e) => self.story.error = Some(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenes_are_read_from_claude_lines() {
        let text = "SCENE: Takut hujan\nIMAGE: an orange cat behind a rainy window\nMOTION: the cat flinches as rain hits the glass, static camera\n\n\
                    **SCENE:** Berani keluar\n**IMAGE:** the same orange cat at the open door\n**MOTION:** it steps outside slowly, slow push in\n\n\
                    SCENE: broken\nIMAGE: no motion line";
        let scenes = parse_scenes(text);
        assert_eq!(scenes.len(), 2);
        assert_eq!(scenes[1].title, "Berani keluar");
        assert_eq!(scenes[1].image_prompt, "the same orange cat at the open door");
        assert!(scenes[0].motion.starts_with("the cat flinches"));
    }

    #[test]
    fn story_prompt_names_both_models_and_the_count() {
        let s = system_prompt(catalog::find("klein").unwrap(), catalog::find("wan22").unwrap(), 4, "3.0 seconds", (1216, 832));
        assert!(s.contains("exactly 4 scenes") && s.contains("FLUX.2 Klein 4B") && s.contains("Wan 2.2") && s.contains("MOTION:"));
    }
}
