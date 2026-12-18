[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> This is a translation of the Korean README.

# pump-it-up-rise-bms-viewer-rs

A viewer for **PUMP IT UP RISE** that extracts BMS, audio and cover art.
It is a port of `pump-it-up-rise-bms-viewer` (built with .NET + Avalonia) to **Tauri v2 + Rust + React**.

## Features
- Scans the `PUMP IT UP RISE_Data\DataAssets` and `StreamingAssets\aa\StandaloneWindows64\preview_assets_*` folders in parallel to find songs and charts (`Single` / `HalfDouble` / `Double`, Lv.1~28).
- Decrypts the encrypted charts (`STEP`) and audio (`AUDIO`) with AES-256-CBC.
- Reads NX20 charts and distinguishes taps from holds.
- Converts charts back to `.bms` in the `#BMSEDITER_PROFILE pump_it_up_rise` format.
- Extracts cover `Texture2D` images as PNG from `preview_*.bundle`.
- Supports mode filters (`ALL` / `Single` / `HalfDouble` / `Double`), per-difficulty BMS preview and save, and viewing the original NX20 text.
- Extracts the checked songs or the current song into song folders. You can choose any of: BMS for all difficulties, decrypted audio (`music.mp3` / `ogg` / `wav`, kept in its original format) and `cover.png`.

## BMS Conversion Format
- `#BMSEDITER_PROFILE pump_it_up_rise`
- Channels: 1P 5 keys `16`, `11`, `12`, `13`, `14` / 2P 5 keys `26`, `21`, `22`, `23`, `24`
- `#WAV01` tap, `#WAV02` hold_start, `#WAV03` hold_end
- BPM changes use `#BPM01`..`#BPMFF`
- Notes are placed at 192 ticks per measure, then reduced by the greatest common divisor.

## Tech Stack
- Tauri 2 (`tauri-plugin-dialog`)
- Rust: `rayon`, `sha2`, `sha1`, `hmac`, `pbkdf2`, `aes`, `cbc`, `lz4_flex`, `lzma-rs`, `texture2ddecoder`, `png`
- React 19 + TypeScript + Vite

UnityFS bundles (LZ4/LZMA) are read directly in Rust code, with no external tools.

## Requirements
- Windows
- Node.js and npm
- Rust toolchain (`cargo`) and a Tauri v2 build environment
- Game installation folder: the app checks the default paths first; if it finds none, pick the folder in the app.

Audio is saved in the same format it has in the game, so FFmpeg is not needed.

## Build & Run
```powershell
npm install
npx tauri dev                 # Run in development mode
npx tauri build --no-bundle   # Build a single Release executable
```
The executable is created at `src-tauri\target\release\pump-it-up-rise-bms-viewer-rs.exe`.

## Tests
```powershell
cd src-tauri
cargo test --release -- --nocapture
```
If the game folder is not found, the tests against the real game folder are skipped.
