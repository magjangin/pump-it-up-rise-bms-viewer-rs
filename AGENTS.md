# pump-it-up-rise-bms-viewer-rs (`AGENTS.md`)

**PUMP IT UP RISE (Steam App ID `2756930`)** 전용 BMS · 음원 · 커버 추출 뷰어 (**Tauri v2 + Rust + React**).
기존 .NET/Avalonia 앱(`H:\source\repos\pump-it-up-rise-bms-viewer`)을 Rust 네이티브 백엔드와 React 다크 모드 UI로 100% 이식했다.

## 대상 경로 & 포맷
- **기본 탐색 경로:** `H:\pump it up hwa` 우선(없으면 `H:\steam\steamapps\common\PUMP IT UP RISE`)
- **스캔 구조:** `PUMP IT UP RISE_Data\DataAssets` 해시 집합을 1회 로드하고 `StreamingAssets\aa\StandaloneWindows64\preview_assets_*` 디렉터리를 `rayon`으로 병렬 스캔 (`Single` / `HalfDouble` / `Double` × Lv.1~28).
- **복호화 (`src-tauri/src/crypto.rs`):** `SHA256(prefix + key)` 대문자 HEX(`STEP`, `AUDIO`) 매핑 + `SecurityPlayerPrefs` 호환 PBKDF2-HMAC-SHA1(1000회, Salt `7154828076139744524i64.to_le_bytes()`) → AES-256-CBC / PKCS7 복호화.
- **NX20 파서 (`src-tauri/src/nx20_parser.rs`):** `"NX20"` 헤더, 메타, 블록/디비전, RLE 빈 줄(`0x80`), 탭/홀드(`LongStart=4`, `LongMiddle=8`, `LongEnd=12`) 및 미종료 홀드 처리.
- **BMS 역변환 (`src-tauri/src/bms_exporter.rs`):** `#BMSEDITER_PROFILE pump_it_up_rise`, 1P 5키(`16, 11, 12, 13, 14`), 2P 5키(`26, 21, 22, 23, 24`), `#WAV01` tap / `#WAV02` hold_start / `#WAV03` hold_end, `#BPM01`..`#BPMFF` 변속 + GCD 최소 분모 축약(192 ticks/measure); 첫 division `msStart` 기준 `#BMSEDITER_OFFSET`, 겹치거나 반올림되는 줄은 384/768로 세분화해 덮어쓰지 않음 — README "BMS 출력 규칙" 참고.
- **커버 디코딩 (`src-tauri/src/unity_bundle.rs`, `scanner.rs`):** `preview_*.bundle`(`previewvideo_` 제외) UnityFS(LZ4/LZMA) 번들에서 `Texture2D` 추출 → `texture2ddecoder`(BC1/BC3/BC7/ETC/ASTC 등) 디코딩 → 상하 반전 PNG 인코딩.
- **음원 추출 (`scanner.rs`):** `AUDIO` 해시 복호화 후 매직 헤더(`OggS`→`ogg`, `RIFF`→`wav`, 기본 `mp3`) 판별.

## 프로젝트 설정
- **Vite Dev Port:** `1426`
- **Tauri Identifier:** `com.hwayoungwang.pump-it-up-rise-bms-viewer-rs`
- **Product Name:** `PIU Rise BMS Viewer RS`

## 빌드 · 테스트 · 패키징 명령
```powershell
# 프론트엔드 의존성 설치 및 빌드
Set-Location "H:\source\repos\pump-it-up-rise-bms-viewer-rs"
npm install
npm run build

# Rust 단위 테스트 + 실제 게임 폴더 실측 벤치마크 (경고 0개)
Set-Location "H:\source\repos\pump-it-up-rise-bms-viewer-rs\src-tauri"
cargo test --release -- --nocapture

# Release 단일 .exe 패키징
Set-Location "H:\source\repos\pump-it-up-rise-bms-viewer-rs"
npx tauri build --no-bundle
```

## 실측 검증 결과 (`H:\pump it up hwa`)
- **스캔 결과:** 총 **450곡**, 총 **3,217개 차트** (워밍 캐시 기준 **45 ms**, 콜드 기준 5,454 ms)
- **샘플 검증 (`10001`, 8개 차트):** 첫 차트 `Single_8` (5키, BPM 155.00, 노트 445 [탭 432, 롱 13]) — BMS **4,934 bytes**, 오디오 `mp3` **2,862,144 bytes**, 커버 PNG **2,106,959 bytes** (28 ms)
- **단일 실행 파일:** `H:\source\repos\pump-it-up-rise-bms-viewer-rs\src-tauri\target\release\pump-it-up-rise-bms-viewer-rs.exe` (**10.10 MB / 10,595,840 bytes**)
