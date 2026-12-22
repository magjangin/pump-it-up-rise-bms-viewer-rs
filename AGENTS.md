# pump-it-up-rise-bms-viewer-rs (`AGENTS.md`)

**PUMP IT UP RISE (Steam App ID `2756930`)** 전용 BMS · 음원 · 커버 추출 뷰어 (**Tauri v2 + Rust + React**).
기존 .NET/Avalonia 앱(`H:\source\repos\pump-it-up-rise-bms-viewer`)을 Rust 네이티브 백엔드와 React 다크 모드 UI로 100% 이식했다.

## 대상 경로 & 포맷
- **기본 탐색 경로:** `H:\pump it up hwa` 우선(없으면 `H:\steam\steamapps\common\PUMP IT UP RISE`, Steam Build `27467199`, LastUpdated `2026-12-18`, `AutoUpdateBehavior=0` 미고정)
- **스캔 구조:** `PUMP IT UP RISE_Data\DataAssets` 해시 집합을 1회 로드하고 `StreamingAssets\aa\StandaloneWindows64\preview_assets_*` 디렉터리를 `rayon`으로 병렬 스캔 (`Single` / `HalfDouble` / `Double` × Lv.1~28).
- **복호화 (`src-tauri/src/crypto.rs`):** `SHA256(prefix + key)` 대문자 HEX(`STEP`, `AUDIO`) 매핑 + `SecurityPlayerPrefs` 호환 PBKDF2-HMAC-SHA1(1000회, Salt `7154828076139744524i64.to_le_bytes()`) → AES-256-CBC / PKCS7 복호화.
- **NX20 파서 (`src-tauri/src/nx20_parser.rs`):** `"NX20"` 헤더, 메타, 블록/디비전, division 메타데이터(`nDivMeta`개 × 8바이트 `(key, val)` 쌍 건너뛰기·기록), RLE 빈 줄(`0x80`), 탭/홀드(`LongStart=4`, `LongMiddle=8`, `LongEnd=12`) 및 미종료 홀드 처리. 레인 수(1~64)·개수 음수/오버플로·비유한(`NaN`/`Infinity`) 값 검증 포함 (`row_sec`/`row_beat` 비유한 가드 포함).
- **BMS 역변환 (`src-tauri/src/bms_exporter.rs`):** `#BMSEDITER_PROFILE pump_it_up_rise`, 1P 5키(`16, 11, 12, 13, 14`), 2P 5키(`26, 21, 22, 23, 24`), `#WAV01` tap / `#WAV02` hold_start / `#WAV03` hold_end, `#BPM01`..`#BPMFF` 변속 + GCD 최소 분모 축약(192 ticks/measure); 첫 division `msStart` 기준 `#BMSEDITER_OFFSET`, 겹치거나 반올림되는 줄은 384/768로 세분화해 덮어쓰지 않음 — README "BMS 출력 규칙" 참고. `#TITLE` 개행·제어문자 치환, 비유한/0 이하 BPM 필터링, 스택 기반 충돌 체크(`[false; 768]`) 및 무할당 `EventGrid` 적용.
- **커버 디코딩 (`src-tauri/src/unity_bundle.rs`, `scanner.rs`):** `preview_assets_*` 안의 `preview*.bundle`(`previewvideo_` 제외) 중 최대 크기 번들 선택(일부 곡의 ~1KB 스텁 `preview_*.bundle` 대신 `preview1_*.bundle` 자동 폴백) → UnityFS(LZ4/LZMA, checked 오프셋·끝단 블록 정보 중첩 가드·TypeTree 깊이 128/0바이트 배열 가드) 번들에서 `Texture2D`(최대 16384×16384, `m_TextureFormat` 안전 변환, `image data` 제로카피 참조) 추출 → `texture2ddecoder`(BC1/BC3/BC7/ETC/ASTC 등, `try_reserve_exact` OOM 가드) 디코딩 → 인플레이스 상하 반전 PNG 인코딩.
- **음원 추출 (`scanner.rs`):** `AUDIO` 해시 복호화 후 매직 헤더(`OggS`→`ogg`, `RIFF`→`wav`, 기본 `mp3`) 판별. 음원/커버 추출 실패는 `Result`로 전달되어 추출 로그(오류/경고)와 `stderr`에 기록됨.
- **상태·UI 안전성 (`lib.rs`, `src/App.tsx`):** 뮤텍스 포이즈닝 복구, `open_folder` 디렉터리 검증, 추출 대상 `song_ids` 중복 제거, 스캔 요청 경합 차단(`scanReqIdRef`)·곡 전환 시 이전 차트명 경합 방지(`effectiveChartName`)·Enter 중복 스캔 차단·StrictMode 마운트 정리·복사 타이머 정리·`TextEncoder` 재사용 및 UTF-8 바이트 수 표시·NX20 원문 탭 로딩/오류 표시.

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

# Steam 전체 곡/차트/음원/커버 전수 검증 (ignored 테스트)
cargo test --release test_steam_full_sweep_charts_and_assets -- --ignored --nocapture

# 정적 점검
cargo clippy --all-targets

# Release 단일 .exe 패키징
Set-Location "H:\source\repos\pump-it-up-rise-bms-viewer-rs"
npx tauri build --no-bundle
```

## 실측 검증 결과
- **`H:\pump it up hwa`:** 총 **450곡**, 총 **3,217개 차트** (워밍 캐시 기준 **45~51 ms**, 콜드 기준 5,454 ms)
- **`H:\steam\steamapps\common\PUMP IT UP RISE` 전수 검증 (2026-12-20):**
  - 총 **598곡**, **3,533개 차트** 스캔 **49~54 ms**
  - NX20 `nDivMeta` 수정 전: 병합 차트 **30개 (17,803건)**, 싱크 경고 862건, 커버 **573/598** (25개 스텁 실패)
  - 수정 후: 파싱 **3,533/3,533 성공 (실패 0)**, 병합 차트 **0개 (0건)**, 싱크 경고 860건, BPM 초과 0, 비유효 BPM 0, 11레인+ 0, 음원 **598/598 성공**, 커버 **598/598 성공**
- **샘플 검증 (`10001`, 8개 차트):** 첫 차트 `Single_8` (5키, BPM 155.00, 노트 445 [탭 432, 롱 13]) — BMS **4,956 bytes**, 오디오 `mp3` **2,862,144 bytes**, 커버 PNG **2,106,959 bytes** (49 ms)
- **단일 실행 파일:** `H:\source\repos\pump-it-up-rise-bms-viewer-rs\src-tauri\target\release\pump-it-up-rise-bms-viewer-rs.exe` (**10.10 MB / 10,595,840 bytes**)

## NX20 시간 규칙과 노트 종류 (2026-12-22 확인)

게임 ISIL(`PUMP IT UP RISE-unity-il2cpp/isil_dump`의 `StepLoader.Load`·`CalcStepTotal`, 빌드 27467199)과 전 채보 3,217개로 확인했다.

- 노트 시각 = 블록 `msStart`(절대 시각) + 줄 번호 × 60000 / (`split` × BPM). `beatPerLine`은 화면 스크롤 값이라 시간에 쓰면 안 된다(0인 블록이 있다). 이음새 143,694곳 중 143,553곳이 이 규칙과 맞는다.
- `bmFlags`의 2(`bSkip`) 블록은 시간이 흐르지 않는다. 모든 줄이 `msStart`이다.
- 노트 속성: 종류 3 = 일반, 1 = 아이템, 2 = 특수. `0x40`(`bNeedCheck`)이 없으면 판정하지 않는 장식이라 내보내지 않는다. 홀드는 시작·몸통·끝 중 하나라도 판정하면 남긴다.
- division이 여러 개면 게임이 기본으로 고르는 첫 번째만 쓴다(이어 붙이면 같은 노트가 겹친다).
- 블록 사이 쉬는 시간·겹침은 `src-tauri/src/step_timeline.rs`가 빈 박자와 BPM 보정으로 옮긴다. 블록 시작이 1/768마디 격자에서 벗어나면 BPM 변경이 밀려 뒤 노트가 전부 어긋나므로, 시작 위치는 항상 격자에 맞춘다.
- 마지막 노트 뒤 블록은 버린다. 곡이 끝나고 수천 초 뒤에 장식만 넣어 둔 채보가 있어 마디 번호가 999를 넘는다.
- **고치기 전에 뽑은 BMS는 다시 뽑아야 한다.** 게임 시각과 4ms 넘게 어긋난 채보가 772개에서 12개로(450곡판), Steam 598곡판 3,533개에서는 16개로 줄었다(Rust판 싱크 경고 860건 → 0건). 남은 것은 아주 느린 구간의 격자 반올림(한 칸)이다.
- .NET판 `Parsers/StepTimeline.cs`와 같은 계산이다. 한쪽을 고치면 다른 쪽도 고치고 `timing_*` 시험과 .NET의 `Nx20TimingTests.cs`을 함께 맞춘다. 전 채보를 뽑아 비교하면 23개만 다르고, 모두 칸 반올림 방식 차이다(10119번 한 곳 18ms, 나머지 3.3ms 이내).
