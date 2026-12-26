[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> この文書は韓国語 README の翻訳です。

# pump-it-up-rise-bms-viewer-rs

**PUMP IT UP RISE** 専用の BMS・音源・カバーアート抽出ビューアです。
.NET + Avalonia で作られた `pump-it-up-rise-bms-viewer` を **Tauri v2 + Rust + React** に移植したバージョンです。

## 主な機能
- 曲リスト：ゲーム画面のように左端にジャケットを表示し、曲名・アーティスト・難易度も並びます。曲名・アーティスト・IDで検索できます。
- `PUMP IT UP RISE_Data\DataAssets` と `StreamingAssets\aa\StandaloneWindows64\preview_assets_*` フォルダを並列でスキャンし、楽曲と譜面（`Single` / `HalfDouble` / `Double`、Lv.1~28）を探します。
- 暗号化された譜面（`STEP`）と音源（`AUDIO`）を AES-256-CBC で復号します。
- NX20 譜面を読み込み、タップとホールドを判別します（`nDivMeta` 件分の 8 バイト `(key, val)` division メタデータのスキップ、およびレーン数・件数・非有限値の検証に対応）。
- 譜面を `#BMSEDITER_PROFILE pump_it_up_rise` 仕様の `.bms` に戻します。
- `preview*.bundle`（`previewvideo_` を除外、スタブ回避のため最大サイズを選択）からカバーアートの `Texture2D` を PNG として取り出します。
- モードフィルター（`ALL` / `Single` / `HalfDouble` / `Double`）、難易度別の BMS プレビュー・保存、NX20 原文の表示に対応しています。
- チェックした楽曲または現在の楽曲を楽曲フォルダに抽出します。全難易度の BMS、復号した音源（`music.mp3` / `ogg` / `wav`、元の形式のまま）、`cover.png` のうち、必要なものを選べます。

## BMS 変換仕様
- `#BMSEDITER_PROFILE pump_it_up_rise`
- チャンネル: 1P 5 キー `16`、`11`、`12`、`13`、`14` / 2P 5 キー `26`、`21`、`22`、`23`、`24`
- `#WAV01` tap、`#WAV02` hold_start、`#WAV03` hold_end
- BPM 変化は `#BPM01`..`#BPMFF`
- 1 小節あたり 768 ティックで配置したあと、最大公約数で約分します。

## BMS 出力ルール
- **オフセット:** 最初の division の `msStart`（パーサーが小節 0 とする時刻）を小節 0 が始まる音源時刻とみなします（パーサーの時間モデルと同じ）。 この時刻を `T0` 秒とすると、`#BMSEDITER_PROFILE` の直後に `#BMSEDITER_OFFSET <-T0×1000>`（ms、小数 4 桁まで、0 なら省略）を書きます。エディタではチャート時間 = 音源時間 + ms/1000 なので、すべてのノートでチャート時間 − 音源時間が同じ値になります。小節 0 より前のノートがある場合は整数小節のリードインを付け、オフセットに反映します。
- **重なりの処理:** 同じチャンネル・同じ位置のイベントは上書きしません。重なる場合（同時ノート、ホールド終端 = 次のホールド始点）はホールド終端マーカーをその場に残し、もう一方を 1/768 小節隣の空き位置へ移します。空きがない場合のみ統合し、件数を警告で表示します。
- **同期チェック:** ノートごとに BPM モデルから求めたチャート時間と NX20 の `msStart` 基準の音源時間を比べ、5 ms を超えてずれるノート（division 間の停止・遅延など）があれば、件数と最大差を警告で表示します。
- **BPM テーブル:** 1e-6 単位で同じ値をまとめ、`#BPM01`..`#BPMFF`（255 個）まで書きます。収まらない変更は件数を警告で表示します。
- **警告・エラー表示:** 変換警告（およびカバー抽出失敗）は BMS タブの黄色いボックスと抽出ログに、読み込めなかった譜面・音源の失敗は赤いボックスとステータスバーに理由付きで表示されます。
- **ヘッダー・ファイル名:** BMS の `#TITLE` 内の改行・制御文字はスペースに置き換えます。ファイル名の禁止文字（`<>:"/\|?*`）と制御文字は `_` に置き換え、120 文字で切ってから末尾の空白・ピリオドを削除します。`CON`・`PRN`・`AUX`・`NUL`・`CONIN$`・`CONOUT$`・`COM1`–`COM9`・`LPT1`–`LPT9`（上付き `¹²³` を含む、大文字小文字・拡張子を問わない）には `_` を付け、1 回の抽出内で重複する名前には番号を付けます。ファイル保存は同じフォルダの一時ファイルに書いてから置換し、失敗時は一時ファイルを削除して元ファイルの破損を防ぎます。

## 既知の制限
- ブロック間の休み・重なりは空拍と BPM 変更に置き換えるため、ノートのゲーム内時刻は保たれます。ただしノートは 1/768 小節のマスに置くため、とても遅い区間では 1 マス分ずれることがあります。
- ゲームが判定しない装飾ノートとアイテム・特殊マスは BMS に書き込みません。除いた数は原文プレビューの最後に表示します。
- 11 番目以降のレーン（BMS チャンネルのないレーン）のノートは出力されず、件数のみ警告で表示されます。
- 1/768 小節ずらしたイベントは本来の位置と最大約 1/768 小節（120 BPM で約 2.6 ms）ずれます。
- BPM の種類が 255 を超えると、超過分の変更は出力されず警告のみ表示されます。
- 実際のゲーム音源での同期検証はまだ行っていません。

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
cargo test --release test_steam_full_sweep_charts_and_assets -- --ignored --nocapture
```
ゲームフォルダが見つからない場合、実際のゲームフォルダを使うテストはスキップされます。
