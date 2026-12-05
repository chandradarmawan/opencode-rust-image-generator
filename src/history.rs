//! Riwayat: the images and videos in the output folder, newest first, with the prompt sd-cli stored in each file.

use crate::jobs::NO_WINDOW;
use eframe::egui;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::thread;

/// What sd-cli wrote into the PNG's "parameters" text.
#[derive(Clone, Default)]
pub struct Meta {
    pub prompt: String,
    /// File name of the main model, e.g. z_image_turbo-Q8_0.gguf.
    pub model: String,
    /// "WxH"
    pub size: String,
}

pub struct Item {
    pub path: PathBuf,
    pub thumb: Option<egui::TextureHandle>,
    pub meta: Option<Meta>,
    pub loaded: bool,
}

pub struct History {
    pub items: Vec<Item>,
    rx: mpsc::Receiver<(usize, Option<egui::ColorImage>, Option<Meta>)>,
}

// ponytail: newest 300 only; page through older ones if someone keeps thousands in one folder.
pub const MAX_ITEMS: usize = 300;
const THUMB: u32 = 320;

pub fn is_video(path: &Path) -> bool {
    path.extension().is_some_and(|x| x.eq_ignore_ascii_case("mp4"))
}

/// The first frame of a video, through ffmpeg.
pub fn first_frame(path: &Path) -> Option<image::DynamicImage> {
    let o = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-"])
        .creation_flags(NO_WINDOW)
        .output()
        .ok()?;
    image::load_from_memory(&o.stdout).ok()
}

/// A picture for any output: the image itself, or a video's first frame.
pub fn picture(path: &Path) -> Option<image::DynamicImage> {
    if is_video(path) { first_frame(path) } else { image::open(path).ok() }
}

/// sd-cli keeps a video's settings in the mp4 comment tag, as DGL script lines like `prompt = "..."`.
fn video_meta(path: &Path) -> Option<Meta> {
    let o = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format_tags=comment", "-of", "default=nw=1:nk=1"])
        .arg(path)
        .creation_flags(NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&o.stdout);
    let field = |key: &str| {
        text.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix(" = ")).map(|v| v.trim_matches('"').to_string())
    };
    let model = field("model_path")?;
    Some(Meta {
        prompt: field("prompt")?.replace("\\\"", "\""),
        model: model.rsplit(['/', '\\']).next().unwrap_or_default().to_string(),
        size: format!("{}x{}", field("width")?, field("height")?),
    })
}

/// Images and videos in `dir`, newest first.
pub fn list(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("png") || x.eq_ignore_ascii_case("mp4")))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().take(MAX_ITEMS).map(|(_, p)| p).collect()
}

impl History {
    /// Thumbnails and prompts load on a background thread, newest first.
    pub fn load(ctx: &egui::Context, paths: Vec<PathBuf>) -> Self {
        let (tx, rx) = mpsc::channel();
        let todo = paths.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            for (i, path) in todo.iter().enumerate() {
                let (meta, img) = if is_video(path) {
                    (video_meta(path), first_frame(path))
                } else {
                    let bytes = fs::read(path).unwrap_or_default();
                    (png_parameters(&bytes).map(|s| parse_meta(&s)), image::load_from_memory(&bytes).ok())
                };
                let thumb = img.map(|img| {
                    let t = img.thumbnail(THUMB, THUMB).to_rgba8();
                    egui::ColorImage::from_rgba_unmultiplied([t.width() as usize, t.height() as usize], t.as_raw())
                });
                if tx.send((i, thumb, meta)).is_err() {
                    return; // the list was replaced
                }
                ctx.request_repaint();
            }
        });
        let items = paths.into_iter().map(|path| Item { path, thumb: None, meta: None, loaded: false }).collect();
        Self { items, rx }
    }

    pub fn paths(&self) -> Vec<PathBuf> {
        self.items.iter().map(|i| i.path.clone()).collect()
    }

    /// Turn finished thumbnails into textures.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((i, thumb, meta)) = self.rx.try_recv() {
            let item = &mut self.items[i];
            item.thumb = thumb.map(|c| ctx.load_texture(item.path.display().to_string(), c, egui::TextureOptions::LINEAR));
            item.meta = meta;
            item.loaded = true;
        }
    }
}

/// The "parameters" text chunk (tEXt, or uncompressed iTXt) of a PNG file.
fn png_parameters(png: &[u8]) -> Option<String> {
    let mut i = 8; // after the signature
    while let Some(head) = png.get(i..i + 8) {
        let len = u32::from_be_bytes(head[..4].try_into().ok()?) as usize;
        let data = png.get(i + 8..i + 8 + len)?;
        match &head[4..] {
            b"tEXt" => {
                if let Some(t) = data.strip_prefix(b"parameters\0") {
                    return Some(t.iter().map(|&b| b as char).collect()); // Latin-1
                }
            }
            b"iTXt" => {
                // keyword \0 compressed(0) method \0-ended language \0-ended translated keyword, text
                if let Some([0, _, rest @ ..]) = data.strip_prefix(b"parameters\0") {
                    let text = rest.splitn(3, |&b| b == 0).nth(2)?;
                    return Some(String::from_utf8_lossy(text).into_owned());
                }
            }
            b"IEND" => return None,
            _ => {}
        }
        i += 12 + len;
    }
    None
}

/// "prompt\nNegative prompt: ...\nCFG scale: 1.0, ..., Size: 1024x1024, Model: x.gguf, ..."
fn parse_meta(params: &str) -> Meta {
    let (head, settings) = params.rsplit_once('\n').unwrap_or((params, ""));
    let prompt = head.split("\nNegative prompt:").next().unwrap_or(head).trim().to_string();
    let field = |key: &str| settings.split(", ").find_map(|f| f.strip_prefix(key)).unwrap_or_default().to_string();
    Meta { prompt, model: field("Model: "), size: field("Size: ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_and_model_are_read_from_png_text() {
        let params = "1girl, solo, smile, masterpiece\nNegative prompt: lowres, bad hands\n\
                      CFG scale: 5.0, Steps: 28, Size: 832x1216, Model: animagine-xl-4.0-opt.safetensors, VAE: x";
        // A PNG with just an iTXt chunk, as sd-cli writes it (CRC not checked).
        let mut data = b"parameters\0\0\0\0\0".to_vec();
        data.extend_from_slice(params.as_bytes());
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        png.extend_from_slice(b"iTXt");
        png.extend_from_slice(&data);
        png.extend_from_slice(&[0; 4]);

        let meta = parse_meta(&png_parameters(&png).unwrap());
        assert_eq!(meta.prompt, "1girl, solo, smile, masterpiece");
        assert_eq!(meta.model, "animagine-xl-4.0-opt.safetensors");
        assert_eq!(meta.size, "832x1216");
        assert!(png_parameters(b"\x89PNG\r\n\x1a\n").is_none());
    }
}
