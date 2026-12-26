use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use base64::Engine;
use rayon::prelude::*;

use crate::bms_exporter;
use crate::crypto;
use crate::jackets::ListRow;
use crate::models::{
    ChartSlot, ExportBatchResult, ExportOptions, ParsedChart, SongEntry, SongExportResult,
};
use crate::nx20_parser;
use crate::titles;
use crate::unity_bundle::{AssetValue, SerializedFile, UnityBundle, CLASS_TEXTURE2D};

pub const DEFAULT_PRIMARY_PATH: &str = r"H:\pump it up hwa";
pub const DEFAULT_STEAM_PATH: &str = r"H:\steam\steamapps\common\PUMP IT UP RISE";

const MODES: [&str; 3] = ["Single", "HalfDouble", "Double"];
const MAX_TEXTURE_DIM: usize = 16_384;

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
            if !ft.is_file() && !ft.is_symlink() {
                continue;
            }
        }
        let mut name = entry.file_name().to_string_lossy().into_owned();
        name.make_ascii_uppercase();
        if !name.ends_with(".META") {
            existing_hashes.insert(name);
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
                let mut candidates: Vec<(u64, u8, String, PathBuf)> = rd
                    .flatten()
                    .filter_map(|e| {
                        let ft = e.file_type().ok()?;
                        if !ft.is_file() && !ft.is_symlink() {
                            return None;
                        }
                        let fname = e.file_name().to_string_lossy().to_string();
                        let lower = fname.to_ascii_lowercase();
                        if lower.starts_with("preview")
                            && lower.ends_with(".bundle")
                            && !lower.starts_with("previewvideo_")
                        {
                            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                            // 일부 곡은 preview_*.bundle이 ~1KB 스텁이고 preview1_*.bundle에 실제 Texture2D가 들어 있다.
                            let pref = if lower.starts_with("preview_") { 0 } else { 1 };
                            Some((size, pref, lower, e.path()))
                        } else {
                            None
                        }
                    })
                    .collect();
                candidates.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
                candidates
                    .into_iter()
                    .next()
                    .map(|(_, _, _, p)| p.to_string_lossy().to_string())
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
                row: ListRow::default(),
            })
        })
        .collect();
    titles::apply(&mut songs, &aa_dir);

    // 숫자 ID부터 차례대로, `13a3`처럼 글자가 섞인 ID는 그 뒤에 둔다.
    songs.sort_by_cached_key(|s| (s.id.parse().unwrap_or(u64::MAX), s.id.to_ascii_lowercase()));

    Ok(songs)
}

pub fn load_chart(song_id: &str, slot: &ChartSlot) -> Result<ParsedChart, String> {
    let decrypted = crypto::decrypt_file(Path::new(&slot.encrypted_step_path))?;
    nx20_parser::parse(song_id, &slot.name, &decrypted)
}

pub fn extract_audio_bytes(audio_path: &Path) -> Result<(Vec<u8>, &'static str), String> {
    if !audio_path.is_file() {
        return Err(format!("오디오 파일이 없습니다: {}", audio_path.display()));
    }
    let dec = crypto::decrypt_file(audio_path)?;
    let ext = if dec.len() >= 4 && &dec[0..4] == b"OggS" {
        "ogg"
    } else if dec.len() >= 4 && &dec[0..4] == b"RIFF" {
        "wav"
    } else {
        "mp3"
    };
    Ok((dec, ext))
}

pub fn extract_cover_png(bundle_path: &Path) -> Result<Vec<u8>, String> {
    if !bundle_path.is_file() {
        return Err(format!("커버 번들이 없습니다: {}", bundle_path.display()));
    }
    let bundle = UnityBundle::open(bundle_path)?;
    let entry = bundle
        .main_assets_entry()
        .ok_or_else(|| "번들 내 메인 에셋 엔트리가 없습니다.".to_string())?;
    let bytes = bundle
        .entry_bytes(entry)
        .ok_or_else(|| "번들 메인 에셋 엔트리 범위가 손상되었습니다.".to_string())?;
    let sf = SerializedFile::parse(bytes)?;

    let mut chosen: Option<AssetValue> = None;
    let mut tex_count = 0usize;
    let mut last_err: Option<String> = None;
    for obj in sf.objects_of_class(CLASS_TEXTURE2D) {
        tex_count += 1;
        let val = match sf.read_object(obj) {
            Ok(v) => v,
            Err(e) => {
                last_err = Some(e);
                continue;
            }
        };
        let w = val.get("m_Width").and_then(AssetValue::as_i64).unwrap_or(0);
        let h = val.get("m_Height").and_then(AssetValue::as_i64).unwrap_or(0);
        if w > 0 && h > 0 {
            chosen = Some(val);
            break;
        }
    }

    let tex = chosen.ok_or_else(|| {
        format!(
            "유효한 Texture2D를 찾지 못했습니다 (후보 {tex_count}개{})",
            last_err
                .map(|e| format!(", 마지막 오류: {e}"))
                .unwrap_or_default()
        )
    })?;
    let width = usize::try_from(
        tex.get("m_Width")
            .and_then(AssetValue::as_i64)
            .ok_or("m_Width 누락")?,
    )
    .map_err(|_| "유효하지 않은 Texture2D 너비")?;
    let height = usize::try_from(
        tex.get("m_Height")
            .and_then(AssetValue::as_i64)
            .ok_or("m_Height 누락")?,
    )
    .map_err(|_| "유효하지 않은 Texture2D 높이")?;
    if width == 0 || height == 0 || width > MAX_TEXTURE_DIM || height > MAX_TEXTURE_DIM {
        return Err(format!("지원 범위를 벗어난 텍스처 크기: {width}x{height}"));
    }
    let fmt = i32::try_from(
        tex.get("m_TextureFormat")
            .and_then(AssetValue::as_i64)
            .ok_or("m_TextureFormat 누락")?,
    )
    .map_err(|_| "유효하지 않은 Texture2D 포맷")?;

    let img_bytes: &[u8] = match tex.get("image data").and_then(AssetValue::as_bytes) {
        Some(b) if !b.is_empty() => b,
        _ => tex
            .get("m_StreamData")
            .and_then(|sd| {
                let offset = sd.get("offset").and_then(AssetValue::as_u64).unwrap_or(0);
                let size = sd.get("size").and_then(AssetValue::as_u64).unwrap_or(0);
                let path = sd.get("path").and_then(AssetValue::as_str).unwrap_or("");
                if size > 0 {
                    bundle.find_resource_bytes(path, offset, size)
                } else {
                    None
                }
            })
            .unwrap_or(&[]),
    };
    if img_bytes.is_empty() {
        return Err("Texture2D 이미지 데이터가 비어 있습니다.".into());
    }

    let mut rgba = decode_unity_texture(img_bytes, width, height, fmt).ok_or_else(|| {
        format!(
            "텍스처 디코딩 실패 (format={fmt}, {width}x{height}, {}B)",
            img_bytes.len()
        )
    })?;
    encode_flipped_png(&mut rgba, width as u32, height as u32)
        .ok_or_else(|| format!("PNG 인코딩 실패 ({width}x{height})"))
}

pub fn cover_to_data_url(png_bytes: &[u8]) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
    format!("data:image/png;base64,{b64}")
}

fn alloc_u32_buf(count: usize) -> Option<Vec<u32>> {
    let mut buf = Vec::new();
    buf.try_reserve_exact(count).ok()?;
    buf.resize(count, 0);
    Some(buf)
}

fn decode_block_texture<E>(
    data: &[u8],
    w: usize,
    h: usize,
    block_w: usize,
    block_h: usize,
    bytes_per_block: usize,
    decoder: impl FnOnce(&[u8], usize, usize, &mut [u32]) -> Result<(), E>,
) -> Option<Vec<u8>> {
    // 손상된 큰 치수로 1GiB 버퍼 할당을 시도하기 전에 최소 압축 블록 바이트 수를 검증한다.
    let min_bytes = w
        .div_ceil(block_w)
        .checked_mul(h.div_ceil(block_h))?
        .checked_mul(bytes_per_block)?;
    if data.len() < min_bytes {
        return None;
    }
    let count = w.checked_mul(h)?;
    let mut buf = alloc_u32_buf(count)?;
    decoder(data, w, h, &mut buf).ok()?;
    u32_bgra_to_rgba(&buf)
}

fn u32_bgra_to_rgba(pixels: &[u32]) -> Option<Vec<u8>> {
    let byte_len = pixels.len().checked_mul(4)?;
    let mut out = Vec::new();
    out.try_reserve_exact(byte_len).ok()?;
    for &p in pixels {
        let b = (p & 0xFF) as u8;
        let g = ((p >> 8) & 0xFF) as u8;
        let r = ((p >> 16) & 0xFF) as u8;
        let a = ((p >> 24) & 0xFF) as u8;
        out.extend_from_slice(&[r, g, b, a]);
    }
    Some(out)
}

fn decode_unity_texture(data: &[u8], w: usize, h: usize, fmt: i32) -> Option<Vec<u8>> {
    let count = w.checked_mul(h)?;
    match fmt {
        // RGB24
        3 => {
            let byte_len = count.checked_mul(3)?;
            if data.len() < byte_len {
                return None;
            }
            let mut out = Vec::new();
            out.try_reserve_exact(count.checked_mul(4)?).ok()?;
            for chunk in data[..byte_len].as_chunks::<3>().0 {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            Some(out)
        }
        // RGBA32
        4 => {
            let byte_len = count.checked_mul(4)?;
            if data.len() < byte_len {
                return None;
            }
            Some(data[..byte_len].to_vec())
        }
        // ARGB32
        5 => {
            let byte_len = count.checked_mul(4)?;
            if data.len() < byte_len {
                return None;
            }
            let mut out = Vec::new();
            out.try_reserve_exact(byte_len).ok()?;
            for c in data[..byte_len].as_chunks::<4>().0 {
                out.extend_from_slice(&[c[1], c[2], c[3], c[0]]);
            }
            Some(out)
        }
        // BGRA32
        14 => {
            let byte_len = count.checked_mul(4)?;
            if data.len() < byte_len {
                return None;
            }
            let mut out = Vec::new();
            out.try_reserve_exact(byte_len).ok()?;
            for c in data[..byte_len].as_chunks::<4>().0 {
                out.extend_from_slice(&[c[2], c[1], c[0], c[3]]);
            }
            Some(out)
        }
        // DXT1 (BC1)
        10 => decode_block_texture(data, w, h, 4, 4, 8, texture2ddecoder::decode_bc1),
        // DXT5 (BC3)
        12 => decode_block_texture(data, w, h, 4, 4, 16, texture2ddecoder::decode_bc3),
        // BC7
        25 => decode_block_texture(data, w, h, 4, 4, 16, texture2ddecoder::decode_bc7),
        // ETC_RGB4
        34 => decode_block_texture(data, w, h, 4, 4, 8, texture2ddecoder::decode_etc1),
        // ETC2_RGB
        45 => decode_block_texture(data, w, h, 4, 4, 8, texture2ddecoder::decode_etc2_rgb),
        // ETC2_RGBA8
        47 => decode_block_texture(data, w, h, 4, 4, 16, texture2ddecoder::decode_etc2_rgba8),
        // ASTC_4x4 (48) / ASTC_6x6 (50) / ASTC_8x8 (52)
        48 => decode_block_texture(data, w, h, 4, 4, 16, texture2ddecoder::decode_astc_4_4),
        50 => decode_block_texture(data, w, h, 6, 6, 16, texture2ddecoder::decode_astc_6_6),
        52 => decode_block_texture(data, w, h, 8, 8, 16, texture2ddecoder::decode_astc_8_8),
        _ => None,
    }
}

fn encode_flipped_png(rgba: &mut [u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let row_bytes = (width as usize).checked_mul(4)?;
    let expected = row_bytes.checked_mul(height as usize)?;
    if rgba.len() < expected {
        return None;
    }
    let img = &mut rgba[..expected];
    let mut top = 0usize;
    let mut bottom = height as usize;
    while top + 1 < bottom {
        bottom -= 1;
        let (head, tail) = img.split_at_mut(bottom * row_bytes);
        head[top * row_bytes..(top + 1) * row_bytes].swap_with_slice(&mut tail[..row_bytes]);
        top += 1;
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(Cursor::new(&mut out), width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(img).ok()?;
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
    s = s.trim().trim_end_matches(['.', ' ']).to_string();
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
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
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

static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

/// 같은 디렉터리에 고유 임시 파일을 써서 `rename`으로 원자적 교체하고, 실패 시 임시 파일을 정리한다.
pub(crate) fn write_file_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let pid = std::process::id();

    let mut temp_path = None;
    let mut temp_file = None;
    let mut last_err = None;
    for _ in 0..32 {
        let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let cand = parent.join(format!(".{file_name}.{pid}.{seq}.tmp"));
        match OpenOptions::new().write(true).create_new(true).open(&cand) {
            Ok(f) => {
                temp_path = Some(cand);
                temp_file = Some(f);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                last_err = Some(e);
            }
            Err(e) => {
                return Err(format!("임시 파일 생성 실패 ({}): {e}", cand.display()));
            }
        }
    }
    let (Some(temp_path), Some(mut file)) = (temp_path, temp_file) else {
        return Err(format!(
            "임시 파일 생성 실패 ({}): {}",
            path.display(),
            last_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "고유 이름 확보 실패".to_string())
        ));
    };

    let write_res = file.write_all(bytes).and_then(|()| file.flush());
    drop(file);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&temp_path);
        return Err(format!("임시 파일 쓰기 실패 ({}): {e}", temp_path.display()));
    }
    if let Err(e) = fs::rename(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(format!("파일 교체 실패 ({}): {e}", path.display()));
    }
    Ok(())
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
            match extract_audio_bytes(Path::new(audio_path)) {
                Ok((bytes, ext)) => {
                    match write_file_atomic(&song_dir.join(format!("music.{ext}")), &bytes) {
                        Ok(_) => audio_saved = true,
                        Err(e) => errors.push(format!("오디오 저장 실패: {e}")),
                    }
                }
                Err(e) => errors.push(format!("오디오 추출 실패: {e}")),
            }
        }
    }

    if options.include_cover {
        if let Some(ref bundle_path) = song.cover_bundle_path {
            match extract_cover_png(Path::new(bundle_path)) {
                Ok(png_bytes) => match write_file_atomic(&song_dir.join("cover.png"), &png_bytes) {
                    Ok(_) => cover_saved = true,
                    Err(e) => errors.push(format!("커버 저장 실패: {e}")),
                },
                Err(e) => warnings.push(format!("커버 추출 실패: {e}")),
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
                    match write_file_atomic(&song_dir.join(&file_name), bms.text.as_bytes()) {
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
            "CON", "prn", "Aux", "nul", "CONIN$", "conout$", "COM1", "com5", "Com9", "LPT1",
            "lpt3", "LPT9",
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

    #[test]
    fn compressed_texture_rejects_short_data_before_allocating() {
        assert!(decode_unity_texture(&[0u8; 4], 4096, 4096, 10).is_none());
        assert!(decode_unity_texture(&[0u8; 4], 4096, 4096, 25).is_none());
        assert!(decode_unity_texture(&[0u8; 4], 4096, 4096, 48).is_none());
        assert!(decode_unity_texture(&[0u8; 4], 4096, 4096, 52).is_none());
    }

    #[test]
    fn write_file_atomic_creates_replaces_and_leaves_no_temp() {
        let dir = std::env::temp_dir().join(format!("piu-rise-atomic-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("sample.bms");

        write_file_atomic(&target, b"first").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"first");

        write_file_atomic(&target, b"second-content").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"second-content");

        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "남은 임시 파일: {leftovers:?}");
        fs::remove_dir_all(&dir).unwrap();
    }
}
