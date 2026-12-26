[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> This is a translation of the Korean README.

# pump-it-up-rise-bms-viewer-rs

A viewer for **PUMP IT UP RISE** that extracts BMS, audio and cover art.
It is a port of `pump-it-up-rise-bms-viewer` (built with .NET + Avalonia) to **Tauri v2 + Rust + React**.

## Features
- Song list: jackets on the left like the in-game list, with song title, artist and levels; search by title, artist or ID
- Scans the `PUMP IT UP RISE_Data\DataAssets` and `StreamingAssets\aa\StandaloneWindows64\preview_assets_*` folders in parallel to find songs and charts (`Single` / `HalfDouble` / `Double`, Lv.1~28).
- Decrypts the encrypted charts (`STEP`) and audio (`AUDIO`) with AES-256-CBC.
- Reads NX20 charts and distinguishes taps from holds (including skipping 8-byte `(key, val)` division metadata pairs counted by `nDivMeta`, plus lane/count/non-finite value validation).
- Converts charts back to `.bms` in the `#BMSEDITER_PROFILE pump_it_up_rise` format.
- Extracts cover `Texture2D` images as PNG from the largest non-`previewvideo_` `preview*.bundle` (automatically falling back to `preview1_*.bundle` when `preview_*.bundle` is a stub).
- Supports mode filters (`ALL` / `Single` / `HalfDouble` / `Double`), per-difficulty BMS preview and save, and viewing the original NX20 text.
- Extracts the checked songs or the current song into song folders. You can choose any of: BMS for all difficulties, decrypted audio (`music.mp3` / `ogg` / `wav`, kept in its original format) and `cover.png`.

## BMS Conversion Format
- `#BMSEDITER_PROFILE pump_it_up_rise`
- Channels: 1P 5 keys `16`, `11`, `12`, `13`, `14` / 2P 5 keys `26`, `21`, `22`, `23`, `24`
- `#WAV01` tap, `#WAV02` hold_start, `#WAV03` hold_end
- BPM changes use `#BPM01`..`#BPMFF`
- Notes are placed at 768 ticks per measure, then reduced by the greatest common divisor.

## BMS Output Rules
- **Offset:** The first division's `msStart` (the time the parser uses as measure 0) is taken as the audio time where measure 0 starts (same as the parser's time model). Calling that time `T0` seconds, `#BMSEDITER_OFFSET <-T0×1000>` (ms, up to 4 decimals, omitted when 0) is written right below `#BMSEDITER_PROFILE`. The editor treats chart time = audio time + ms/1000, so chart time − audio time is the same for every note. If notes come before measure 0, whole lead-in measures are added and folded into the offset.
- **Collisions:** events that land on the same channel and slot are never overwritten. If they collide (simultaneous notes, hold end = next hold start), the hold end marker stays in place and the other event moves to a free slot 1/768 measure away. Only when no slot is free are events merged, and the count is shown as a warning.
- **Sync check:** for each note, the chart time from the BPM model is compared with the audio time from the NX20 `msStart`; if any note is off by more than 5 ms (e.g. a stop or delay between divisions), the count and the largest difference are shown as a warning.
- **BPM table:** values equal to 1e-6 are merged and written as `#BPM01`..`#BPMFF` (255 entries). Changes that do not fit are counted in a warning.
- **Warnings and errors:** conversion warnings (and cover extraction failures) appear in the yellow box on the BMS tab and in the export log; charts or audio that failed to load appear in a red box and the status bar with the reason.
- **Headers and file names:** newlines and control characters in BMS `#TITLE` become spaces. In file names, forbidden characters (`<>:"/\|?*`) and control characters become `_`, names are cut to 120 characters and trailing spaces/dots are removed. `CON`, `PRN`, `AUX`, `NUL`, `CONIN$`, `CONOUT$`, `COM1`–`COM9` and `LPT1`–`LPT9` (including superscript `¹²³`, any case, with or without extension) get a `_`, and duplicate names within one export get a number. Files are written to a same-directory temp file and atomically renamed, cleaning up the temp file on failure.

## Known Limitations
- Rests and overlaps between blocks are written as empty beats and BPM changes, so notes keep their in-game time. Notes sit on 1/768-measure slots, so in very slow sections they can be off by one slot.
- Decoration notes that the game does not judge, and item/special cells, are not written to the BMS. The raw preview ends with how many were left out.
- Notes on lanes beyond the 10th (lanes without a BMS channel) are not written; only their count is shown as a warning.
- Events moved by 1/768 measure differ from their true position by up to about 1/768 measure (about 2.6 ms at 120 BPM).
- If there are more than 255 distinct BPM values, the extra changes are not written; only a warning is shown.
- Sync has not yet been verified against the actual game audio.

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
cargo test --release test_steam_full_sweep_charts_and_assets -- --ignored --nocapture
```
If the game folder is not found, the tests against the real game folder are skipped.
