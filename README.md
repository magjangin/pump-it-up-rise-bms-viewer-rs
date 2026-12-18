[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

# pump-it-up-rise-bms-viewer-rs

**PUMP IT UP RISE** 전용 BMS · 음원 · 커버 추출 뷰어입니다.
.NET + Avalonia로 만든 `pump-it-up-rise-bms-viewer`를 **Tauri v2 + Rust + React**로 옮긴 버전입니다.

## 주요 기능
- `PUMP IT UP RISE_Data\DataAssets`와 `StreamingAssets\aa\StandaloneWindows64\preview_assets_*` 폴더를 병렬로 스캔해 곡과 차트(`Single` / `HalfDouble` / `Double`, Lv.1~28)를 찾습니다.
- 암호화된 차트(`STEP`)와 음원(`AUDIO`)을 AES-256-CBC로 복호화합니다.
- NX20 차트를 읽어 탭과 홀드를 가립니다.
- 차트를 `#BMSEDITER_PROFILE pump_it_up_rise` 규격의 `.bms`로 되돌립니다.
- `preview_*.bundle`에서 커버 `Texture2D`를 PNG로 꺼냅니다.
- 모드 필터(`ALL` / `Single` / `HalfDouble` / `Double`), 난이도별 BMS 미리보기·저장, NX20 원문 보기를 지원합니다.
- 체크한 곡이나 현재 곡을 곡 폴더로 추출합니다. 모든 난이도 BMS, 복호화한 음원(`music.mp3` / `ogg` / `wav`, 원본 형식 그대로), `cover.png` 중 원하는 것을 고를 수 있습니다.

## BMS 변환 규격
- `#BMSEDITER_PROFILE pump_it_up_rise`
- 채널: 1P 5키 `16`, `11`, `12`, `13`, `14` / 2P 5키 `26`, `21`, `22`, `23`, `24`
- `#WAV01` tap, `#WAV02` hold_start, `#WAV03` hold_end
- BPM 변경은 `#BPM01`..`#BPMFF`
- 마디당 192틱으로 배치한 뒤 최대공약수로 줄입니다.

## 기술 스택
- Tauri 2 (`tauri-plugin-dialog`)
- Rust: `rayon`, `sha2`, `sha1`, `hmac`, `pbkdf2`, `aes`, `cbc`, `lz4_flex`, `lzma-rs`, `texture2ddecoder`, `png`
- React 19 + TypeScript + Vite

UnityFS 번들(LZ4/LZMA)은 외부 도구 없이 Rust 코드로 직접 읽습니다.

## 준비물
- Windows
- Node.js와 npm
- Rust 툴체인(`cargo`)과 Tauri v2 빌드 환경
- 게임 설치 폴더: 앱이 기본 경로를 먼저 찾아보고, 없으면 앱에서 직접 고르면 됩니다.

음원은 게임에 들어 있는 형식 그대로 저장하므로 FFmpeg가 필요 없습니다.

## 빌드 및 실행
```powershell
npm install
npx tauri dev                 # 개발 모드로 실행
npx tauri build --no-bundle   # Release 단일 실행 파일 만들기
```
실행 파일은 `src-tauri\target\release\pump-it-up-rise-bms-viewer-rs.exe`에 만들어집니다.

## 테스트
```powershell
cd src-tauri
cargo test --release -- --nocapture
```
게임 폴더를 찾지 못하면 실제 게임 폴더 테스트는 건너뜁니다.
