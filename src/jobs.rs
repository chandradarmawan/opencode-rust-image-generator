//! Background work: downloads, engine install, image generation, update check.
//! Each job runs on its own thread and reports through a shared state the UI reads every frame.

use crate::catalog::{self, ENGINE, FileSpec, Preset};
use eframe::egui;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{fs, thread};

pub type Shared<T> = Arc<Mutex<T>>;

pub(crate) const NO_WINDOW: u32 = 0x0800_0000; // CREATE_NO_WINDOW: no console flashes for child processes

pub const REPO: &str = "chandradarmawan/opencode-rust-image-generator";

fn kill(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .creation_flags(NO_WINDOW)
        .status();
}

/// Open a file, folder or URL with its default program.
pub fn open(target: impl AsRef<std::ffi::OsStr>) {
    let _ = Command::new("explorer").arg(target).spawn();
}

pub fn reveal(path: &Path) {
    let _ = Command::new("explorer").arg("/select,").arg(path).spawn();
}

// ---------------------------------------------------------------- downloads

#[derive(Default)]
pub struct Download {
    pub file: Option<String>,
    /// Bytes of the files already finished.
    pub done: u64,
    pub total: u64,
    pub finished: bool,
    pub error: Option<String>,
    cancel: bool,
    pid: Option<u32>,
    sample: Option<(Instant, u64)>,
    rate: f64,
}

impl Download {
    pub fn running(&self) -> bool {
        !self.finished && self.error.is_none()
    }

    /// Speed in bytes/s for `got` bytes so far; resampled once a second and smoothed.
    pub fn speed(&mut self, got: u64) -> f64 {
        let now = Instant::now();
        match self.sample {
            Some((t, b)) if now - t >= Duration::from_secs(1) => {
                let r = got.saturating_sub(b) as f64 / (now - t).as_secs_f64();
                self.rate = if self.rate == 0.0 { r } else { 0.7 * self.rate + 0.3 * r };
                self.sample = Some((now, got));
            }
            None => self.sample = Some((now, got)),
            _ => {}
        }
        self.rate
    }

    pub fn cancel(&mut self) {
        self.cancel = true;
        if let Some(pid) = self.pid {
            kill(pid);
        }
    }

    pub fn cancelled(&self) -> bool {
        self.cancel
    }

    /// Bytes downloaded so far, counting the `.part` of the file in progress (which lives in `dir`).
    pub fn progress(&self, dir: &Path) -> u64 {
        let part = self.file.as_ref().and_then(|f| fs::metadata(dir.join(format!("{f}.part"))).ok());
        self.done + part.map_or(0, |m| m.len())
    }
}

/// Download one file into `dir` through `<name>.part` (resumable), then check its size.
fn fetch(dir: &Path, f: &FileSpec, st: &Shared<Download>) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let part = dir.join(format!("{}.part", f.name));
    let part_len = || fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    st.lock().unwrap().file = Some(f.name.to_string());
    if part_len() > f.size {
        let _ = fs::remove_file(&part); // corrupt leftover: start over
    }
    let mut stalls = 0;
    while part_len() != f.size {
        let before = part_len();
        // curl.exe ships with Windows; -C - resumes. A connection can get stuck on a slow CDN node
        // (seen: 0.7 MB/s vs 9.5 MB/s on a fresh one), so drop it below 1 MB/s for 20 s and reconnect.
        let mut child = Command::new("curl.exe")
            .args(["-sfL", "-C", "-", "--speed-limit", "1048576", "--speed-time", "20", "-o"])
            .arg(&part)
            .arg(f.url)
            .creation_flags(NO_WINDOW)
            .spawn()
            .map_err(|e| format!("curl.exe tidak bisa dijalankan: {e}"))?;
        {
            let mut s = st.lock().unwrap();
            if s.cancel {
                kill(child.id());
            } else {
                s.pid = Some(child.id());
            }
        }
        let code = child.wait().ok().and_then(|s| s.code());
        {
            let mut s = st.lock().unwrap();
            s.pid = None;
            if s.cancel {
                return Err("Download dibatalkan. Bagian yang sudah terunduh disimpan.".into());
            }
        }
        if code == Some(0) {
            break;
        }
        stalls = if part_len() > before { 0 } else { stalls + 1 };
        if code != Some(28) || stalls >= 3 {
            // 28 = the speed limit above; anything else is a real error.
            return Err(format!("Download {} gagal. Cek koneksi internet, lalu coba lagi.", f.name));
        }
    }
    if part_len() != f.size {
        let _ = fs::remove_file(&part);
        return Err(format!("{}: ukuran file tidak cocok, coba lagi.", f.name));
    }
    fs::rename(&part, dir.join(f.name)).map_err(|e| format!("{}: {e}", f.name))
}

fn finish(st: &Shared<Download>, result: Result<(), String>) {
    let mut s = st.lock().unwrap();
    match result {
        Ok(()) => s.finished = true,
        Err(e) => s.error = Some(e),
    }
}

pub fn download_preset(ctx: egui::Context, models: PathBuf, p: &'static Preset, st: Shared<Download>) {
    thread::spawn(move || {
        let todo: Vec<FileSpec> = p.files.iter().copied().filter(|f| !catalog::file_ok(&models, f)).collect();
        st.lock().unwrap().total = todo.iter().map(|f| f.size).sum();
        let result = todo.iter().try_for_each(|f| {
            fetch(&models, f, &st)?;
            st.lock().unwrap().done += f.size;
            Ok(())
        });
        finish(&st, result);
        ctx.request_repaint();
    });
}

/// Download the stable-diffusion.cpp zip and unpack it into `<base>/bin`.
pub fn install_engine(ctx: egui::Context, base: PathBuf, st: Shared<Download>) {
    thread::spawn(move || {
        st.lock().unwrap().total = ENGINE.size;
        let result = fetch(&base, &ENGINE, &st).and_then(|()| {
            let zip = base.join(ENGINE.name);
            let bin = base.join("bin");
            fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
            // Windows' own tar (bsdtar) reads zip files.
            let tar = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()))
                .join("System32")
                .join("tar.exe");
            let ok = Command::new(tar)
                .arg("-xf")
                .arg(&zip)
                .arg("-C")
                .arg(&bin)
                .creation_flags(NO_WINDOW)
                .status()
                .is_ok_and(|s| s.success());
            let _ = fs::remove_file(&zip);
            if ok && catalog::sd_cli(&base).exists() {
                st.lock().unwrap().done = ENGINE.size;
                Ok(())
            } else {
                Err("Gagal mengekstrak mesin gambar. Coba lagi.".into())
            }
        });
        finish(&st, result);
        ctx.request_repaint();
    });
}

// ---------------------------------------------------------------- generation

#[derive(Default)]
pub struct Gen {
    pub running: bool,
    pub status: String,
    pub step: Option<(u32, u32)>,
    pub started: Option<Instant>,
    pub result: Option<Result<(PathBuf, Duration), String>>,
    /// "Cerita" batch: (current item, items).
    pub batch: Option<(usize, usize)>,
    last_error: Option<String>,
    cancel: bool,
    pid: Option<u32>,
}

impl Gen {
    pub fn cancel(&mut self) {
        self.cancel = true;
        self.status = "Membatalkan...".into();
        if let Some(pid) = self.pid {
            kill(pid);
        }
    }
}

/// "  |=====>   | 6/8 - 3.61it/s" -> Some((6, 8))
fn parse_step(line: &str) -> Option<(u32, u32)> {
    if !(line.contains("it/s") || line.contains("s/it")) {
        return None;
    }
    line.split_whitespace().find_map(|t| {
        let (a, b) = t.split_once('/')?;
        Some((a.parse().ok()?, b.parse().ok()?))
    })
}

/// 16 GB VRAM can't hold a chat model and an image model together; Ollama reloads on the next chat.
fn unload_ollama() {
    let Ok(out) = Command::new("ollama").arg("ps").creation_flags(NO_WINDOW).output() else {
        return; // Ollama not installed: nothing to unload
    };
    for name in String::from_utf8_lossy(&out.stdout).lines().skip(1).filter_map(|l| l.split_whitespace().next()) {
        let _ = Command::new("ollama").args(["stop", name]).creation_flags(NO_WINDOW).status();
    }
}

/// Another sd-cli (from OpenCode / gen-image) is running: two at once fight over VRAM.
// ponytail: check-then-start race is possible if both start in the same second; fine for one user.
fn sd_busy() -> bool {
    Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq sd-cli.exe", "/NH"])
        .creation_flags(NO_WINDOW)
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains("sd-cli.exe"))
}

fn pump(mut r: Box<dyn Read + Send>, st: Shared<Gen>, ctx: egui::Context) {
    let mut buf = [0u8; 4096];
    let mut line = String::new();
    while let Ok(n) = r.read(&mut buf) {
        if n == 0 {
            break;
        }
        for ch in String::from_utf8_lossy(&buf[..n]).chars() {
            if ch != '\r' && ch != '\n' {
                line.push(ch);
                continue;
            }
            let t = line.trim();
            if !t.is_empty() {
                let mut g = st.lock().unwrap();
                if let Some(s) = parse_step(t) {
                    g.step = Some(s);
                }
                if t.contains("[E]") {
                    g.last_error = Some(t.to_string());
                }
                if !g.cancel {
                    g.status = t.chars().take(140).collect();
                }
                ctx.request_repaint();
            }
            line.clear();
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct WinTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    millis: u16,
}

unsafe extern "system" {
    fn GetLocalTime(t: *mut WinTime);
}

/// Local time as "20261205-143346", the same format gen-image.cmd uses.
pub(crate) fn local_stamp() -> String {
    let mut t = WinTime::default();
    // SAFETY: GetLocalTime only writes the SYSTEMTIME struct it is given.
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second)
}

pub fn generate(
    ctx: egui::Context,
    base: PathBuf,
    p: &'static Preset,
    prompt: String,
    (w, h): (u32, u32),
    reference: Option<Reference>,
    frames: u32,
    outdir: PathBuf,
    st: Shared<Gen>,
) {
    let started = Instant::now();
    *st.lock().unwrap() = Gen { running: true, started: Some(started), status: "Menyiapkan...".into(), ..Default::default() };
    thread::spawn(move || {
        let result = run_sd(&ctx, &base, p, &prompt, (w, h), reference.as_ref(), frames, &outdir, &st);
        let mut g = st.lock().unwrap();
        g.running = false;
        g.pid = None;
        // A cancelled run is not a failure: show nothing instead of an error.
        g.result = (!g.cancel).then(|| result.map(|path| (path, started.elapsed())));
        drop(g);
        ctx.request_repaint();
    });
}

/// One generation in a "Cerita" batch.
pub struct Task {
    pub scene: usize,
    pub preset: &'static Preset,
    pub prompt: String,
    pub size: (u32, u32),
    pub frames: u32,
    /// First frame of a clip.
    pub input: Option<PathBuf>,
}

/// Run `tasks` one after another on the generation state, so its progress bar shows them and nothing else
/// starts meanwhile. Each finished file lands in `done`; stops at the first error or on Batal.
pub fn generate_batch(
    ctx: egui::Context,
    base: PathBuf,
    tasks: Vec<Task>,
    outdir: PathBuf,
    st: Shared<Gen>,
    done: Shared<Vec<(usize, Result<PathBuf, String>)>>,
) {
    {
        let mut g = st.lock().unwrap();
        let result = g.result.take(); // keep the Buat gambar tab's last result
        *g = Gen { running: true, status: "Menyiapkan...".into(), result, ..Default::default() };
    }
    thread::spawn(move || {
        let n = tasks.len();
        for (i, t) in tasks.into_iter().enumerate() {
            {
                let mut g = st.lock().unwrap();
                if g.cancel {
                    break;
                }
                (g.batch, g.step, g.started) = (Some((i + 1, n)), None, Some(Instant::now()));
            }
            let reference = t.input.map(|path| Reference { path, strength: 0.75 });
            let result = run_sd(&ctx, &base, t.preset, &t.prompt, t.size, reference.as_ref(), t.frames, &outdir, &st);
            if st.lock().unwrap().cancel {
                break;
            }
            let failed = result.is_err();
            done.lock().unwrap().push((t.scene, result));
            ctx.request_repaint();
            if failed {
                break;
            }
        }
        let mut g = st.lock().unwrap();
        (g.running, g.pid, g.batch) = (false, None, None);
        drop(g);
        ctx.request_repaint();
    });
}

pub const FFMPEG_MISSING: &str = "Video butuh FFmpeg. Pasang lewat terminal: winget install Gyan.FFmpeg, lalu buka ulang app.";

pub fn ffmpeg_ok() -> bool {
    Command::new("ffmpeg").arg("-version").creation_flags(NO_WINDOW).output().is_ok_and(|o| o.status.success())
}

/// Glue clips into one video without re-encoding: they share size, fps and codec.
pub fn join_clips(clips: &[PathBuf], out: &Path) -> Result<(), String> {
    let list = std::env::temp_dir().join("image-models-clips.txt");
    // ffmpeg's concat list: forward slashes, single quotes escaped as '\''
    let text: String = clips
        .iter()
        .map(|c| format!("file '{}'\n", c.display().to_string().replace('\\', "/").replace('\'', "'\\''")))
        .collect();
    fs::write(&list, text).map_err(|e| e.to_string())?;
    let o = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list)
        .args(["-c", "copy"])
        .arg(out)
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|_| FFMPEG_MISSING.to_string())?;
    if o.status.success() {
        Ok(())
    } else {
        let why = String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or_default().to_string();
        Err(format!("Gagal menggabung video: {why}"))
    }
}

/// "Gambar acuan" for a generation.
#[derive(Clone)]
pub struct Reference {
    pub path: PathBuf,
    /// img2img only: how much may change, 0..1.
    pub strength: f32,
}

/// sd-cli stretches an img2img image to WxH, so crop it to that shape first. An edit reference keeps its
/// shape and is only scaled to about the output's pixel count. Both become PNG (the app also takes JPG).
fn prepare_reference(src: &Path, (w, h): (u32, u32), edit: bool) -> Result<PathBuf, String> {
    use image::imageops::FilterType;
    let img = image::open(src).map_err(|e| format!("Gambar acuan tidak bisa dibaca ({}): {e}", src.display()))?;
    let img = if edit {
        let scale = (f64::from(w * h) / f64::from(img.width() * img.height())).sqrt().min(1.0);
        img.resize((f64::from(img.width()) * scale) as u32, (f64::from(img.height()) * scale) as u32, FilterType::Triangle)
    } else {
        img.resize_to_fill(w, h, FilterType::Triangle)
    };
    let out = std::env::temp_dir().join("image-models-reference.png");
    img.to_rgb8().save(&out).map_err(|e| format!("Gambar acuan tidak bisa disiapkan: {e}"))?;
    Ok(out)
}

/// Windows' own file dialog through PowerShell, so the app needs no dialog crate. Runs on its own thread
/// and puts the chosen file in `out`; cancelling leaves it as it was.
pub fn pick_image(ctx: egui::Context, out: Shared<Option<PathBuf>>) {
    const SCRIPT: &str = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; \
        $owner = New-Object Windows.Forms.Form -Property @{ TopMost = $true }; \
        $d = New-Object Windows.Forms.OpenFileDialog -Property @{ Title = 'Pilih gambar acuan'; \
        Filter = 'Gambar (PNG, JPG)|*.png;*.jpg;*.jpeg' }; if ($d.ShowDialog($owner) -eq 'OK') { $d.FileName }";
    thread::spawn(move || {
        let ps = Command::new("powershell").args(["-NoProfile", "-STA", "-Command", SCRIPT]).creation_flags(NO_WINDOW).output();
        let Ok(o) = ps else { return };
        let path = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if !path.is_empty() {
            *out.lock().unwrap() = Some(PathBuf::from(path));
            ctx.request_repaint();
        }
    });
}

fn run_sd(
    ctx: &egui::Context,
    base: &Path,
    p: &Preset,
    prompt: &str,
    (w, h): (u32, u32),
    reference: Option<&Reference>,
    frames: u32,
    outdir: &Path,
    st: &Shared<Gen>,
) -> Result<PathBuf, String> {
    if sd_busy() {
        return Err("Masih ada proses generate lain (OpenCode / terminal). Tunggu selesai lalu coba lagi.".into());
    }
    if p.video && !ffmpeg_ok() {
        return Err(FFMPEG_MISSING.into()); // sd-cli writes .mp4 through ffmpeg
    }
    st.lock().unwrap().status = "Mengosongkan VRAM (unload model Ollama)...".into();
    unload_ollama();
    fs::create_dir_all(outdir).map_err(|e| format!("Folder output tidak bisa dibuat: {e}"))?;
    let out = outdir.join(if p.video { format!("vid-{}.mp4", local_stamp()) } else { format!("img-{}.png", local_stamp()) });
    let mut extra: Vec<std::ffi::OsString> = Vec::new();
    if let Some(r) = reference {
        let img = prepare_reference(&r.path, (w, h), p.edit)?;
        let strength = format!("{:.2}", r.strength);
        // edit: reference image; video: first frame; otherwise img2img
        let args: &[&str] = if p.edit { &["-r"] } else if p.video { &["-i"] } else { &["--strength", &strength, "-i"] };
        extra.extend(args.iter().map(Into::into));
        extra.push(img.into());
    }
    if p.video {
        extra.extend(["--video-frames".into(), frames.to_string().into(), "--fps".into(), catalog::FPS.to_string().into()]);
    }
    let mut child = Command::new(catalog::sd_cli(base))
        .args(catalog::resolve_args(&base.join("models"), p))
        .args(extra)
        .arg("-p")
        .arg(format!("{}{}", prompt.trim(), p.prompt_suffix))
        .args(["-W", &w.to_string(), "-H", &h.to_string(), "-s", "-1", "-o"])
        .arg(&out)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(NO_WINDOW)
        .spawn()
        .map_err(|e| format!("sd-cli.exe tidak bisa dijalankan: {e}"))?;
    {
        let mut g = st.lock().unwrap();
        g.status = "Memuat model ke GPU...".into();
        if g.cancel {
            kill(child.id());
        } else {
            g.pid = Some(child.id());
        }
    }
    let streams: Vec<Box<dyn Read + Send>> = [
        child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
        child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .collect();
    let readers: Vec<_> = streams
        .into_iter()
        .map(|r| {
            let (st, ctx) = (st.clone(), ctx.clone());
            thread::spawn(move || pump(r, st, ctx))
        })
        .collect();
    let ok = child.wait().is_ok_and(|s| s.success());
    for r in readers {
        let _ = r.join();
    }
    let g = st.lock().unwrap();
    if g.cancel {
        let _ = fs::remove_file(&out);
        return Err("Dibatalkan.".into());
    }
    if ok && out.exists() {
        Ok(out)
    } else {
        Err(g.last_error.clone().unwrap_or_else(|| format!("Gagal: {}", g.status)))
    }
}

// ---------------------------------------------------------------- prompt enhancer

/// Sonnet: ~3.3 s and noticeably richer prompts than Haiku (~2.5 s).
const ENHANCE_MODEL: &str = "sonnet";

#[derive(Default)]
pub struct Enhance {
    pub running: bool,
    pub result: Option<Result<String, String>>,
    cancel: bool,
    pid: Option<u32>,
}

impl Enhance {
    pub fn cancel(&mut self) {
        self.cancel = true;
        if let Some(pid) = self.pid {
            kill(pid);
        }
    }
}

/// Where Claude finds the reference image: the only file in the folder it runs in.
const LOOK: &str = "The image is reference.png in the current folder: look at it with the Read tool first.";

fn system_prompt(p: &Preset, (w, h): (u32, u32), reference: bool) -> String {
    if p.video {
        let start = if reference {
            format!(" The clip starts from an existing image. {LOOK} Describe what happens next, keeping its subject and setting.")
        } else {
            String::new()
        };
        return format!(
            "You write prompts for {}, a local model that makes short video clips ({w}x{h}, a few seconds).{start} {}\n\
             The user gives an idea, in any language. Keep every detail they gave.\n\
             Output only the prompt, written in English, on one line: no quotes around it, no markdown, no explanation.",
            p.name, p.prompt_guide
        );
    }
    if reference && p.edit {
        return format!(
            "You write edit instructions for {}, a local model that edits an existing image. {LOOK} \
             The user describes the change, in any language. Rewrite it into ONE clear English instruction of \
             10-40 words: say exactly what to change, then what must stay the same. Keep every detail they gave. If \
             words should appear in the image, put them in single quotes.\n\
             Output only the instruction, on one line: no quotes around it, no markdown, no explanation.",
            p.name
        );
    }
    let frame = match w.cmp(&h) {
        std::cmp::Ordering::Equal => "square",
        std::cmp::Ordering::Less => "portrait",
        std::cmp::Ordering::Greater => "landscape",
    };
    format!(
        "You write prompts for {name}, a text-to-image model that runs locally. {guide}\n\
         The image will be {w}x{h} pixels ({frame}); compose for that frame.{redraw}\n\
         The user gives an idea or a rough prompt, in any language. Keep every subject, detail and constraint they \
         gave and only add what makes the picture clearer. If it is already a good prompt, improve it lightly.\n\
         Output only the prompt, written in English, on one line: no quotes around it, no markdown, no explanation.",
        name = p.name,
        guide = p.prompt_guide,
        redraw = if reference {
            format!(
                " It is redrawn from an existing image. {LOOK} Describe the whole picture the user wants, keeping \
                 what is in that image unless they ask to change it."
            )
        } else {
            String::new()
        },
    )
}

/// One line, no wrapping quotes; double quotes become single so the prompt also works in gen-image.cmd.
fn clean_prompt(s: &str) -> String {
    let line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let unwrapped = ['"', '`'].iter().fold(line.as_str(), |l, &q| {
        l.strip_prefix(q).and_then(|l| l.strip_suffix(q)).unwrap_or(l)
    });
    unwrapped.replace('"', "'").trim().to_string()
}

/// Ask Claude Code (`claude -p`, the user's own login) to rewrite `idea` into a prompt for `p`.
pub fn enhance(
    ctx: egui::Context,
    p: &'static Preset,
    idea: String,
    size: (u32, u32),
    reference: Option<PathBuf>,
    st: Shared<Enhance>,
) {
    let system = system_prompt(p, size, reference.is_some());
    ask_claude(ctx, system, idea, reference, true, st);
}

/// Ask Claude Code with any system prompt. `one_line` flattens the reply into a prompt; otherwise it is
/// kept as written (the scene list for "Cerita").
pub fn ask_claude(
    ctx: egui::Context,
    system: String,
    idea: String,
    reference: Option<PathBuf>,
    one_line: bool,
    st: Shared<Enhance>,
) {
    *st.lock().unwrap() = Enhance { running: true, ..Default::default() };
    thread::spawn(move || {
        let result = run_claude(&system, &idea, reference.as_deref(), &st);
        let result = result.map(|t| if one_line { clean_prompt(&t) } else { t });
        let mut s = st.lock().unwrap();
        s.running = false;
        s.pid = None;
        s.result = (!s.cancel).then_some(result);
        drop(s);
        ctx.request_repaint();
    });
}

fn run_claude(system: &str, idea: &str, reference: Option<&Path>, st: &Shared<Enhance>) -> Result<String, String> {
    use std::io::Write;
    // No MCP servers, no user/project settings (so no hooks or plugins), no saved session, and a neutral
    // working folder so no project CLAUDE.md leaks in. With a reference image the only tool is Read, and
    // without --allowedTools print mode may only read inside its own folder, which holds just that image.
    // The idea goes through stdin, so text starting with "-" is never read as an option.
    let (tools, cwd) = match reference {
        Some(src) => {
            let dir = std::env::temp_dir().join("image-models-enhance");
            let img = image::open(src).map_err(|e| format!("Gambar acuan tidak bisa dibaca: {e}"))?;
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let small = img.thumbnail(768, 768).to_rgb8(); // fewer tokens, same content
            small.save(dir.join("reference.png")).map_err(|e| e.to_string())?;
            ("Read", dir)
        }
        None => ("", std::env::temp_dir()),
    };
    let mut child = Command::new("claude")
        .args(["-p", "--model", ENHANCE_MODEL, "--tools", tools, "--strict-mcp-config", "--setting-sources", ""])
        .args(["--no-session-persistence", "--system-prompt", system])
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(NO_WINDOW)
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                "Claude Code tidak ditemukan. Pasang dari claude.com/claude-code lalu login sekali di terminal.".to_string()
            }
            _ => format!("Claude Code tidak bisa dijalankan: {e}"),
        })?;
    {
        let mut s = st.lock().unwrap();
        if s.cancel {
            kill(child.id());
        } else {
            s.pid = Some(child.id());
        }
    }
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(idea.as_bytes()); // dropping stdin closes it, so claude starts
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || text.is_empty() {
        let why = String::from_utf8_lossy(&out.stderr).trim().lines().next().unwrap_or_default().to_string();
        let why = if why.is_empty() { text } else { why };
        return Err(format!("Claude gagal: {}", why.chars().take(200).collect::<String>()));
    }
    Ok(text)
}

// ---------------------------------------------------------------- update check

#[derive(Clone, PartialEq)]
pub enum Update {
    Checking,
    Latest,
    Available(String),
    Unknown,
}

pub fn check_update(ctx: egui::Context, st: Shared<Update>) {
    thread::spawn(move || {
        let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
        let out = Command::new("curl.exe")
            .args(["-sfL", "--max-time", "15", "-H", "Accept: application/vnd.github+json", &url])
            .creation_flags(NO_WINDOW)
            .output();
        let tag = out
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| json_str(&String::from_utf8_lossy(&o.stdout), "tag_name"));
        *st.lock().unwrap() = match tag {
            Some(t) if is_newer(&t, env!("CARGO_PKG_VERSION")) => Update::Available(t),
            Some(_) => Update::Latest,
            None => Update::Unknown, // offline, rate-limited, or no release yet
        };
        ctx.request_repaint();
    });
}

// ponytail: one string field from a known API response does not need a JSON parser.
fn json_str(json: &str, key: &str) -> Option<String> {
    let key = format!("\"{key}\"");
    let rest = &json[json.find(&key)? + key.len()..];
    let rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

fn version(s: &str) -> Option<(u32, u32, u32)> {
    let mut it = s.trim().trim_start_matches('v').split(['.', '-']).map(|n| n.parse::<u32>().ok());
    Some((it.next()??, it.next()??, it.next()??))
}

pub fn is_newer(tag: &str, current: &str) -> bool {
    matches!((version(tag), version(current)), (Some(a), Some(b)) if a > b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_progress_is_parsed() {
        assert_eq!(parse_step("  |=====>      | 6/8 - 3.61it/s - ETA 00:02"), Some((6, 8)));
        assert_eq!(parse_step("  |===>   | 12/28 - 1.20s/it"), Some((12, 28)));
        assert_eq!(parse_step("[I] loading 1/3 tensors"), None);
    }

    #[test]
    fn release_tag_is_read_and_compared() {
        let body = r#"{"url":"x","tag_name" : "v1.2.0","name":"v1.2.0 \"Spring\""}"#;
        assert_eq!(json_str(body, "tag_name").as_deref(), Some("v1.2.0"));
        assert_eq!(json_str(body, "missing"), None);
        assert!(is_newer("v1.2.0", "1.0.0"));
        assert!(is_newer("v1.10.0", "1.9.3"));
        assert!(!is_newer("v1.0.0", "1.0.0"));
        assert!(!is_newer("v0.9.9", "1.0.0"));
        assert!(!is_newer("nightly", "1.0.0"));
    }

    #[test]
    fn enhanced_prompt_is_cleaned_and_system_prompt_fits_the_model() {
        assert_eq!(clean_prompt("\"a cat\nsleeping,  sign reads \"HI\"\"\n"), "a cat sleeping, sign reads 'HI'");
        assert_eq!(clean_prompt("`1girl, solo`"), "1girl, solo");
        let anime = system_prompt(catalog::find("animagine").unwrap(), (832, 1216), false);
        assert!(anime.contains("Animagine XL 4.0") && anime.contains("written in English") && anime.contains("Danbooru") && anime.contains("832x1216 pixels (portrait)"));
        let edit = system_prompt(catalog::find("klein").unwrap(), (1024, 1024), true);
        assert!(edit.contains("edit instructions") && edit.contains("reference.png") && !edit.contains("40-90 words"));
        assert!(system_prompt(catalog::find("zimage").unwrap(), (1024, 1024), true).contains("redrawn from an existing image. The image is reference.png"));
    }

    #[test]
    fn img2img_reference_is_cropped_to_the_output_shape() {
        let src = std::env::temp_dir().join("image-models-ref-test.jpg");
        image::RgbImage::new(400, 300).save(&src).unwrap();
        let out = prepare_reference(&src, (832, 1216), false).unwrap();
        assert_eq!(image::image_dimensions(&out).unwrap(), (832, 1216));
        let out = prepare_reference(&src, (1024, 1024), true).unwrap(); // smaller than 1 MP: kept as is
        assert_eq!(image::image_dimensions(&out).unwrap(), (400, 300));
        let _ = fs::remove_file(src);
    }

    #[test]
    fn local_stamp_looks_like_a_date() {
        let s = local_stamp();
        assert_eq!(s.len(), 15, "{s}");
        assert!(s.starts_with("20") && s.as_bytes()[8] == b'-', "{s}");
    }
}
