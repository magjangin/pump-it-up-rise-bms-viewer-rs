[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

# pump-it-up-rise-bms-viewer-rs

**PUMP IT UP RISE** 전용 BMS · 음원 · 커버 추출 뷰어입니다.
.NET + Avalonia로 만든 `pump-it-up-rise-bms-viewer`를 **Tauri v2 + Rust + React**로 옮긴 버전입니다.

## 주요 기능
- 곡 목록: 게임 화면처럼 맨 왼쪽에 자켓이 보이고 곡 제목·아티스트·난이도로 보여 주며, 제목·아티스트·ID로 검색됩니다.
- `PUMP IT UP RISE_Data\DataAssets`와 `StreamingAssets\aa\StandaloneWindows64\preview_assets_*` 폴더를 병렬로 스캔해 곡과 차트(`Single` / `HalfDouble` / `Double`, Lv.1~28)를 찾습니다.
- 암호화된 차트(`STEP`)와 음원(`AUDIO`)을 AES-256-CBC로 복호화합니다.
- NX20 차트를 읽어 탭과 홀드를 가립니다(division 메타데이터 `nDivMeta` 8바이트 `(key, val)` 쌍 건너뛰기, 레인·개수·비유한 값 검증 포함).
- 차트를 `#BMSEDITER_PROFILE pump_it_up_rise` 규격의 `.bms`로 되돌립니다.
- `preview*.bundle`(`previewvideo_` 제외, 스텁 번들 회피를 위해 최대 크기 선택)에서 커버 `Texture2D`를 PNG로 꺼냅니다.
- 모드 필터(`ALL` / `Single` / `HalfDouble` / `Double`), 난이도별 BMS 미리보기·저장, NX20 원문 보기를 지원합니다.
- 체크한 곡이나 현재 곡을 곡 폴더로 추출합니다. 모든 난이도 BMS, 복호화한 음원(`music.mp3` / `ogg` / `wav`, 원본 형식 그대로), `cover.png` 중 원하는 것을 고를 수 있습니다.

## BMS 변환 규격
- `#BMSEDITER_PROFILE pump_it_up_rise`
- 채널: 1P 5키 `16`, `11`, `12`, `13`, `14` / 2P 5키 `26`, `21`, `22`, `23`, `24`
- `#WAV01` tap, `#WAV02` hold_start, `#WAV03` hold_end
- BPM 변경은 `#BPM01`..`#BPMFF`
- 마디당 768틱으로 배치한 뒤 최대공약수로 줄입니다.

## BMS 출력 규칙
- **오프셋:** 첫 division의 `msStart`(파서가 마디 0으로 쓰는 시각)를 마디 0이 시작하는 음원 시각으로 봅니다(파서 시간 모델과 동일). 이 시각을 `T0`초라 하면 `#BMSEDITER_PROFILE` 바로 아래에 `#BMSEDITER_OFFSET <-T0×1000>`(ms, 최대 소수 4자리, 0이면 생략)을 씁니다. 에디터 기준으로 차트 시간 = 음원 시간 + ms/1000이므로 모든 노트에서 차트 시간 − 음원 시간이 같은 값이 됩니다. 마디 0보다 앞선 노트가 있으면 정수 마디만큼 리드인을 붙이고 오프셋에 반영합니다.
- **겹침 처리:** 같은 채널·같은 칸에 이벤트가 겹쳐도 덮어쓰지 않습니다. 겹치면(동시 노트, 홀드 끝 = 다음 홀드 시작) 홀드 끝 마커는 제자리에 두고 다른 이벤트를 1/768 마디 옆 빈 칸으로 옮깁니다. 그래도 자리가 없을 때만 합치고 개수를 경고로 알립니다.
- **싱크 진단:** 노트마다 BPM 모델로 계산한 차트 시간과 NX20 `msStart` 기준 음원 시간을 비교해, 5 ms 넘게 어긋나는 노트가 있으면(division 사이 정지·지연 등) 개수와 최대 차이를 경고로 알립니다.
- **BPM 테이블:** 1e-6 단위로 같은 값을 묶어 `#BPM01`..`#BPMFF`(255개)까지 씁니다. 넘치는 변경은 출력하지 못한 개수를 경고로 알립니다.
- **경고·오류 표시:** 변환 경고(및 커버 추출 실패 사유)는 BMS 탭의 노란 상자와 추출 로그에, 읽지 못한 차트·음원 실패는 빨간 상자와 상태 표시줄에 사유와 함께 나타납니다.
- **헤더·파일 이름:** BMS `#TITLE`의 개행·제어 문자는 공백으로 바꿉니다. 파일 이름의 금지 문자(`<>:"/\|?*`)와 제어 문자는 `_`로 바꾸고, 120자로 자른 뒤 끝의 공백·마침표를 지웁니다. `CON`·`PRN`·`AUX`·`NUL`·`CONIN$`·`CONOUT$`·`COM1`–`COM9`·`LPT1`–`LPT9`(위첨자 `¹²³` 포함, 대소문자·확장자 무관)에는 `_`를 붙이고, 한 번의 추출 안에서 겹치는 이름에는 번호를 붙입니다. 파일 저장은 같은 폴더의 임시 파일에 쓴 뒤 교체해 실패 시 원본 손상과 임시 파일 잔류를 막습니다.

## 알려진 한계
- 블록 사이의 쉬는 시간·겹침은 빈 박자와 BPM 변경으로 옮기므로 게임 시각이 유지됩니다. 다만 노트는 1/768마디 칸에 놓이므로 아주 느린 구간에서는 한 칸만큼 어긋날 수 있습니다.
- 게임이 판정하지 않는 장식 노트와 아이템·특수 칸은 BMS에 넣지 않습니다. 뺀 개수는 원본 미리보기 끝에 적습니다.
- 11번째 이후 레인(BMS 채널이 없는 레인)의 노트는 출력되지 않고 경고로 개수만 알립니다.
- 1/768 마디 옆으로 옮긴 이벤트는 원래 위치와 최대 약 1/768 마디(120 BPM에서 약 2.6 ms) 차이가 납니다.
- BPM 종류가 255개를 넘으면 초과분 변경은 출력되지 않고 경고만 표시됩니다.
- 실제 게임 음원과 맞춰 본 싱크 검증은 아직 없습니다.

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
cargo test --release test_steam_full_sweep_charts_and_assets -- --ignored --nocapture
```
게임 폴더를 찾지 못하면 실제 게임 폴더 테스트는 건너뜁니다.
