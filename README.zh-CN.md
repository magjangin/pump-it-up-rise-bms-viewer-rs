[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> 本文是韩文 README 的翻译。

# pump-it-up-rise-bms-viewer-rs

**PUMP IT UP RISE** 专用的 BMS · 音频 · 封面图提取查看器。
本项目是将基于 .NET + Avalonia 开发的 `pump-it-up-rise-bms-viewer` 移植到 **Tauri v2 + Rust + React** 的版本。

## 主要功能
- 曲目列表：像游戏里一样在最左侧显示封面，并列出曲名、艺术家和难度；可按曲名、艺术家或 ID 搜索。
- 并行扫描 `PUMP IT UP RISE_Data\DataAssets` 和 `StreamingAssets\aa\StandaloneWindows64\preview_assets_*` 文件夹，查找曲目和谱面（`Single` / `HalfDouble` / `Double`，Lv.1~28）。
- 使用 AES-256-CBC 解密加密的谱面（`STEP`）和音频（`AUDIO`）。
- 读取 NX20 谱面，区分点击与长按（支持跳过 `nDivMeta` 个 8 字节 `(key, val)` division 元数据对，以及通道数/数量/非有限值校验）。
- 将谱面还原为 `#BMSEDITER_PROFILE pump_it_up_rise` 规格的 `.bms`。
- 从 `preview*.bundle`（排除 `previewvideo_`，选取最大文件以避开占位 stub）中将封面 `Texture2D` 提取为 PNG。
- 支持模式筛选（`ALL` / `Single` / `HalfDouble` / `Double`）、按难度预览·保存 BMS，以及查看 NX20 原文。
- 将勾选的曲目或当前曲目导出到曲目文件夹。可从全部难度的 BMS、解密后的音频（`music.mp3` / `ogg` / `wav`，保持原始格式）、`cover.png` 中任选所需内容。

## BMS 转换规格
- `#BMSEDITER_PROFILE pump_it_up_rise`
- 通道：1P 5 键 `16`、`11`、`12`、`13`、`14` / 2P 5 键 `26`、`21`、`22`、`23`、`24`
- `#WAV01` tap，`#WAV02` hold_start，`#WAV03` hold_end
- BPM 变化使用 `#BPM01`..`#BPMFF`
- 按每小节 768 tick 排布后，再用最大公约数化简。

## BMS 输出规则
- **偏移：** 将第一个 division 的 `msStart`（解析器作为第 0 小节的时刻）视为第 0 小节开始的音频时刻（与解析器的时间模型一致）。 设该时刻为 `T0` 秒，则在 `#BMSEDITER_PROFILE` 下一行写入 `#BMSEDITER_OFFSET <-T0×1000>`（毫秒，最多 4 位小数，为 0 时省略）。编辑器按 谱面时间 = 音频时间 + ms/1000 处理，因此每个音符的 谱面时间 − 音频时间 都相同。若有音符早于第 0 小节，会补整数小节的前导并计入偏移。
- **重叠处理：** 同一通道同一位置的事件不会被覆盖。若发生重叠（同时音符、长按结尾 = 下一长按开头），长按结尾标记保持原位，把另一事件移到相邻 1/768 小节的空位。只有找不到空位时才合并，并以警告显示数量。
- **同步检查：** 对每个音符比较由 BPM 模型算出的谱面时间与基于 NX20 `msStart` 的音频时间；若有音符偏差超过 5 ms（如 division 之间的停顿或延迟），以警告显示数量和最大偏差。
- **BPM 表：** 按 1e-6 精度合并相同值，最多写入 `#BPM01`..`#BPMFF`（255 个）。放不下的变速会以警告显示数量。
- **警告与错误：** 转换警告（及封面提取失败原因）显示在 BMS 标签页的黄色框和导出日志中；读取失败的谱面或音频会连同原因显示在红色框和状态栏中。
- **头部与文件名：** BMS `#TITLE` 中的换行和控制字符替换为空格。文件名中的禁用字符（`<>:"/\|?*`）和控制字符替换为 `_`，截断到 120 个字符后去掉末尾空格和句点。`CON`、`PRN`、`AUX`、`NUL`、`CONIN$`、`CONOUT$`、`COM1`–`COM9`、`LPT1`–`LPT9`（含上标 `¹²³`，不区分大小写，带不带扩展名均算）会加 `_`，同一次导出内重名的文件会加编号。文件保存会先写入同目录临时文件再原子替换，失败时清理临时文件以防损坏原文件。

## 已知限制
- 块之间的空白与重叠会转换为空拍和 BPM 变化，因此音符保持游戏内时间。但音符放在 1/768 小节的格子上，在很慢的段落可能偏差一格。
- 游戏不判定的装饰音符以及道具/特殊格不会写入 BMS，去掉的数量显示在原文预览末尾。
- 第 10 条以后的轨道（没有 BMS 通道的轨道）上的音符不会输出，只以警告显示数量。
- 被移动 1/768 小节的事件与原位置最多相差约 1/768 小节（120 BPM 时约 2.6 ms）。
- BPM 种类超过 255 个时，超出的变速不会输出，只显示警告。
- 尚未用实际游戏音频验证同步。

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
cargo test --release test_steam_full_sweep_charts_and_assets -- --ignored --nocapture
```
如果找不到游戏文件夹，将跳过针对实际游戏文件夹的测试。
