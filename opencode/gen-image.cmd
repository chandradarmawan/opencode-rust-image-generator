@echo off
rem Generate an image locally with the image model chosen in the "Image Models" app
rem (stable-diffusion.cpp, Vulkan). The app writes the model's arguments to %USERPROFILE%\sd-cpp\active.cmd.
rem Usage: gen-image.cmd "english prompt" [width] [height]   (default 1024x1024)
setlocal
set SD=%USERPROFILE%\sd-cpp
rem Output goes to the current folder (in OpenCode: the project folder).
set OUTDIR=%CD%
set W=%~2
set H=%~3
if "%W%"=="" set W=1024
if "%H%"=="" set H=1024
if "%~1"=="" (echo Usage: gen-image.cmd "prompt" [width] [height] & exit /b 1)
if not exist "%SD%\active.cmd" (echo No image model selected. Open the "Image Models" app and pick one. & exit /b 1)
call "%SD%\active.cmd"
if not exist "%OUTDIR%" mkdir "%OUTDIR%"
for /f %%t in ('powershell -NoProfile -Command "Get-Date -Format yyyyMMdd-HHmmss"') do set TS=%%t
set OUT=%OUTDIR%\img-%TS%.png

rem Only one image generation at a time (another one may come from the Image Models app).
:wait
tasklist /FI "IMAGENAME eq sd-cli.exe" /NH | find /I "sd-cli.exe" >nul && (echo Waiting for another image generation to finish... & ping -n 4 127.0.0.1 >nul & goto wait)

rem 16 GB VRAM can't hold the chat model and the image model together: unload Ollama models first.
rem They reload by themselves on the next chat message.
for /f "skip=1 tokens=1" %%m in ('ollama ps') do ollama stop %%m >nul 2>&1

echo Model: %MODEL_NAME%
"%SD%\bin\sd-cli.exe" %MODEL_ARGS% -p "%~1%PROMPT_SUFFIX%" -W %W% -H %H% -s -1 -o "%OUT%"
if errorlevel 1 (echo Image generation failed. & exit /b 1)
echo Saved: %OUT%
