mod bms_exporter;
mod crypto;
mod jackets;
mod models;
mod nx20_parser;
mod scanner;
mod step_timeline;
mod titles;
mod unity_bundle;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Instant;

use tauri::{Manager, State};

use models::{
    ChartDetailResponse, ExportBatchResult, ExportOptions, ScanResponse, SongDetailResponse,
    SongEntry,
};

struct AppState {
    songs_by_id: Mutex<HashMap<String, SongEntry>>,
}

impl AppState {
    fn lock_songs(&self) -> std::sync::MutexGuard<'_, HashMap<String, SongEntry>> {
        self.songs_by_id.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[tauri::command]
fn get_default_game_path() -> String {
    scanner::get_default_game_path()
}

#[tauri::command]
async fn scan_library(
    state: State<'_, AppState>,
    path: Option<String>,
) -> Result<ScanResponse, String> {
    let root_str = path
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(scanner::get_default_game_path);
    let root_clone = root_str.clone();

    let (songs, duration_ms) = tauri::async_runtime::spawn_blocking(move || {
        let started = Instant::now();
        let songs = scanner::scan_songs(Path::new(&root_clone))?;
        let elapsed = started.elapsed().as_millis();
        Ok::<_, String>((songs, elapsed))
    })
    .await
    .map_err(|e| format!("스캔 스레드 오류: {e}"))??;

    let total_songs = songs.len();
    let total_charts = songs.iter().map(|s| s.charts.len()).sum();

    {
        let mut guard = state.lock_songs();
        guard.clear();
        for s in &songs {
            guard.insert(s.id.clone(), s.clone());
        }
    }

    Ok(ScanResponse {
        game_root: root_str,
        total_songs,
        total_charts,
        duration_ms,
        songs,
    })
}

#[tauri::command]
async fn load_song_cover(
    state: State<'_, AppState>,
    song_id: String,
) -> Result<SongDetailResponse, String> {
    let cover_path = {
        let guard = state.lock_songs();
        let song = guard
            .get(&song_id)
            .ok_or_else(|| format!("곡을 찾을 수 없습니다: {song_id}"))?;
        song.cover_bundle_path.clone()
    };

    tauri::async_runtime::spawn_blocking(move || {
        let started = Instant::now();
        let cover_data_url = cover_path.and_then(|p| match scanner::extract_cover_png(Path::new(&p)) {
            Ok(png) => Some(scanner::cover_to_data_url(&png)),
            Err(e) => {
                eprintln!("[cover] {song_id} ({p}): {e}");
                None
            }
        });
        Ok(SongDetailResponse {
            song_id,
            cover_data_url,
            load_ms: started.elapsed().as_millis(),
        })
    })
    .await
    .map_err(|e| format!("커버 로드 스레드 오류: {e}"))?
}

#[tauri::command]
async fn load_chart_detail(
    state: State<'_, AppState>,
    song_id: String,
    chart_name: String,
) -> Result<ChartDetailResponse, String> {
    let (song_title, slot) = {
        let guard = state.lock_songs();
        let song = guard
            .get(&song_id)
            .ok_or_else(|| format!("곡을 찾을 수 없습니다: {song_id}"))?;
        let slot = song
            .charts
            .iter()
            .find(|c| c.name == chart_name)
            .cloned()
            .ok_or_else(|| format!("차트를 찾을 수 없습니다: {song_id} / {chart_name}"))?;
        (song.title.clone(), slot)
    };

    tauri::async_runtime::spawn_blocking(move || {
        let started = Instant::now();
        let chart = scanner::load_chart(&song_id, &slot)?;
        let bms = bms_exporter::to_bms_report(&chart, Some(&song_title));
        let tap_count = chart.tap_count();
        let hold_count = chart.hold_count();
        Ok(ChartDetailResponse {
            song_id,
            chart_name: slot.name,
            mode: slot.mode,
            level: slot.level,
            lane_count: chart.lane_count,
            initial_bpm: chart.initial_bpm,
            duration_sec: chart.duration_sec,
            note_count: chart.notes.len(),
            tap_count,
            hold_count,
            bpm_event_count: chart.bpm_events.len(),
            bms_text: bms.text,
            raw_preview_text: chart.raw_preview_text,
            bms_warnings: bms.warnings,
            load_ms: started.elapsed().as_millis(),
        })
    })
    .await
    .map_err(|e| format!("차트 파싱 스레드 오류: {e}"))?
}

#[tauri::command]
async fn export_songs(
    state: State<'_, AppState>,
    song_ids: Vec<String>,
    output_dir: String,
    options: ExportOptions,
) -> Result<ExportBatchResult, String> {
    let out_trimmed = output_dir.trim();
    if out_trimmed.is_empty() {
        return Err("출력 폴더 경로가 비어 있습니다.".into());
    }
    let songs: Vec<SongEntry> = {
        let guard = state.lock_songs();
        let mut seen = HashSet::new();
        song_ids
            .iter()
            .filter(|id| seen.insert(id.as_str()))
            .filter_map(|id| guard.get(id).cloned())
            .collect()
    };
    if songs.is_empty() {
        return Err("추출할 곡이 없습니다.".into());
    }
    let out_path = PathBuf::from(out_trimmed);

    tauri::async_runtime::spawn_blocking(move || {
        scanner::export_batch(&songs, &out_path, &options)
    })
    .await
    .map_err(|e| format!("추출 스레드 오류: {e}"))
}

#[tauri::command]
fn save_text_file(path: String, content: String) -> Result<usize, String> {
    let target = path.trim();
    if target.is_empty() {
        return Err("저장 경로가 비어 있습니다.".into());
    }
    let bytes = content.as_bytes();
    scanner::write_file_atomic(Path::new(target), bytes)
        .map_err(|e| format!("파일 저장 실패: {e}"))?;
    Ok(bytes.len())
}

#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    let p = Path::new(path.trim());
    if !p.is_dir() {
        return Err(format!("유효한 폴더 경로가 아닙니다: {path}"));
    }
    Command::new("explorer")
        .arg(p)
        .spawn()
        .map_err(|e| format!("탐색기 실행 실패: {e}"))?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            songs_by_id: Mutex::new(HashMap::new()),
        })
        .register_asynchronous_uri_scheme_protocol(jackets::SCHEME, {
            let loader = jackets::JacketLoader::new("pump-it-up-rise");
            move |context, request, responder| {
                let state = context.app_handle().state::<AppState>();
                jackets::serve(&loader, &request, responder, |id| {
                    let songs = state.lock_songs();
                    songs.get(id)?.row.jacket.clone()
                });
            }
        })
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            get_default_game_path,
            scan_library,
            load_song_cover,
            load_chart_detail,
            export_songs,
            save_text_file,
            open_folder
        ])
        .run(tauri::generate_context!())
        .expect("PIU Rise BMS Viewer RS 실행 중 오류가 발생했습니다.");
}

#[cfg(test)]
mod tests {
    use super::*;
    use models::{BpmEvent, ParsedChart, ParsedNote};

    #[test]
    fn test_hash_str_deterministic_and_uppercase() {
        let h1 = crypto::get_hash_str("STEP", "10001_Single_10");
        let h2 = crypto::get_hash_str("STEP", "10001_Single_10");
        let h3 = crypto::get_hash_str("STEP", "10001_Single_11");

        assert_eq!(h1.len(), 64);
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
        assert_eq!(h1, h1.to_ascii_uppercase());
    }

    #[test]
    fn test_bms_exporter_header_and_tap_vs_hold() {
        let notes = vec![
            ParsedNote {
                time_sec: 0.0,
                end_time_sec: 0.0,
                measure_beat: 0.0,
                end_measure_beat: 0.0,
                lane_index: 0,
            },
            ParsedNote {
                time_sec: 0.5,
                end_time_sec: 1.5,
                measure_beat: 0.25,
                end_measure_beat: 0.75,
                lane_index: 2,
            },
        ];
        let bpm_events = vec![
            BpmEvent {
                time_sec: 0.0,
                measure_beat: 0.0,
                bpm: 150.0,
            },
            BpmEvent {
                time_sec: 1.6,
                measure_beat: 1.0,
                bpm: 180.5,
            },
        ];
        let chart = ParsedChart {
            song_id: "10001".to_string(),
            chart_name: "Single_10".to_string(),
            lane_count: 5,
            initial_bpm: 150.0,
            duration_sec: 2.0,
            notes,
            bpm_events,
            raw_preview_text: "raw".to_string(),
        };

        assert_eq!(chart.tap_count(), 1);
        assert_eq!(chart.hold_count(), 1);

        let bms = bms_exporter::to_bms(&chart, Some("PIU Rise Test"));
        assert!(bms.contains("#TITLE PIU Rise Test [Single_10]"));
        assert!(bms.contains("#BPM 150"));
        assert!(bms.contains("#BPM01 180.5"));
        assert!(bms.contains("#BMSEDITER_PROFILE pump_it_up_rise"));
        assert!(bms.contains("#00016:01"));
        assert!(bms.contains("#00012:00020003"));
        assert!(bms.contains("#00108:01"));
    }

    #[test]
    fn test_real_piu_rise_game_scan_decrypt_bms_cover_audio() {
        let game_root_str = scanner::get_default_game_path();
        let game_root = Path::new(&game_root_str);
        if !game_root.is_dir() {
            println!("Skipping real PIU Rise test: game folder not found ({game_root_str})");
            return;
        }

        let t0 = Instant::now();
        let songs = scanner::scan_songs(game_root).expect("실제 게임 폴더 스캔 실패");
        let scan_ms = t0.elapsed().as_millis();
        let total_charts: usize = songs.iter().map(|s| s.charts.len()).sum();

        println!(
            "[RS 실측] 경로: {} | 총 {}곡, 총 {}개 차트 — {} ms",
            game_root_str,
            songs.len(),
            total_charts,
            scan_ms
        );
        assert!(!songs.is_empty(), "스캔된 곡이 0곡입니다.");
        assert!(total_charts > 0, "스캔된 차트가 0개입니다.");

        // 10001 우선, 없으면 첫 곡으로 복호화 + NX20 + BMS + 오디오 + 커버 검증
        let sample = songs
            .iter()
            .find(|s| s.id == "10001")
            .unwrap_or(&songs[0]);

        let t1 = Instant::now();
        let first_slot = &sample.charts[0];
        let chart = scanner::load_chart(&sample.id, first_slot).expect("NX20 복호화/파싱 실패");
        let bms = bms_exporter::to_bms(&chart, Some(&sample.title));
        assert!(bms.contains("#TITLE"));
        assert!(bms.contains("#BMSEDITER_PROFILE pump_it_up_rise"));
        assert!(!chart.notes.is_empty(), "파싱된 노트가 0개입니다.");

        let (audio_bytes, audio_ext) = sample
            .audio_file_path
            .as_deref()
            .ok_or_else(|| format!("오디오 경로 없음: {}", sample.id))
            .and_then(|p| scanner::extract_audio_bytes(Path::new(p)))
            .expect("오디오 복호화 실패");

        let cover_bytes = sample
            .cover_bundle_path
            .as_deref()
            .ok_or_else(|| format!("커버 경로 없음: {}", sample.id))
            .and_then(|p| scanner::extract_cover_png(Path::new(p)))
            .expect("커버 PNG 디코딩 실패");

        println!(
            "[RS 실측] 샘플 '{}' ({}개 차트) | 첫 차트 '{}' ({}키, BPM {:.2}, 노트 {} [탭 {}, 롱 {}]) | BMS {}바이트 | 오디오 {} ({}바이트) | 커버 PNG {}바이트 — {} ms",
            sample.id,
            sample.charts.len(),
            first_slot.name,
            chart.lane_count,
            chart.initial_bpm,
            chart.notes.len(),
            chart.tap_count(),
            chart.hold_count(),
            bms.len(),
            audio_ext,
            audio_bytes.len(),
            cover_bytes.len(),
            t1.elapsed().as_millis()
        );
    }

    #[test]
    #[ignore]
    fn test_steam_full_sweep_charts_and_assets() {
        let steam_root = Path::new(scanner::DEFAULT_STEAM_PATH);
        if !steam_root.is_dir() {
            println!("Skipping Steam sweep: folder not found ({})", steam_root.display());
            return;
        }
        let t0 = Instant::now();
        let songs = scanner::scan_songs(steam_root).expect("Steam 스캔 실패");
        let total_charts: usize = songs.iter().map(|s| s.charts.len()).sum();
        println!(
            "[Steam 전수] {}곡 / {}개 차트 스캔 ({} ms)",
            songs.len(),
            total_charts,
            t0.elapsed().as_millis()
        );

        let mut parse_ok = 0usize;
        let mut parse_fail: Vec<String> = Vec::new();
        let mut merged_charts = 0usize;
        let mut merged_total = 0usize;
        let mut merged_samples: Vec<String> = Vec::new();
        let mut sync_warn_charts = 0usize;
        let mut bpm_warn_charts = 0usize;
        let mut invalid_bpm_charts = 0usize;
        let mut out_of_range_charts = 0usize;
        let mut audio_ok = 0usize;
        let mut audio_fail: Vec<String> = Vec::new();
        let mut cover_ok = 0usize;
        let mut cover_fail: Vec<String> = Vec::new();

        for song in &songs {
            for slot in &song.charts {
                match scanner::load_chart(&song.id, slot) {
                    Ok(chart) => {
                        parse_ok += 1;
                        let out = bms_exporter::to_bms_report(&chart, Some(&song.title));
                        for w in &out.warnings {
                            if w.contains("합쳤습니다") {
                                merged_charts += 1;
                                if let Some(num_str) = w
                                    .split("이벤트 ")
                                    .nth(1)
                                    .and_then(|s| s.split('개').next())
                                {
                                    merged_total += num_str.parse::<usize>().unwrap_or(0);
                                }
                                merged_samples.push(format!("{}/{}: {w}", song.id, slot.name));
                            } else if w.contains("어긋납니다") {
                                sync_warn_charts += 1;
                            } else if w.contains("BPM 변경") {
                                bpm_warn_charts += 1;
                            } else if w.contains("유효하지 않은 BPM") {
                                invalid_bpm_charts += 1;
                            } else if w.contains("11번째 이후") {
                                out_of_range_charts += 1;
                            }
                        }
                    }
                    Err(e) => {
                        parse_fail.push(format!("{}/{}: {}", song.id, slot.name, e));
                    }
                }
            }
            if let Some(ref p) = song.audio_file_path {
                match scanner::extract_audio_bytes(Path::new(p)) {
                    Ok(_) => audio_ok += 1,
                    Err(e) => audio_fail.push(format!("{}: {e}", song.id)),
                }
            }
            if let Some(ref p) = song.cover_bundle_path {
                match scanner::extract_cover_png(Path::new(p)) {
                    Ok(_) => cover_ok += 1,
                    Err(e) => cover_fail.push(format!("{}: {e}", song.id)),
                }
            }
        }

        println!(
            "[Steam 전수 결과] 파싱 성공 {parse_ok}/{total_charts} | 실패 {} | 병합 차트 {merged_charts} (총 {merged_total}건) | 싱크경고 {sync_warn_charts} | BPM초과 {bpm_warn_charts} | 비유효BPM {invalid_bpm_charts} | 11레인+ {out_of_range_charts} | 음원 {audio_ok}성공/{}실패 | 커버 {cover_ok}성공/{}실패 — {} ms",
            parse_fail.len(),
            audio_fail.len(),
            cover_fail.len(),
            t0.elapsed().as_millis()
        );
        for f in parse_fail.iter().take(20) {
            println!("  PARSE FAIL: {f}");
        }
        for m in merged_samples.iter().take(20) {
            println!("  MERGED: {m}");
        }
        for f in audio_fail.iter().take(10) {
            println!("  AUDIO FAIL: {f}");
        }
        for f in cover_fail.iter().take(30) {
            println!("  COVER FAIL: {f}");
        }
        assert!(parse_fail.is_empty(), "파싱 실패 차트 존재: {:?}", parse_fail);
    }
}
