use std::collections::HashSet;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Instant;

use base64::Engine;
use rayon::prelude::*;

use crate::bms_exporter;
use crate::crypto;
use crate::models::{
    ChartSlot, ExportBatchResult, ExportOptions, ParsedChart, SongEntry, SongExportResult,
};
use crate::nx20_parser;
use crate::unity_bundle::{AssetValue, SerializedFile, UnityBundle, CLASS_TEXTURE2D};

pub const DEFAULT_PRIMARY_PATH: &str = r"H:\pump it up hwa";
pub const DEFAULT_STEAM_PATH: &str = r"H:\steam\steamapps\common\PUMP IT UP RISE";

const MODES: [&str; 3] = ["Single", "HalfDouble", "Double"];

pub fn get_default_game_path() -> String {
    if Path::new(DEFAULT_PRIMARY_PATH).is_dir() {
        DEFAULT_PRIMARY_PATH.to_string()
    } else {
        DEFAULT_STEAM_PATH.to_string()
    }
}

/// `PUMP IT UP RISE_Data\DataAssets` + `StreamingAssets\aa\StandaloneWindows64\preview_assets_*` 병렬 스캔
pub fn scan_songs(game_root: &Path) -> Result<Vec<SongEntry>, String> {
    if !game_root.is_dir() {
        return Err(format!("게임 폴더가 존재하지 않습니다: {}", game_root.display()));
    }

    let data_dir = game_root.join("PUMP IT UP RISE_Data");
    let data_assets_dir = data_dir.join("DataAssets");
    let aa_dir = data_dir
        .join("StreamingAssets")
        .join("aa")
        .join("StandaloneWindows64");

    if !data_assets_dir.is_dir() || !aa_dir.is_dir() {
        return Err(format!(
            "유효한 PUMP IT UP RISE 경로가 아닙니다 (DataAssets / StandaloneWindows64 없음): {}",
            game_root.display()
        ));
    }

    // DataAssets 파일 해시 집합을 1회만 로드해 O(1) 조회 (대소문자 무시 → 대문자 정규화)
    let mut existing_hashes: HashSet<String> = HashSet::new();
    let entries = fs::read_dir(&data_assets_dir)
        .map_err(|e| format!("DataAssets 폴더 읽기 실패: {e}"))?;
    for entry in entries.flatten() {
        if let Ok(ft) = entry.file_type() {
            if !ft.is_file() {
                continue;
            }
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.to_ascii_lowercase().ends_with(".meta") {
            existing_hashes.insert(name.to_ascii_uppercase());
        }
    }

    let preview_dirs: Vec<PathBuf> = fs::read_dir(&aa_dir)
        .map_err(|e| format!("StandaloneWindows64 폴더 읽기 실패: {e}"))?
        .flatten()
        .filter_map(|entry| {
            let ft = entry.file_type().ok()?;
            if !ft.is_dir() {
                return None;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("preview_assets_") {
                Some(entry.path())
            } else {
                None
            }
        })
        .collect();

    let data_assets_str = data_assets_dir.to_string_lossy().to_string();

    let mut songs: Vec<SongEntry> = preview_dirs
        .par_iter()
        .filter_map(|dir| {
            let dir_name = dir.file_name()?.to_string_lossy();
            let song_id = dir_name.strip_prefix("preview_assets_")?.trim();
            if song_id.is_empty() {
                return None;
            }

            let mut charts = Vec::new();
            let mut modes = Vec::new();
            for mode in MODES {
                let mut mode_found = false;
                for lv in 1..=28 {
                    let step_key = format!("{song_id}_{mode}_{lv}");
                    let hash = crypto::get_hash_str("STEP", &step_key);
                    if existing_hashes.contains(&hash) {
                        charts.push(ChartSlot {
                            name: format!("{mode}_{lv}"),
                            mode: mode.to_string(),
                            level: lv,
                            encrypted_step_path: data_assets_dir
                                .join(&hash)
                                .to_string_lossy()
                                .to_string(),
                        });
                        mode_found = true;
                    }
                }
                if mode_found {
                    modes.push(mode.to_string());
                }
            }

            if charts.is_empty() {
                return None;
            }

            let audio_hash = crypto::get_hash_str("AUDIO", song_id);
            let audio_file_path = if existing_hashes.contains(&audio_hash) {
                Some(data_assets_dir.join(&audio_hash).to_string_lossy().to_string())
            } else {
                None
            };

            let cover_bundle_path = fs::read_dir(dir).ok().and_then(|rd| {
                rd.flatten().find_map(|e| {
                    let fname = e.file_name().to_string_lossy().to_string();
                    let lower = fname.to_ascii_lowercase();
                    if lower.starts_with("preview_")
                        && lower.ends_with(".bundle")
                        && !lower.starts_with("previewvideo_")
                    {
                        Some(e.path().to_string_lossy().to_string())
                    } else {
                        None
                    }
                })
            });

            let has_cover = cover_bundle_path.is_some();
            let has_audio = audio_file_path.is_some();

            Some(SongEntry {
                id: song_id.to_string(),
                title: format!("Song {song_id}"),
                data_assets_dir: data_assets_str.clone(),
                charts,
                cover_bundle_path,
                audio_file_path,
                has_cover,
                has_audio,
                modes,
            })
        })
        .collect();

    songs.sort_by(|a, b| match (a.id.parse::<i64>(), b.id.parse::<i64>()) {
        (Ok(ai), Ok(bi)) => ai.cmp(&bi),
        _ => a
            .id
            .to_ascii_lowercase()
            .cmp(&b.id.to_ascii_lowercase()),
    });

    Ok(songs)
}

pub fn load_chart(song_id: &str, slot: &ChartSlot) -> Result<ParsedChart, String> {
    let decrypted = crypto::decrypt_file(Path::new(&slot.encrypted_step_path))?;
    nx20_parser::parse(song_id, &slot.name, &decrypted)
}

pub fn extract_audio_bytes(audio_path: &Path) -> Option<(Vec<u8>, &'static str)> {
    if !audio_path.is_file() {
        return None;
    }
    let dec = crypto::decrypt_file(audio_path).ok()?;
    let ext = if dec.len() >= 4 && &dec[0..4] == b"OggS" {
        "ogg"
    } else if dec.len() >= 4 && &dec[0..4] == b"RIFF" {
        "wav"
    } else {
        "mp3"
    };
    Some((dec, ext))
}

pub fn extract_cover_png(bundle_path: &Path) -> Option<Vec<u8>> {
    if !bundle_path.is_file() {
        return None;
    }
    let bundle = UnityBundle::open(bundle_path).ok()?;
    let entry = bundle.main_assets_entry()?;
    let bytes = bundle.entry_bytes(entry)?;
    let sf = SerializedFile::parse(bytes).ok()?;

    let mut chosen: Option<AssetValue> = None;
    for obj in sf.objects_of_class(CLASS_TEXTURE2D) {
        let Ok(val) = sf.read_object(obj) else {
            continue;
        };
        let w = val.get("m_Width").and_then(AssetValue::as_i64).unwrap_or(0);
        let h = val.get("m_Height").and_then(AssetValue::as_i64).unwrap_or(0);
        if w > 0 && h > 0 {
            chosen = Some(val);
            break;
        }
    }

    let tex = chosen?;
    let width = tex.get("m_Width").and_then(AssetValue::as_i64)? as usize;
    let height = tex.get("m_Height").and_then(AssetValue::as_i64)? as usize;
    let fmt = tex.get("m_TextureFormat").and_then(AssetValue::as_i64)? as i32;

    let mut img_bytes = tex
        .get("image data")
        .and_then(AssetValue::as_bytes)
        .map(|b| b.to_vec())
        .unwrap_or_default();

    if img_bytes.is_empty() {
        if let Some(sd) = tex.get("m_StreamData") {
            let offset = sd.get("offset").and_then(AssetValue::as_u64).unwrap_or(0);
            let size = sd.get("size").and_then(AssetValue::as_u64).unwrap_or(0);
            let path = sd.get("path").and_then(AssetValue::as_str).unwrap_or("");
            if size > 0 {
                if let Some(res) = bundle.find_resource_bytes(path, offset, size) {
                    img_bytes = res.to_vec();
                }
            }
        }
    }
    if img_bytes.is_empty() {
        return None;
    }

    let rgba = decode_unity_texture(&img_bytes, width, height, fmt)?;
    encode_flipped_png(&rgba, width as u32, height as u32)
}

pub fn cover_to_data_url(png_bytes: &[u8]) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
    format!("data:image/png;base64,{b64}")
}

fn u32_bgra_to_rgba(pixels: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() * 4);
    for &p in pixels {
        let b = (p & 0xFF) as u8;
        let g = ((p >> 8) & 0xFF) as u8;
        let r = ((p >> 16) & 0xFF) as u8;
        let a = ((p >> 24) & 0xFF) as u8;
        out.extend_from_slice(&[r, g, b, a]);
    }
    out
}

fn decode_unity_texture(data: &[u8], w: usize, h: usize, fmt: i32) -> Option<Vec<u8>> {
    let count = w.checked_mul(h)?;
    match fmt {
        // RGB24
        3 => {
            if data.len() < count * 3 {
                return None;
            }
            let mut out = Vec::with_capacity(count * 4);
            for chunk in data[..count * 3].chunks_exact(3) {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            Some(out)
        }
        // RGBA32
        4 => {
            if data.len() < count * 4 {
                return None;
            }
            Some(data[..count * 4].to_vec())
        }
        // ARGB32
        5 => {
            if data.len() < count * 4 {
                return None;
            }
            let mut out = Vec::with_capacity(count * 4);
            for c in data[..count * 4].chunks_exact(4) {
                out.extend_from_slice(&[c[1], c[2], c[3], c[0]]);
            }
            Some(out)
        }
        // BGRA32
        14 => {
            if data.len() < count * 4 {
                return None;
            }
            let mut out = Vec::with_capacity(count * 4);
            for c in data[..count * 4].chunks_exact(4) {
                out.extend_from_slice(&[c[2], c[1], c[0], c[3]]);
            }
            Some(out)
        }
        // DXT1 (BC1)
        10 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_bc1(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        // DXT5 (BC3)
        12 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_bc3(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        // BC7
        25 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_bc7(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        // ETC_RGB4
        34 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_etc1(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        // ETC2_RGB
        45 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_etc2_rgb(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        // ETC2_RGBA8
        47 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_etc2_rgba8(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        // ASTC_4x4 (48) / ASTC_6x6 (50) / ASTC_8x8 (52)
        48 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_astc_4_4(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        50 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_astc_6_6(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        52 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_astc_8_8(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        _ => None,
    }
}

fn encode_flipped_png(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let row_bytes = (width as usize) * 4;
    if rgba.len() < row_bytes * (height as usize) {
        return None;
    }
    let mut flipped = Vec::with_capacity(rgba.len());
    for y in (0..height as usize).rev() {
        let start = y * row_bytes;
        flipped.extend_from_slice(&rgba[start..start + row_bytes]);
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(Cursor::new(&mut out), width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(&flipped).ok()?;
    }
    Some(out)
}

/// 파일·폴더 이름을 Windows/macOS/Linux 모두에서 안전하게 만든다.
/// - 금지 문자(`<>:"/\|?*`)와 제어 문자 → `_`
/// - 120자 제한 후 끝의 공백·마침표 제거, 비면 기본 이름
/// - 예약 장치 이름(CON, PRN, AUX, NUL, COM1-9, LPT1-9; 대소문자·확장자 무관)은 이름 뒤에 `_`
pub fn sanitize_file_name(name: &str) -> String {
    let invalid = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let mut s: String = name
        .chars()
        .map(|c| {
            if invalid.contains(&c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 120 {
        s = s.chars().take(120).collect();
    }
    s = s
        .trim()
        .trim_end_matches(|c: char| c == '.' || c == ' ')
        .to_string();
    if s.is_empty() {
        s = "untitled".to_string();
    }
    if is_reserved_device_name(&s) {
        let stem_end = s.find('.').unwrap_or(s.len());
        s.insert(stem_end, '_');
    }
    s
}

/// Windows 예약 장치 이름인지 (`con`, `Com7.bms`, `LPT9.txt` 등)
fn is_reserved_device_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    match (stem.get(..3), stem.get(3..)) {
        (Some("COM" | "LPT"), Some(n)) => {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        }
        _ => false,
    }
}

fn export_single_song(
    song: &SongEntry,
    parent_dir: &Path,
    options: &ExportOptions,
    folder_name: String,
) -> SongExportResult {
    let song_dir = parent_dir.join(folder_name);
    if let Err(e) = fs::create_dir_all(&song_dir) {
        return SongExportResult {
            song_id: song.id.clone(),
            output_dir: song_dir.to_string_lossy().to_string(),
            bms_saved: 0,
            audio_saved: false,
            cover_saved: false,
            warnings: Vec::new(),
            error: Some(format!("폴더 생성 실패: {e}")),
        };
    }

    let mut bms_saved = 0usize;
    let mut audio_saved = false;
    let mut cover_saved = false;
    let mut errors: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    if options.include_audio {
        if let Some(ref audio_path) = song.audio_file_path {
            if let Some((bytes, ext)) = extract_audio_bytes(Path::new(audio_path)) {
                match fs::write(song_dir.join(format!("music.{ext}")), &bytes) {
                    Ok(_) => audio_saved = true,
                    Err(e) => errors.push(format!("오디오 저장 실패: {e}")),
                }
            }
        }
    }

    if options.include_cover {
        if let Some(ref bundle_path) = song.cover_bundle_path {
            if let Some(png_bytes) = extract_cover_png(Path::new(bundle_path)) {
                match fs::write(song_dir.join("cover.png"), &png_bytes) {
                    Ok(_) => cover_saved = true,
                    Err(e) => errors.push(format!("커버 저장 실패: {e}")),
                }
            }
        }
    }

    if options.include_bms {
        let mut used_names: HashSet<String> = HashSet::new();
        for slot in &song.charts {
            match load_chart(&song.id, slot) {
                Ok(chart) => {
                    let bms = bms_exporter::to_bms_report(&chart, Some(&song.title));
                    for w in &bms.warnings {
                        warnings.push(format!("{}: {w}", slot.name));
                    }
                    let base = sanitize_file_name(&slot.name);
                    let mut file_name = format!("{base}.bms");
                    let mut dup = 2usize;
                    while !used_names.insert(file_name.to_ascii_lowercase()) {
                        file_name = format!("{base}_{dup}.bms");
                        dup += 1;
                    }
                    match fs::write(song_dir.join(&file_name), bms.text.as_bytes()) {
                        Ok(_) => bms_saved += 1,
                        Err(e) => errors.push(format!("{file_name} 저장 실패: {e}")),
                    }
                }
                Err(e) => errors.push(format!("{} 파싱 실패: {e}", slot.name)),
            }
        }
    }

    SongExportResult {
        song_id: song.id.clone(),
        output_dir: song_dir.to_string_lossy().to_string(),
        bms_saved,
        audio_saved,
        cover_saved,
        warnings,
        error: if errors.is_empty() {
            None
        } else {
            Some(errors.join("; "))
        },
    }
}

pub fn export_batch(
    songs: &[SongEntry],
    output_dir: &Path,
    options: &ExportOptions,
) -> ExportBatchResult {
    let started = Instant::now();
    let _ = fs::create_dir_all(output_dir);

    // 곡 폴더 이름을 한 번의 추출 안에서 대소문자 무시로 중복 제거한다.
    let mut used = HashSet::new();
    let folder_names: Vec<String> = songs
        .iter()
        .map(|song| {
            let base = sanitize_file_name(&song.id);
            let mut cand = base.clone();
            let mut n = 2;
            while !used.insert(cand.to_ascii_lowercase()) {
                cand = format!("{base} ({n})");
                n += 1;
            }
            cand
        })
        .collect();

    let results: Vec<SongExportResult> = songs
        .par_iter()
        .zip(folder_names.into_par_iter())
        .map(|(song, folder)| export_single_song(song, output_dir, options, folder))
        .collect();

    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let mut total_bms = 0usize;
    let mut total_audio = 0usize;
    let mut total_cover = 0usize;

    for r in &results {
        if r.error.is_none() {
            succeeded += 1;
        } else {
            failed += 1;
        }
        total_bms += r.bms_saved;
        if r.audio_saved {
            total_audio += 1;
        }
        if r.cover_saved {
            total_cover += 1;
        }
    }

    ExportBatchResult {
        output_dir: output_dir.to_string_lossy().to_string(),
        total_songs: songs.len(),
        succeeded,
        failed,
        total_bms,
        total_audio,
        total_cover,
        duration_ms: started.elapsed().as_millis(),
        results,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_handles_reserved_device_names_case_insensitively() {
        for n in [
            "CON", "prn", "Aux", "nul", "COM1", "com5", "Com9", "LPT1", "lpt3", "LPT9",
        ] {
            let s = sanitize_file_name(n);
            assert_ne!(s.to_ascii_uppercase(), n.to_ascii_uppercase(), "{n}");
            assert!(!is_reserved_device_name(&s), "{n} -> {s}");
        }
        assert_eq!(sanitize_file_name("com7.bms"), "com7_.bms");
        assert_eq!(sanitize_file_name("COM10"), "COM10");
        assert_eq!(sanitize_file_name("CONSOLE"), "CONSOLE");
        assert_eq!(sanitize_file_name("a:b?c*"), "a_b_c_");
        assert_eq!(sanitize_file_name("  trailing. . "), "trailing");
        assert_eq!(sanitize_file_name("..."), "untitled");
        assert_eq!(sanitize_file_name(&"가".repeat(200)).chars().count(), 120);
    }
}
