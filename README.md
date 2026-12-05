# Image Models

<img src="assets/icon.png" width="64" align="right" alt="">

A small Windows desktop app (Rust + egui) to run local image models with
[stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp), and to let
[OpenCode](https://opencode.ai) generate images with the model you picked.

- **Browse models:** the "Jelajahi model" tab lists every model with what it is good at, its size,
  license and page; download (resumable, with speed and time left), switch, delete.
- **Generate:** prompt, size, output folder, live step progress, cancel, in-app preview.
- **Image + prompt:** pick, drop or reuse a picture as "Gambar acuan". FLUX.2 Klein and FLUX.3 Klein
  edit it ("put a red hat on the cat, keep the rest"); the other models redraw it (img2img) with a
  "Perubahan" slider. The size follows the picture's shape.
- **Better prompts:** "Perbaiki prompt dengan Claude" turns a rough idea, in any language, into a
  detailed prompt written for the active model (sentences for Z-Image and FLUX, Danbooru tags for Animagine).
  With a reference image, Claude looks at it first. Needs [Claude Code](https://claude.com/claude-code),
  logged in once; it runs `claude -p` with no tools, or only Read on a copy of the reference image.
- **Video:** switch "Buat" to Video for a 1.5, 3 or 5 second clip with Wan 2.2 TI2V 5B, from text or with a
  reference image as the first frame (480p; about 2 / 3.5 / 7 minutes on a 16 GB GPU).
- **Story video ("Cerita"):** write a story idea and get a short video in four steps: Claude writes 3-6 scenes
  (an image prompt and a motion prompt each, repeating how the characters look so they stay the same), the
  active image model draws each scene, Wan animates each picture, and the clips are joined into one MP4.
  Every scene can be edited and redone before the next step.
- **History:** the "Riwayat" tab shows the images and videos in the output folder with the prompt, model and
  size stored in each file. "Pakai lagi" puts that prompt, size and model back to make a variation.
- **OpenCode:** the active model is also used by `gen-image.cmd`, so the agent can make images too.
- **One-click engine install:** the app downloads the stable-diffusion.cpp Vulkan build for you.
- **Update check:** the app tells you when a newer release is out.

The app's interface is in Indonesian.

## Requirements

- Windows 10/11, 64-bit
- A GPU with Vulkan support; 8 GB VRAM or more is recommended
- 8–13 GB of free disk space per model
- For video: [FFmpeg](https://ffmpeg.org) on `PATH` (`winget install Gyan.FFmpeg`)

## Install

1. Download `ImageModels-vX.Y.Z-windows-x64.exe` from [Releases](../../releases/latest) and run it.
2. Click **Pasang mesin** to install the image engine (about 32 MB, once).
3. Click **Download** on a model. The first one you download becomes the active model.
4. Write a prompt and click **Generate** (or press Ctrl+Enter).

Everything lives in `%USERPROFILE%\sd-cpp`:

| Path | What |
|---|---|
| `bin\` | stable-diffusion.cpp |
| `models\` | model files |
| `output\` | images made in the app (you can pick another folder) |
| `active.cmd` | the active model, read by `gen-image.cmd` |

## Models

| Model | Good for | Download |
|---|---|---|
| [Z-Image Turbo](https://huggingface.co/leejet/Z-Image-Turbo-GGUF) | photos, realistic images; 8 steps | 10.2 GB |
| [FLUX.2 Klein 4B](https://huggingface.co/leejet/FLUX.2-klein-4B-GGUF) | general use, text in images; 4 steps | 7.9 GB (3.3 GB shared with Z-Image) |
| [FLUX.3 Image Klein](https://huggingface.co/leejet/flux-3-image-klein-GGUF) | newest FLUX: sharp detail, text in images; 16 steps | 10.8 GB (VAE shared with FLUX.2 Klein) |
| [RealVisXL V5 Lightning](https://huggingface.co/SG161222/RealVisXL_V5.0_Lightning) | realistic photos and faces; 5 steps | 7.3 GB (VAE shared with Animagine) |
| [Animagine XL 4.0](https://huggingface.co/cagliostrolab/animagine-xl-4.0) | anime, prompts written as tags | 7.3 GB |
| [Wan 2.2 TI2V 5B](https://huggingface.co/QuantStack/Wan2.2-TI2V-5B-GGUF) | video clips from text or a first frame; used by Video and Cerita | 12.9 GB |

Each model has its own license; check its page before using images commercially.
To add a model, add an entry to `PRESETS` in [`src/catalog.rs`](src/catalog.rs) and rebuild.

If [Ollama](https://ollama.com) is running, the app unloads its models before generating,
because a chat model and an image model rarely fit in VRAM together. Ollama reloads them on the next message.

## Use it from OpenCode

1. Copy [`opencode/gen-image.cmd`](opencode/gen-image.cmd) to a folder on your `PATH`.
2. Append [`opencode/AGENTS.md`](opencode/AGENTS.md) to `%USERPROFILE%\.config\opencode\AGENTS.md`.
3. Ask OpenCode for an image. It runs `gen-image.cmd "prompt"`, which saves the image
   in the project folder and shows it. (Riwayat in the app shows the app's output folder only.)

You can also run it yourself: `gen-image.cmd "a red bicycle by a yellow wall, photo" 1216 832`.
Only one generation runs at a time; a second one waits for the first.

## Build from source

```
cargo build --release
```

The output is `target\release\image-models.exe`. With the MSVC toolchain this works as is.
With the GNU toolchain (`x86_64-pc-windows-gnu`), MinGW binutils (`dlltool`, `windres`) must be
on `PATH`, for example from [WinLibs](https://winlibs.com).

## Release

1. Bump `version` in `Cargo.toml` and commit.
2. Tag and push: `git tag v1.1.0 && git push origin v1.1.0`.

The [release workflow](.github/workflows/release.yml) tests, builds and publishes the exe.
Installed apps see the new version on their next start.

## License

[MIT](LICENSE) for this app. The models it downloads and stable-diffusion.cpp have their own licenses.
