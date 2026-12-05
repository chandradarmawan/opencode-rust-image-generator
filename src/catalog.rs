//! Model catalog, the image engine, and the files shared with `gen-image.cmd`.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub struct FileSpec {
    pub name: &'static str,
    pub url: &'static str,
    pub size: u64,
}

pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    /// Shown as badges in "Jelajahi model".
    pub tags: &'static [&'static str],
    pub license: &'static str,
    /// Edits a reference image (`-r`); other models redraw it as img2img (`-i`).
    pub edit: bool,
    /// Makes video clips (Wan); never the active image model.
    pub video: bool,
    pub prompt_hint: &'static str,
    /// How Claude should write prompts for this model ("Perbaiki prompt").
    pub prompt_guide: &'static str,
    pub files: &'static [FileSpec],
    /// sd-cli arguments; "@name" means a file in the models folder.
    pub args: &'static [&'static str],
    pub prompt_suffix: &'static str,
}

/// stable-diffusion.cpp, Vulkan build (works on AMD, NVIDIA and Intel GPUs). The zip has no subfolder.
pub const ENGINE: FileSpec = FileSpec {
    name: "sd-master-f036d77-bin-win-vulkan-x64.zip",
    url: "https://github.com/leejet/stable-diffusion.cpp/releases/download/master-1195-f036d77/sd-master-f036d77-bin-win-vulkan-x64.zip",
    size: 32_496_514,
};

// Z-Image Turbo and FLUX.2 Klein 4B were trained with the same Qwen3-4B text encoder.
const QWEN3_4B: FileSpec = FileSpec {
    name: "Qwen3-4B-Instruct-2507-Q6_K.gguf",
    url: "https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/main/Qwen3-4B-Instruct-2507-Q6_K.gguf",
    size: 3_306_261_600,
};

const FLUX2_VAE: FileSpec = FileSpec {
    name: "flux2-vae.safetensors",
    url: "https://huggingface.co/Comfy-Org/flux2-dev/resolve/main/split_files/vae/flux2-vae.safetensors",
    size: 336_213_556,
};

const SDXL_VAE: FileSpec = FileSpec {
    name: "sdxl_vae.safetensors",
    url: "https://huggingface.co/madebyollin/sdxl-vae-fp16-fix/resolve/main/sdxl_vae.safetensors",
    size: 334_641_162,
};

// ponytail: hardcoded catalog; add a model = add an entry here and rebuild.
pub const PRESETS: &[Preset] = &[
    Preset {
        id: "zimage",
        name: "Z-Image Turbo",
        desc: "Realistis / foto. 8 langkah (~18 detik).",
        tags: &["Foto"],
        license: "Apache 2.0",
        edit: false,
        video: false,
        prompt_hint: "Contoh: a cozy wooden cabin in snowy mountains at dusk, warm window light, cinematic photo",
        prompt_guide: "It is photorealistic and understands natural English sentences. Write 40-90 words: the main \
            subject first with concrete details (appearance, clothing, pose, expression), then the setting, lighting \
            (time of day, light quality and direction), composition and camera (shot size, angle, lens, depth of \
            field), style (photo, film, illustration) and mood. Be specific and visual; avoid empty words like \
            beautiful or stunning.",
        files: &[
            FileSpec {
                name: "z_image_turbo-Q8_0.gguf",
                url: "https://huggingface.co/leejet/Z-Image-Turbo-GGUF/resolve/main/z_image_turbo-Q8_0.gguf",
                size: 6_577_440_704,
            },
            QWEN3_4B,
            FileSpec {
                name: "ae.safetensors",
                url: "https://huggingface.co/Comfy-Org/Z-Image-Turbo/resolve/main/split_files/vae/ae.safetensors",
                size: 335_304_388,
            },
        ],
        args: &[
            "--diffusion-model", "@z_image_turbo-Q8_0.gguf",
            "--llm", "@Qwen3-4B-Instruct-2507-Q6_K.gguf",
            "--vae", "@ae.safetensors",
            "--cfg-scale", "1.0", "--steps", "8",
        ],
        prompt_suffix: "",
    },
    Preset {
        id: "klein",
        name: "FLUX.2 Klein 4B",
        desc: "Paling cepat (~9 detik). Serba bisa, patuh prompt, bisa menulis teks di gambar.",
        tags: &["Serba bisa", "Teks", "Cepat", "Edit gambar"],
        license: "Apache 2.0",
        edit: true,
        video: false,
        prompt_hint: "Contoh: a neon sign that reads OPEN LATE on a rainy street at night, reflections, photo",
        prompt_guide: "It follows natural English closely and can render text. Write 40-90 words: the main subject \
            first with concrete details, then the setting, lighting, composition and camera, style and mood. If the \
            image should contain words, put the exact words in single quotes and say where and in what lettering \
            they appear. Be specific and visual; avoid empty words like beautiful or stunning.",
        files: &[
            FileSpec {
                name: "flux-2-klein-4b-Q8_0.gguf",
                url: "https://huggingface.co/leejet/FLUX.2-klein-4B-GGUF/resolve/main/flux-2-klein-4b-Q8_0.gguf",
                size: 4_300_629_440,
            },
            QWEN3_4B,
            FLUX2_VAE,
        ],
        args: &[
            "--diffusion-model", "@flux-2-klein-4b-Q8_0.gguf",
            "--llm", "@Qwen3-4B-Instruct-2507-Q6_K.gguf",
            "--vae", "@flux2-vae.safetensors",
            "--cfg-scale", "1.0", "--steps", "4",
        ],
        prompt_suffix: "",
    },
    Preset {
        id: "flux3klein",
        name: "FLUX.3 Klein",
        desc: "Generasi terbaru FLUX. Detail paling tajam, patuh prompt, bisa menulis teks. 16 langkah (~26 detik, edit ~50 detik).",
        tags: &["Serba bisa", "Teks", "Edit gambar", "Terbaru"],
        license: "FLUX Kommunity",
        edit: true,
        video: false,
        prompt_hint: "Contoh: a ceramic mug with the words GOOD MORNING on a sunny kitchen table, product photo",
        prompt_guide: "It follows natural English closely and renders text well. Write 40-90 words: the main subject \
            first with concrete details, then the setting, lighting, composition and camera, style and mood. If the \
            image should contain words, put the exact words in single quotes and say where and in what lettering \
            they appear. Be specific and visual; avoid empty words like beautiful or stunning.",
        files: &[
            FileSpec {
                name: "flux3-image-klein-Q8_0.gguf",
                url: "https://huggingface.co/leejet/flux-3-image-klein-GGUF/resolve/main/flux3-image-klein-Q8_0.gguf",
                size: 6_151_716_032,
            },
            FileSpec {
                name: "Qwen3VL-4B-Instruct-Q8_0.gguf",
                url: "https://huggingface.co/Qwen/Qwen3-VL-4B-Instruct-GGUF/resolve/main/Qwen3VL-4B-Instruct-Q8_0.gguf",
                size: 4_280_406_144,
            },
            FLUX2_VAE,
        ],
        args: &[
            "--diffusion-model", "@flux3-image-klein-Q8_0.gguf",
            "--llm", "@Qwen3VL-4B-Instruct-Q8_0.gguf",
            "--vae", "@flux2-vae.safetensors",
            "--cfg-scale", "1.0", "--steps", "16", "--sampling-method", "euler",
        ],
        prompt_suffix: "",
    },
    Preset {
        id: "realvis",
        name: "RealVisXL V5 Lightning",
        desc: "Foto realistis (SDXL), wajah dan kulit natural. 5 langkah (~8 detik).",
        tags: &["Foto", "Cepat"],
        license: "OpenRAIL++",
        edit: false,
        video: false,
        prompt_hint: "Contoh: RAW photo, portrait of an old fisherman, weathered face, golden hour, 85mm, film grain",
        prompt_guide: "It is a photorealistic SDXL model. Write 25-60 words as comma-separated English phrases: the \
            main subject with concrete details (age, face, hair, clothing, pose, expression), then the setting, \
            lighting, camera and lens (shot size, angle, focal length, depth of field) and photo style (RAW photo, \
            film grain, color grading). Do not add negative words; they are handled separately.",
        files: &[
            FileSpec {
                name: "RealVisXL_V5.0_Lightning_fp16.safetensors",
                url: "https://huggingface.co/SG161222/RealVisXL_V5.0_Lightning/resolve/main/RealVisXL_V5.0_Lightning_fp16.safetensors",
                size: 6_938_065_512,
            },
            SDXL_VAE,
        ],
        // Settings from the model card: 5 steps, CFG 1-2, DPM++ SDE Karras.
        args: &[
            "-m", "@RealVisXL_V5.0_Lightning_fp16.safetensors",
            "--vae", "@sdxl_vae.safetensors",
            "--cfg-scale", "1.5", "--steps", "5", "--sampling-method", "dpm++2m_sde", "--scheduler", "karras",
            "-n", "octane render, render, drawing, anime, bad photo, bad photography, worst quality, low quality, blurry, bad teeth, deformed lips, bad anatomy, bad proportions, deformed iris, deformed pupils, deformed eyes, deformed face, ugly face, deformed hands, bad hands, fused fingers, mutation, disfigured",
        ],
        prompt_suffix: "",
    },
    Preset {
        id: "animagine",
        name: "Animagine XL 4.0",
        desc: "Gaya anime (SDXL). Prompt paling bagus pakai tag. 28 langkah (~17 detik).",
        tags: &["Anime"],
        license: "OpenRAIL++",
        edit: false,
        video: false,
        prompt_hint: "Contoh: 1girl, solo, long silver hair, school uniform, cherry blossoms, smile, looking at viewer",
        prompt_guide: "It is an SDXL anime model trained on Danbooru tags. Write 15-35 comma-separated lowercase \
            Danbooru tags in this order: subject count (1girl, 1boy, 2girls, no humans), character and series if \
            any, appearance (hair, eyes, clothes), expression, pose or action, background and setting, lighting, \
            framing (upper body, full body, from above). Do not add quality tags like masterpiece or best quality; \
            they are added automatically.",
        files: &[
            FileSpec {
                name: "animagine-xl-4.0-opt.safetensors",
                url: "https://huggingface.co/cagliostrolab/animagine-xl-4.0/resolve/main/animagine-xl-4.0-opt.safetensors",
                size: 6_938_350_040,
            },
            SDXL_VAE,
        ],
        args: &[
            "-m", "@animagine-xl-4.0-opt.safetensors",
            "--vae", "@sdxl_vae.safetensors",
            "--cfg-scale", "5", "--steps", "28", "--sampling-method", "euler_a",
            "-n", "lowres, bad anatomy, bad hands, text, error, missing finger, extra digits, fewer digits, cropped, worst quality, low quality, low score, bad score, average score, signature, watermark, username, blurry",
        ],
        prompt_suffix: ", masterpiece, high score, great score, absurdres",
    },
    Preset {
        id: "wan22",
        name: "Wan 2.2 TI2V 5B",
        desc: "Video dari teks atau dari gambar (frame pertama). Klip 1,5–5 detik di 480p, ~1,5–8 menit per klip.",
        tags: &["Video"],
        license: "Apache 2.0",
        edit: false,
        video: true,
        prompt_hint: "Contoh: the cat slowly wakes up, yawns and looks out of the rainy window, static shot",
        prompt_guide: "Write 30-70 words: briefly name the subject and setting so they stay the same, then the motion \
            in time order (what moves, how, how fast), then the shot (static shot, slow push-in, pan, tracking shot) \
            and the look (realistic or animated, lighting). Never write the word camera: the model may draw one. \
            Only what can happen in a few seconds; one continuous shot.",
        files: &[
            FileSpec {
                name: "Wan2.2-TI2V-5B-Q8_0.gguf",
                url: "https://huggingface.co/QuantStack/Wan2.2-TI2V-5B-GGUF/resolve/main/Wan2.2-TI2V-5B-Q8_0.gguf",
                size: 5_400_179_040,
            },
            FileSpec {
                name: "umt5-xxl-encoder-Q8_0.gguf",
                url: "https://huggingface.co/city96/umt5-xxl-encoder-gguf/resolve/main/umt5-xxl-encoder-Q8_0.gguf",
                size: 6_043_068_256,
            },
            FileSpec {
                name: "wan2.2_vae.safetensors",
                url: "https://huggingface.co/Comfy-Org/Wan_2.2_ComfyUI_Repackaged/resolve/main/split_files/vae/wan2.2_vae.safetensors",
                size: 1_409_400_960,
            },
        ],
        // Wan 2.2's own settings (shift 5, CFG 5) and 30 steps: sd.cpp's example (CFG 6, 20 steps) left purple
        // blotches on moving parts. Tiled VAE decode: 21 s instead of 36 s per 33 frames, same picture.
        // The negative prompt is Wan's official one, in Chinese like its training captions.
        args: &[
            "-M", "vid_gen",
            "--diffusion-model", "@Wan2.2-TI2V-5B-Q8_0.gguf",
            "--t5xxl", "@umt5-xxl-encoder-Q8_0.gguf",
            "--vae", "@wan2.2_vae.safetensors",
            "--cfg-scale", "5.0", "--sampling-method", "euler", "--flow-shift", "5.0", "--steps", "30", "--vae-tiling",
            "-n", "色调艳丽，过曝，静态，细节模糊不清，字幕，风格，作品，画作，画面，静止，整体发灰，最差质量，低质量，JPEG压缩残留，丑陋的，残缺的，多余的手指，画得不好的手部，画得不好的脸部，畸形的，毁容的，形态畸形的肢体，手指融合，静止不动的画面，杂乱的背景，三条腿，背景人很多，倒着走",
        ],
        prompt_suffix: "",
    },
];

/// (label, ratio, width, height)
pub const SIZES: [(&str, &str, u32, u32); 3] = [
    ("Kotak", "1:1", 1024, 1024),
    ("Potret", "2:3", 832, 1216),
    ("Lanskap", "3:2", 1216, 832),
];

pub fn base_dir() -> PathBuf {
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("sd-cpp")
}

pub fn sd_cli(base: &Path) -> PathBuf {
    base.join("bin").join("sd-cli.exe")
}

/// Video sizes in the same order as SIZES; Wan wants multiples of 32, and 480p keeps a clip to minutes.
pub const VIDEO_SIZES: [(u32, u32); 3] = [(640, 640), (480, 832), (832, 480)];

pub const FPS: u32 = 24;

/// (label, frames, time on an RX 9070 XT). Wan needs 4n+1 frames; measured: 33 frames 94 s, 81 frames 244 s.
pub const DURATIONS: [(&str, u32, &str); 3] = [("1,5 dtk", 37, "~2 mnt"), ("3 dtk", 73, "~3,5 mnt"), ("5 dtk", 121, "~7 mnt")];

/// The installed video model, if any.
pub fn video_model(models: &Path) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.video && installed(models, p))
}

pub fn find(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// The preset whose files include `file`, e.g. the "Model:" name sd-cli writes into each PNG.
pub fn by_file(file: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.files.iter().any(|f| f.name == file))
}

/// Hugging Face page of the preset's main file.
pub fn page_url(p: &Preset) -> &'static str {
    let url = p.files[0].url;
    url.find("/resolve/").map_or(url, |i| &url[..i])
}

pub fn gb(bytes: u64) -> f64 {
    bytes as f64 / 1e9
}

pub fn file_ok(models: &Path, f: &FileSpec) -> bool {
    fs::metadata(models.join(f.name)).is_ok_and(|m| m.len() == f.size)
}

pub fn installed(models: &Path, p: &Preset) -> bool {
    p.files.iter().all(|f| file_ok(models, f))
}

pub fn total_bytes(p: &Preset) -> u64 {
    p.files.iter().map(|f| f.size).sum()
}

pub fn missing_bytes(models: &Path, p: &Preset) -> u64 {
    p.files.iter().filter(|f| !file_ok(models, f)).map(|f| f.size).sum()
}

/// An interrupted download left a `.part` file that the next download resumes.
pub fn has_partial(models: &Path, p: &Preset) -> bool {
    p.files.iter().any(|f| models.join(format!("{}.part", f.name)).exists())
}

/// Added to every model: direct convolution in the VAE. With the default (im2col) the 1024 px decode
/// needs a huge buffer and took 25-27 s on an RX 9070 XT (Vulkan); direct takes 1.5 s, same pixels.
const COMMON_ARGS: [&str; 2] = ["--conv-direct", "auto,vae=on"];

pub fn resolve_args(models: &Path, p: &Preset) -> Vec<String> {
    p.args
        .iter()
        .map(|a| match a.strip_prefix('@') {
            Some(file) => models.join(file).display().to_string(),
            None => a.to_string(),
        })
        .chain(COMMON_ARGS.iter().filter(|_| !p.video).map(|a| a.to_string())) // Wan's 3D VAE is slower with it
        .collect()
}

/// Batch file read by gen-image.cmd. First line carries the preset id for the app.
pub fn active_cmd(models: &Path, p: &Preset) -> String {
    let args: Vec<String> = resolve_args(models, p)
        .into_iter()
        .map(|a| if a.contains([' ', ',', '\\']) { format!("\"{a}\"") } else { a })
        .collect();
    format!(
        "@rem active={}\r\nset \"MODEL_NAME={}\"\r\nset MODEL_ARGS={}\r\nset \"PROMPT_SUFFIX={}\"\r\n",
        p.id,
        p.name,
        args.join(" "),
        p.prompt_suffix
    )
}

pub fn read_active(base: &Path) -> Option<String> {
    let s = fs::read_to_string(base.join("active.cmd")).ok()?;
    Some(s.lines().next()?.strip_prefix("@rem active=")?.trim().to_string())
}

/// Delete a preset's files, keeping files that another installed preset still uses.
pub fn delete_preset(models: &Path, p: &Preset) {
    for f in p.files {
        let shared = PRESETS
            .iter()
            .any(|o| o.id != p.id && o.files.iter().any(|g| g.name == f.name) && installed(models, o));
        if !shared {
            let _ = fs::remove_file(models.join(f.name));
        }
        let _ = fs::remove_file(models.join(format!("{}.part", f.name)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_cmd_quotes_paths_and_negative_prompt() {
        let models = Path::new(r"C:\Users\x\sd-cpp\models");
        let s = active_cmd(models, find("animagine").unwrap());
        assert!(s.starts_with("@rem active=animagine\r\n"));
        assert!(s.contains(r#"-m "C:\Users\x\sd-cpp\models\animagine-xl-4.0-opt.safetensors""#));
        assert!(s.contains(r#"-n "lowres, bad anatomy"#));
        assert!(s.contains(r#"--cfg-scale 5 --steps 28"#));
        assert!(s.contains("set \"PROMPT_SUFFIX=, masterpiece"));
        assert!(s.contains(r#"--conv-direct "auto,vae=on""#));
    }

    #[test]
    fn model_file_maps_to_preset_and_page() {
        assert_eq!(by_file("flux3-image-klein-Q8_0.gguf").unwrap().id, "flux3klein");
        assert_eq!(page_url(find("realvis").unwrap()), "https://huggingface.co/SG161222/RealVisXL_V5.0_Lightning");
    }

    #[test]
    fn video_durations_fit_wan() {
        for (_, frames, _) in DURATIONS {
            assert_eq!(frames % 4, 1, "Wan needs 4n+1 frames");
        }
        for (w, h) in VIDEO_SIZES {
            assert!(w % 32 == 0 && h % 32 == 0);
        }
        let wan = resolve_args(Path::new("m"), find("wan22").unwrap());
        assert!(wan.contains(&"vid_gen".to_string()) && !wan.contains(&"--conv-direct".to_string()));
    }

    #[test]
    fn every_preset_arg_file_is_in_its_file_list() {
        for p in PRESETS {
            for a in p.args.iter().filter_map(|a| a.strip_prefix('@')) {
                assert!(p.files.iter().any(|f| f.name == a), "{}: {a} missing from files", p.id);
            }
        }
    }
}
