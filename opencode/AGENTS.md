# Image generation

When the user asks to create/generate an image, run in the shell from the project folder:

    gen-image.cmd "<detailed English prompt>" [width] [height]

- The image is saved in the current folder (the project) as `img-<timestamp>.png`; the command prints `Saved: <path>`.
- Then open that file with the read tool so the user sees a preview, and reply briefly: the path plus one short sentence.
- The image model is the one the user picked in the "Image Models" app; the command prints `Model: <name>`. If it is Animagine XL (anime), write the prompt as comma-separated anime tags (e.g. `1girl, solo, long hair, ...`).
- Default size 1024x1024; width/height must be multiples of 64 (e.g. 768x1344 portrait, 1344x768 landscape).
- Translate the user's request to a detailed English prompt. Do not put double quotes inside the prompt.
- Always use `gen-image.cmd`. Never call `sd-cli.exe` directly and never touch files in `~/sd-cpp/models` — the model files are verified and work. If generation fails, show the user the error output instead of guessing.
