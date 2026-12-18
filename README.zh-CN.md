[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> 本文是韩文 README 的翻译。

# pump-it-up-rise-bms-viewer-rs

**PUMP IT UP RISE** 专用的 BMS · 音频 · 封面图提取查看器。
本项目是将基于 .NET + Avalonia 开发的 `pump-it-up-rise-bms-viewer` 移植到 **Tauri v2 + Rust + React** 的版本。

## 主要功能
- 并行扫描 `PUMP IT UP RISE_Data\DataAssets` 和 `StreamingAssets\aa\StandaloneWindows64\preview_assets_*` 文件夹，查找曲目和谱面（`Single` / `HalfDouble` / `Double`，Lv.1~28）。
- 使用 AES-256-CBC 解密加密的谱面（`STEP`）和音频（`AUDIO`）。
- 读取 NX20 谱面，区分点击与长按。
- 将谱面还原为 `#BMSEDITER_PROFILE pump_it_up_rise` 规格的 `.bms`。
- 从 `preview_*.bundle` 中将封面 `Texture2D` 提取为 PNG。
- 支持模式筛选（`ALL` / `Single` / `HalfDouble` / `Double`）、按难度预览·保存 BMS，以及查看 NX20 原文。
- 将勾选的曲目或当前曲目导出到曲目文件夹。可从全部难度的 BMS、解密后的音频（`music.mp3` / `ogg` / `wav`，保持原始格式）、`cover.png` 中任选所需内容。

## BMS 转换规格
- `#BMSEDITER_PROFILE pump_it_up_rise`
- 通道：1P 5 键 `16`、`11`、`12`、`13`、`14` / 2P 5 键 `26`、`21`、`22`、`23`、`24`
- `#WAV01` tap，`#WAV02` hold_start，`#WAV03` hold_end
- BPM 变化使用 `#BPM01`..`#BPMFF`
- 按每小节 192 tick 排布后，再用最大公约数化简。

## 技术栈
- Tauri 2（`tauri-plugin-dialog`）
- Rust：`rayon`、`sha2`、`sha1`、`hmac`、`pbkdf2`、`aes`、`cbc`、`lz4_flex`、`lzma-rs`、`texture2ddecoder`、`png`
- React 19 + TypeScript + Vite

UnityFS 资源包（LZ4/LZMA）由 Rust 代码直接读取，无需外部工具。

## 环境要求
- Windows
- Node.js 和 npm
- Rust 工具链（`cargo`）和 Tauri v2 构建环境
- 游戏安装目录：应用会先查找默认路径，找不到时在应用中手动选择即可。

音频按游戏内原有的格式直接保存，因此不需要 FFmpeg。

## 构建与运行
```powershell
npm install
npx tauri dev                 # 以开发模式运行
npx tauri build --no-bundle   # 生成 Release 单文件可执行程序
```
可执行文件会生成在 `src-tauri\target\release\pump-it-up-rise-bms-viewer-rs.exe`。

## 测试
```powershell
cd src-tauri
cargo test --release -- --nocapture
```
如果找不到游戏文件夹，将跳过针对实际游戏文件夹的测试。
