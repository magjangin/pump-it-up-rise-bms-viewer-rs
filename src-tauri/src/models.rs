use serde::{Deserialize, Serialize};

use crate::jackets::ListRow;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartSlot {
    pub name: String,
    pub mode: String,
    pub level: i32,
    pub encrypted_step_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SongEntry {
    pub id: String,
    pub title: String,
    pub data_assets_dir: String,
    pub charts: Vec<ChartSlot>,
    pub cover_bundle_path: Option<String>,
    pub audio_file_path: Option<String>,
    pub has_cover: bool,
    pub has_audio: bool,
    pub modes: Vec<String>,
    /// 곡 목록에 보일 것
    pub row: ListRow,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BpmEvent {
    pub time_sec: f64,
    pub measure_beat: f64,
    pub bpm: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedNote {
    pub time_sec: f64,
    pub end_time_sec: f64,
    pub measure_beat: f64,
    pub end_measure_beat: f64,
    pub lane_index: i32,
}

impl ParsedNote {
    pub fn is_hold(&self) -> bool {
        self.end_time_sec > self.time_sec + 0.001
    }
}

#[derive(Debug, Clone)]
pub struct ParsedChart {
    pub song_id: String,
    pub chart_name: String,
    pub lane_count: i32,
    pub initial_bpm: f64,
    pub duration_sec: f64,
    pub notes: Vec<ParsedNote>,
    pub bpm_events: Vec<BpmEvent>,
    pub raw_preview_text: String,
}

impl ParsedChart {
    pub fn tap_count(&self) -> usize {
        self.notes.iter().filter(|n| !n.is_hold()).count()
    }

    pub fn hold_count(&self) -> usize {
        self.notes.iter().filter(|n| n.is_hold()).count()
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResponse {
    pub game_root: String,
    pub total_songs: usize,
    pub total_charts: usize,
    pub duration_ms: u128,
    pub songs: Vec<SongEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongDetailResponse {
    pub song_id: String,
    pub cover_data_url: Option<String>,
    pub load_ms: u128,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartDetailResponse {
    pub song_id: String,
    pub chart_name: String,
    pub mode: String,
    pub level: i32,
    pub lane_count: i32,
    pub initial_bpm: f64,
    pub duration_sec: f64,
    pub note_count: usize,
    pub tap_count: usize,
    pub hold_count: usize,
    pub bpm_event_count: usize,
    pub bms_text: String,
    pub raw_preview_text: String,
    /// BMS 출력 경고 (충돌 병합 · BPM 초과 · 동기 불일치)
    pub bms_warnings: Vec<String>,
    pub load_ms: u128,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportOptions {
    pub include_bms: bool,
    pub include_audio: bool,
    pub include_cover: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongExportResult {
    pub song_id: String,
    pub output_dir: String,
    pub bms_saved: usize,
    pub audio_saved: bool,
    pub cover_saved: bool,
    /// 저장은 됐지만 확인이 필요한 항목 (BMS 변환 경고 등)
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportBatchResult {
    pub output_dir: String,
    pub total_songs: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub total_bms: usize,
    pub total_audio: usize,
    pub total_cover: usize,
    pub duration_ms: u128,
    pub results: Vec<SongExportResult>,
}
