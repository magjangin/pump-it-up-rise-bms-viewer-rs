[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> この文書は韓国語 README の翻訳です。

# pump-it-up-rise-bms-viewer-rs

**PUMP IT UP RISE** 専用の BMS・音源・カバーアート抽出ビューアです。
.NET + Avalonia で作られた `pump-it-up-rise-bms-viewer` を **Tauri v2 + Rust + React** に移植したバージョンです。

## 主な機能
- `PUMP IT UP RISE_Data\DataAssets` と `StreamingAssets\aa\StandaloneWindows64\preview_assets_*` フォルダを並列でスキャンし、楽曲と譜面（`Single` / `HalfDouble` / `Double`、Lv.1~28）を探します。
- 暗号化された譜面（`STEP`）と音源（`AUDIO`）を AES-256-CBC で復号します。
- NX20 譜面を読み込み、タップとホールドを判別します。
- 譜面を `#BMSEDITER_PROFILE pump_it_up_rise` 仕様の `.bms` に戻します。
- `preview_*.bundle` からカバーアートの `Texture2D` を PNG として取り出します。
- モードフィルター（`ALL` / `Single` / `HalfDouble` / `Double`）、難易度別の BMS プレビュー・保存、NX20 原文の表示に対応しています。
- チェックした楽曲または現在の楽曲を楽曲フォルダに抽出します。全難易度の BMS、復号した音源（`music.mp3` / `ogg` / `wav`、元の形式のまま）、`cover.png` のうち、必要なものを選べます。

## BMS 変換仕様
- `#BMSEDITER_PROFILE pump_it_up_rise`
- チャンネル: 1P 5 キー `16`、`11`、`12`、`13`、`14` / 2P 5 キー `26`、`21`、`22`、`23`、`24`
- `#WAV01` tap、`#WAV02` hold_start、`#WAV03` hold_end
- BPM 変化は `#BPM01`..`#BPMFF`
- 1 小節あたり 192 ティックで配置したあと、最大公約数で約分します。

## 技術スタック
- Tauri 2（`tauri-plugin-dialog`）
- Rust: `rayon`, `sha2`, `sha1`, `hmac`, `pbkdf2`, `aes`, `cbc`, `lz4_flex`, `lzma-rs`, `texture2ddecoder`, `png`
- React 19 + TypeScript + Vite

UnityFS バンドル（LZ4/LZMA）は外部ツールを使わず、Rust のコードで直接読み込みます。

## 必要環境
- Windows
- Node.js と npm
- Rust ツールチェーン（`cargo`）と Tauri v2 のビルド環境
- ゲームのインストールフォルダ: アプリが既定のパスを先に探します。見つからない場合は、アプリ上で直接選択してください。

音源はゲームに含まれている形式のまま保存するため、FFmpeg は不要です。

## ビルドと実行
```powershell
npm install
npx tauri dev                 # 開発モードで実行
npx tauri build --no-bundle   # Release の単一実行ファイルを作成
```
実行ファイルは `src-tauri\target\release\pump-it-up-rise-bms-viewer-rs.exe` に作成されます。

## テスト
```powershell
cd src-tauri
cargo test --release -- --nocapture
```
ゲームフォルダが見つからない場合、実際のゲームフォルダを使うテストはスキップされます。
