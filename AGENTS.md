# pump-it-up-rise-bms-viewer-rs (`AGENTS.md`)

**PUMP IT UP RISE (Steam App ID `2756930`)** 전용 BMS · 음원 · 커버 추출 뷰어 (**Tauri v2 + Rust + React**).
기존 .NET/Avalonia 앱(`H:\source\repos\pump-it-up-rise-bms-viewer`)을 Rust 네이티브 백엔드와 React 다크 모드 UI로 100% 이식했다.

## 대상 경로 & 포맷
- **기본 탐색 경로:** `H:\pump it up hwa` 우선(없으면 `H:\steam\steamapps\common\PUMP IT UP RISE`, Steam Build `27638235`, LastUpdated `2026-12-24`, `AutoUpdateBehavior=0` 미고정)
- **스캔 구조:** `PUMP IT UP RISE_Data\DataAssets` 해시 집합을 1회 로드하고 `StreamingAssets\aa\StandaloneWindows64\preview_assets_*` 디렉터리를 `rayon`으로 병렬 스캔 (`Single` / `HalfDouble` / `Double` × Lv.1~28).
- **복호화 (`src-tauri/src/crypto.rs`):** `SHA256(prefix + key)` 대문자 HEX(`STEP`, `AUDIO`) 매핑 + `SecurityPlayerPrefs` 호환 PBKDF2-HMAC-SHA1(1000회, Salt `7154828076139744524i64.to_le_bytes()`) → AES-256-CBC / PKCS7 복호화.
- **NX20 파서 (`src-tauri/src/nx20_parser.rs`):** `"NX20"` 헤더, 메타, 블록/디비전, division 메타데이터(`nDivMeta`개 × 8바이트 `(key, val)` 쌍 건너뛰기·기록), RLE 빈 줄(`0x80`), 탭/홀드(`LongStart=4`, `LongMiddle=8`, `LongEnd=12`) 및 미종료 홀드 처리. 레인 수(1~64)·개수 음수/오버플로·비유한(`NaN`/`Infinity`) 값 검증 포함 (`row_sec`/`row_beat` 비유한 가드 포함).
- **BMS 역변환 (`src-tauri/src/bms_exporter.rs`):** `#BMSEDITER_PROFILE pump_it_up_rise`, 1P 5키(`16, 11, 12, 13, 14`), 2P 5키(`26, 21, 22, 23, 24`), `#WAV01` tap / `#WAV02` hold_start / `#WAV03` hold_end, `#BPM01`..`#BPMFF` 변속 + GCD 최소 분모 축약(768 ticks/measure); 첫 division `msStart` 기준 `#BMSEDITER_OFFSET`, 한 마디 768분할에 놓고 겹치면 이웃 칸으로 옮겨 덮어쓰지 않음 — README "BMS 출력 규칙" 참고. `#TITLE` 개행·제어문자 치환, 비유한/0 이하 BPM 필터링, 스택 기반 충돌 체크(`[false; 768]`) 및 무할당 `EventGrid` 적용.
- **커버 디코딩 (`src-tauri/src/unity_bundle.rs`, `scanner.rs`):** `preview_assets_*` 안의 `preview*.bundle`(`previewvideo_` 제외) 중 최대 크기 번들 선택(일부 곡의 ~1KB 스텁 `preview_*.bundle` 대신 `preview1_*.bundle` 자동 폴백) → UnityFS(LZ4/LZMA, checked 오프셋·끝단 블록 정보 중첩 가드·예약 전 블록 크기/총량 검증·TypeTree 깊이 128/0바이트 배열 가드) 번들에서 `Texture2D`(최대 16384×16384, `m_TextureFormat` 안전 변환, `image data` 제로카피 참조) 추출 → `texture2ddecoder`(BC1/BC3/BC7/ETC/ASTC 등, `try_reserve_exact` OOM 가드) 디코딩 → 인플레이스 상하 반전 PNG 인코딩.
- **음원·파일 저장 (`scanner.rs`, `lib.rs`):** `AUDIO` 해시 복호화 후 매직 헤더(`OggS`→`ogg`, `RIFF`→`wav`, 기본 `mp3`) 판별. 음원/커버 추출 실패는 `Result`로 전달되어 추출 로그(오류/경고)와 `stderr`에 기록됨. BMS·음원·커버 저장은 모두 동일 디렉터리 고유 임시 파일 쓰기·`flush`·`rename` 원자적 교체(`write_file_atomic`)로 처리하며 실패 시 임시 파일을 정리한다.
- **상태·UI 안전성 (`lib.rs`, `src/App.tsx`):** 뮤텍스 포이즈닝 복구, `open_folder` 디렉터리 검증, 추출 대상 `song_ids` 중복 제거, 스캔 요청 경합 차단(`scanReqIdRef`)·곡 전환 시 이전 차트명 경합 방지(`effectiveChartName`)·로딩 중 BMS 복사/저장 가드·Enter 중복 스캔 차단·StrictMode 마운트 정리·복사 타이머 정리·`TextEncoder` 재사용 및 UTF-8 바이트 수 표시·NX20 원문 탭 로딩/오류 표시.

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
- **단일 실행 파일:** `H:\source\repos\pump-it-up-rise-bms-viewer-rs\src-tauri\target\release\pump-it-up-rise-bms-viewer-rs.exe` (**10.47 MB / 10,974,720 bytes**)

> **쓰는 실행 파일은 `publish\pump-it-up-rise-bms-viewer-rs.exe`에 둔다(Git 제외, 2026-12-26):** `src-tauri\target`은 디스크를 정리할 때 통째로 지워져 EXE까지 두 번 사라졌다. 새로 빌드하면 `target\release`의 EXE를 `publish`로 복사한다.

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

## 노트를 놓는 격자 (2026-12-23)

- 노트와 BPM 변경은 한 마디 **768분할**에 반올림해 놓고, 줄 길이는 최대공약수로 줄인다(`src-tauri/src/bms_exporter.rs`의 `fine_tick`). 닷넷판 `BmsEventGrid.BasePos`와 같은 규칙이며, 두 판을 함께 고친다.
- 예전에는 192분할에 먼저 반올림하고 칸이 겹칠 때만 768분할을 썼다. 그래서 5·7연음처럼 격자 밖에 놓인 노트가 최대 1/384마디(BPM 120에서 5.2ms) 어긋났다. **192분할로 되돌리지 말 것.**
- 전체 3,217개 채보 중 8분의 1(노트 241,528개)을 다시 읽은 비교: 3ms 넘게 어긋난 노트 0개(최대 1.25ms, 예전 최대 4.15ms). 모드(`PIURiseCustom`)는 v0.4.6부터 격자 밖 변속 뒤의 밀림도 메우므로 **변속이 많은 곡은 v0.4.6 이상에서 플레이할 것.**
- **왕복 대조(2026-12-24, 5키 채보만):** 모드 v0.4.11의 해석기로 다시 읽어 빠진 노트 0개, 최대 오차 1.2ms(450곡판 1,952개)·1.6ms(Steam판 빌드 `27638235` 2,137개). v0.4.9에서는 Steam판 5개 채보에서 노트가 빠지고 3ms를 넘는 노트가 12,872개였으니 **모드는 v0.4.11 이상을 쓸 것.** HalfDouble·Double은 모드가 5키만 지원해 옆 채널(2x) 노트가 빠진다.
- 두 판 비교(2026-12-23): 3,217개 채보의 이벤트가 두 판에서 모두 같다(예전 차이 16개 해소).
- 테스트: `grid_*` 포함 `cargo test --lib` 50개 통과 (1 ignored).

## 곡 목록과 자켓 (2026-12-23)

- 왼쪽 목록은 리듬게임 곡 목록처럼 **맨 왼쪽에 자켓**이 온다. 자켓을 빼거나 글자만 있는 목록으로 되돌리지 말 것(사용자 요청). 닷넷판 `pump-it-up-rise-bms-viewer`도 같은 모양이다.
- 자켓 출처: `preview*.bundle`(`previewvideo_*` 제외)의 첫 텍스처(상세 화면의 커버와 같음, 16:9라 목록 칸도 `wide`). 450곡 중 21곡은 `preview_*.bundle`이 1KB짜리 빈 번들이고 그림이 `preview1_*.bundle`에 있다.
- 제목 출처: `defaultlocalgroup_assets_db_*.bundle`의 TextAsset `db`. 채보와 같은 방식(`crypto.rs`)으로 풀면 .NET BinaryFormatter 자료다. 형식을 만들어 내지 않고 값만 읽는다(`titles.rs`의 NRBF 읽기, 7비트 문자열 길이 Int32 상한 검증 포함). 옆의 `acdb`는 오락실판 표라 RISE 곡이 빠져 있다.
- 목록은 숫자 ID 순서이고 `13a3`처럼 글자가 섞인 ID는 그 뒤에 온다. 전에는 견주는 규칙이 앞뒤가 맞지 않아 순서가 섞였다.
- 화면에 보이는 제목·아티스트는 목록과 상세 제목에만 쓴다. BMS의 `#TITLE`과 추출 폴더 이름은 전과 같다.
- `src-tauri/src/jackets/`, `src/SongRow.tsx`, `src/song-row.css`는 `-rs` 뷰어 8곳이 함께 쓰는 같은 파일이다. **한 곳만 고치지 말 것.** 게임마다 다른 것은 자켓 위치(`JacketRef`)와 제목(`ListRow`)을 정하는 부분뿐이다.
- 읽는 방식: 줄은 가상 목록이 아니라 `<img loading="lazy">`로 그린다. 보이는 줄의 그림을 `http://jacket.localhost/<곡 ID>`로 요청하면 `jackets::serve`가 작업자 2개로 읽는다. 방금 보인 것이 먼저고, 한 파일은 한 작업자만 연다. 번들은 풀지 않고 필요한 조각만 읽는다.
- 줄인 그림(짧은 변 112px PNG)은 `%LOCALAPPDATA%\hwa-bms-viewer-rs\jackets\pump-it-up-rise`에 남아 다음 실행 때 바로 나온다. 게임 파일의 크기나 수정 시각이 바뀌면 새로 읽고, 4000장을 넘으면 오래된 것부터 지운다. 폴더를 통째로 지워도 된다.
- 화면 배치: `.workspace`의 오른쪽 칸은 `minmax(0, 1fr)`이다. `1fr`로 두면 긴 BMS 줄이 칸을 창보다 넓게 밀어내 추출·복사·저장 버튼이 잘린다(DEFLATE에서 실제로 잘려 있었다).
- 자켓을 읽지 못하면 ♪ 칸으로 두고 목록·변환·추출은 그대로 돌아간다.
- 확인: 단위 시험 43개. 실제 게임 자료로 모든 곡의 제목·아티스트·자켓을 읽어 닷넷판과 대조했고, 앱을 띄워 목록·선택·체크·중간으로 바로 내리기를 확인했다.
  - 모든 곡 표로 뽑기: `$env:JACKET_ROWS="C:\경로\rows.tsv"; cargo test --release --lib -- --nocapture`
