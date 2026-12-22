//! NX20 스텝 파서. 시간 규칙은 게임의 `StepLoader.Load`·`CalcStepTotal`(ISIL, 빌드 27467199)에서 확인했다(2026-12-22).
//!
//! - 노트 시각 = msStart(절대 시각) + 줄 번호 × 60000 / (split × BPM). BeatPerLine은 화면 스크롤 값이라 시간에 쓰지 않는다.
//! - bmFlags의 bSkip(2) 블록은 시간이 흐르지 않는다(모든 줄이 msStart).
//! - bNeedCheck(0x40)가 없는 노트는 판정하지 않는 장식, 종류 1은 아이템, 2는 특수 칸이라 노트로 내보내지 않는다.
//! - division이 여러 개면 기본으로 고르는 첫 번째만 쓴다.

use std::collections::BTreeMap;
use std::fmt::Write;

use crate::models::{BpmEvent, ParsedChart, ParsedNote};
use crate::step_timeline::StepTimeline;

const MAX_LANES: i32 = 64;
const SKIP_FLAG: u8 = 0x02;
const NORMAL_TYPE: u8 = 3;
const NEED_CHECK_BIT: u8 = 0x40;

struct Block {
    start_ms: f64,
    bpm: f64,
    ms_per_line: f64,
    pos_per_line: f64,
    rows: i32,
    is_skip: bool,
}

#[derive(Clone, Copy)]
struct Cell {
    block: usize,
    row: i32,
    ms: f64,
}

struct ActiveHold {
    start: Cell,
    is_judged: bool,
}

struct LeReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> LeReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.data.len())
            .ok_or_else(|| {
                format!(
                    "NX20 EOF: pos={} need={} len={}",
                    self.pos,
                    n,
                    self.data.len()
                )
            })?;
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_i32(&mut self) -> Result<i32, String> {
        let b = self.read_bytes(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_u32(&mut self) -> Result<u32, String> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.read_u32()?))
    }
}

fn fmt_trim(val: f64, decimals: usize) -> String {
    let s = format!("{:.prec$}", val, prec = decimals);
    if s.contains('.') {
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        if trimmed == "-0" {
            "0".to_string()
        } else {
            trimmed.to_string()
        }
    } else {
        s
    }
}

pub fn parse(song_id: &str, chart_name: &str, data: &[u8]) -> Result<ParsedChart, String> {
    if data.len() < 24 || &data[0..4] != b"NX20" {
        return Err("유효한 NX20 스텝 파일이 아닙니다.".into());
    }

    let mut r = LeReader::new(data);
    let _magic = r.read_bytes(4)?;
    let version = r.read_i32()?;
    let n_lanes = r.read_i32()?;
    if n_lanes <= 0 || n_lanes > MAX_LANES {
        return Err(format!("유효하지 않은 레인 수입니다: {n_lanes}"));
    }
    let _unk1 = r.read_i32()?;
    let n_meta = r.read_i32()?;
    if n_meta < 0
        || (n_meta as usize)
            .checked_mul(8)
            .is_none_or(|need| need > r.remaining())
    {
        return Err(format!("유효하지 않은 메타데이터 개수입니다: {n_meta}"));
    }

    let mut raw_sb = String::new();
    let _ = writeln!(raw_sb, "NX20 v{version} | Lanes={n_lanes} | Meta={n_meta}");
    for i in 0..n_meta {
        let k = r.read_i32()?;
        let v = r.read_i32()?;
        let _ = writeln!(raw_sb, "  meta[{i}]: key={k}, val={v}");
    }

    if r.remaining() < 4 {
        return Err("NX20 블록 헤더가 손상되었습니다.".into());
    }
    let n_blocks = r.read_i32()?;
    if n_blocks < 0 {
        return Err(format!("유효하지 않은 블록 수입니다: {n_blocks}"));
    }
    let _ = writeln!(raw_sb, "Blocks: {n_blocks}");

    let mut blocks: Vec<Block> = Vec::new();
    let mut cells: Vec<(Cell, Cell, i32)> = Vec::new();
    let mut active_holds: BTreeMap<i32, ActiveHold> = BTreeMap::new();
    let mut last_bpm: f64 = -1.0;
    let (mut decorations, mut items) = (0usize, 0usize);

    for bi in 0..n_blocks {
        if r.remaining() < 12 {
            break;
        }
        let _block_ht = r.read_bytes(4)?;
        let _unk = r.read_i32()?;
        let n_divs = r.read_i32()?;
        if n_divs < 0 {
            return Err(format!("유효하지 않은 division 수입니다: {n_divs}"));
        }

        for di in 0..n_divs {
            if r.remaining() < 32 {
                break;
            }
            let ms_start = r.read_f32()? as f64;
            let bpm = r.read_f32()? as f64;
            let beat_per_line = r.read_f32()? as f64;
            let _ms_gap = r.read_f32()?;
            let _speed = r.read_f32()?;
            let n_beat_split = r.read_u8()?;
            let _n_beat_per_measure = r.read_u8()?;
            let bm_flags = r.read_u8()?;
            let _reserved = r.read_u8()?;

            // division 메타데이터 개수(nDivMeta)만큼 8바이트 (key, val) 쌍을 건너뛴다.
            let n_div_meta = r.read_i32()?;
            if n_div_meta < 0
                || (n_div_meta as usize)
                    .checked_mul(8)
                    .is_none_or(|need| need > r.remaining())
            {
                return Err(format!(
                    "유효하지 않은 division 메타데이터 개수입니다: {n_div_meta}"
                ));
            }
            for ei in 0..n_div_meta {
                let ek = r.read_i32()?;
                let ev = r.read_i32()?;
                let _ = writeln!(raw_sb, "  divMeta[{bi}.{di}.{ei}]: key={ek}, val={ev}");
            }

            if r.remaining() < 4 {
                return Err("NX20 division row 헤더가 손상되었습니다.".into());
            }
            let n_rows = r.read_i32()?;
            if n_rows < 0 {
                return Err(format!("유효하지 않은 row 수입니다: {n_rows}"));
            }
            if !ms_start.is_finite() {
                return Err(format!("유효하지 않은 msStart 값입니다: {ms_start}"));
            }

            let has_valid_bpm = bpm.is_finite() && bpm > 0.0;
            let eff_bpm = if has_valid_bpm {
                bpm
            } else if last_bpm > 0.0 {
                last_bpm
            } else {
                120.0
            };
            let lines_per_beat = if n_beat_split > 0 {
                n_beat_split as f64
            } else if beat_per_line.is_finite() && beat_per_line > 0.0 {
                1.0 / beat_per_line
            } else {
                4.0
            };
            let is_skip = bm_flags & SKIP_FLAG != 0;
            let ms_per_line = if is_skip {
                0.0
            } else {
                60000.0 / (lines_per_beat * eff_bpm)
            };
            if !ms_per_line.is_finite() {
                return Err(format!(
                    "유효하지 않은 msPerLine 계산 결과입니다 (bpm={eff_bpm}, split={n_beat_split})"
                ));
            }
            if has_valid_bpm {
                last_bpm = bpm;
            }

            let is_played = di == 0;
            let block_index = blocks.len();
            if is_played {
                blocks.push(Block {
                    start_ms: ms_start,
                    bpm: eff_bpm,
                    ms_per_line,
                    pos_per_line: 1.0 / (lines_per_beat * 4.0),
                    rows: n_rows,
                    is_skip: is_skip || ms_per_line <= 0.0,
                });
            }

            let _ = writeln!(
                raw_sb,
                "Block {bi}.{di}: msStart={}, BPM={}, split={n_beat_split}, bpl={}, rows={n_rows}{}{}",
                fmt_trim(ms_start, 1),
                fmt_trim(bpm, 2),
                fmt_trim(beat_per_line, 3),
                if is_skip { ", skip" } else { "" },
                if is_played { "" } else { ", 사용 안 함" }
            );

            for row in 0..n_rows {
                if r.remaining() < 4 {
                    break;
                }
                let cell = Cell {
                    block: block_index,
                    row,
                    ms: ms_start + row as f64 * ms_per_line,
                };
                if !cell.ms.is_finite() {
                    return Err(format!(
                        "유효하지 않은 노트 시간 계산 결과입니다 (row={row}, msStart={ms_start}, msPerLine={ms_per_line})"
                    ));
                }

                let first = r.read_u32()?;
                if (first & 0xFF) == 0x80 {
                    continue; // 빈 줄 RLE
                }

                for lane in 0..n_lanes {
                    if lane > 0 && r.remaining() < 4 {
                        break;
                    }
                    let w = if lane == 0 { first } else { r.read_u32()? };
                    let attr = (w & 0xFF) as u8;
                    let typ = attr & 0x03;
                    let lng = attr & 0x0C;

                    if typ == 0 || !is_played {
                        continue;
                    }
                    if typ != NORMAL_TYPE {
                        items += 1;
                        continue;
                    }

                    let is_judged = attr & NEED_CHECK_BIT != 0;
                    if lng == 4 {
                        // LongStart
                        active_holds.insert(
                            lane,
                            ActiveHold {
                                start: cell,
                                is_judged,
                            },
                        );
                    } else if lng == 8 {
                        // LongMiddle: 몸통은 판정 여부만 본다
                        if let Some(hold) = active_holds.get_mut(&lane) {
                            hold.is_judged |= is_judged;
                        }
                    } else if lng == 12 {
                        // LongEnd
                        let hold = active_holds.remove(&lane);
                        if is_judged || hold.as_ref().is_some_and(|h| h.is_judged) {
                            cells.push((hold.map_or(cell, |h| h.start), cell, lane));
                        } else {
                            decorations += 1;
                        }
                    } else if is_judged {
                        // Tap
                        cells.push((cell, cell, lane));
                    } else {
                        decorations += 1;
                    }
                }
            }
        }
    }

    // 미종료 홀드는 단타로 마무리
    for (lane, hold) in active_holds {
        if hold.is_judged {
            cells.push((hold.start, hold.start, lane));
        } else {
            decorations += 1;
        }
    }

    // 마지막 노트 뒤의 블록(곡이 끝난 뒤에 숨겨 둔 장식 등)은 시간표에 넣지 않는다
    let last_note_ms = if cells.is_empty() {
        f64::INFINITY
    } else {
        cells
            .iter()
            .map(|(start, end, _)| start.ms.max(end.ms))
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let mut timeline = StepTimeline::default();
    for (i, b) in blocks.iter().enumerate() {
        if !b.is_skip && b.rows > 0 && b.start_ms <= last_note_ms {
            timeline.append(i, b.start_ms, b.bpm, b.ms_per_line, b.pos_per_line, b.rows);
        }
    }

    let mut notes: Vec<ParsedNote> = Vec::with_capacity(cells.len());
    for (start, end, lane) in cells {
        let end_ms = start.ms.max(end.ms);
        notes.push(ParsedNote {
            time_sec: start.ms / 1000.0,
            end_time_sec: end_ms / 1000.0,
            measure_beat: timeline.position_of(start.block, start.row, start.ms),
            end_measure_beat: timeline.position_of(end.block, end.row, end_ms),
            lane_index: lane,
        });
    }

    let mut bpm_events: Vec<BpmEvent> = Vec::new();
    for k in timeline.knots() {
        if bpm_events
            .last()
            .is_none_or(|last| (k.bpm - last.bpm).abs() > 0.0005)
        {
            bpm_events.push(BpmEvent {
                time_sec: k.ms / 1000.0,
                measure_beat: k.pos,
                bpm: k.bpm,
            });
        }
    }

    notes.sort_by(|a, b| {
        a.time_sec
            .total_cmp(&b.time_sec)
            .then_with(|| a.lane_index.cmp(&b.lane_index))
    });

    if bpm_events.is_empty() {
        bpm_events.push(BpmEvent {
            time_sec: 0.0,
            measure_beat: 0.0,
            bpm: 120.0,
        });
    }

    let duration_sec = notes
        .iter()
        .map(|n| n.time_sec.max(n.end_time_sec))
        .fold(0.0_f64, f64::max);

    let tap_count = notes.iter().filter(|n| !n.is_hold()).count();
    let hold_count = notes.iter().filter(|n| n.is_hold()).count();
    if decorations > 0 || items > 0 {
        let _ = writeln!(
            raw_sb,
            "내보내지 않음: 판정 없는 장식 {decorations}개, 아이템·특수 칸 {items}개"
        );
    }
    let _ = writeln!(
        raw_sb,
        "Total Notes: {} (Tap={tap_count}, Hold={hold_count}), Duration={:.1}s",
        notes.len(),
        duration_sec
    );

    Ok(ParsedChart {
        song_id: song_id.to_string(),
        chart_name: chart_name.to_string(),
        lane_count: n_lanes,
        initial_bpm: bpm_events[0].bpm,
        duration_sec,
        notes,
        bpm_events,
        raw_preview_text: raw_sb,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bms_exporter::{chart_seconds_at, to_bms_report};

    const TAP: u8 = 0x43;
    const HOLD_START: u8 = 0x47;
    const HOLD_MIDDLE: u8 = 0x4B;
    const HOLD_END: u8 = 0x4F;
    const DECO_TAP: u8 = 0x23;
    const DECO_START: u8 = 0x27;
    const DECO_MIDDLE: u8 = 0x2B;
    const DECO_END: u8 = 0x2F;
    const ITEM: u8 = 0x41;

    #[allow(clippy::too_many_arguments)]
    fn push_div(
        buf: &mut Vec<u8>,
        ms_start: f32,
        bpm: f32,
        split: u8,
        bpl: f32,
        flags: u8,
        div_meta: &[(i32, i32)],
        rows: &[&[u8]],
    ) {
        for f in [ms_start, bpm, bpl, 0.0, 1.0] {
            buf.extend_from_slice(&f.to_le_bytes());
        }
        buf.extend_from_slice(&[split, 4, flags, 0]);
        buf.extend_from_slice(&(div_meta.len() as i32).to_le_bytes());
        for &(k, v) in div_meta {
            buf.extend_from_slice(&k.to_le_bytes());
            buf.extend_from_slice(&v.to_le_bytes());
        }
        buf.extend_from_slice(&(rows.len() as i32).to_le_bytes());
        for row in rows {
            if row.iter().all(|&a| a == 0) {
                buf.extend_from_slice(&0x80u32.to_le_bytes());
            } else {
                for &a in *row {
                    buf.extend_from_slice(&(a as u32).to_le_bytes());
                }
            }
        }
    }

    /// blocks = 블록별 division 목록
    fn make_nx20(n_lanes: i32, meta: &[(i32, i32)], blocks: Vec<Vec<Vec<u8>>>) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"NX20");
        for v in [2i32, n_lanes, 0, meta.len() as i32] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        for &(k, v) in meta {
            b.extend_from_slice(&k.to_le_bytes());
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&(blocks.len() as i32).to_le_bytes()); // nBlocks
        for divs in blocks {
            b.extend_from_slice(&[0u8; 4]); // block_ht
            b.extend_from_slice(&0i32.to_le_bytes()); // unk
            b.extend_from_slice(&(divs.len() as i32).to_le_bytes()); // nDivs
            for d in divs {
                b.extend_from_slice(&d);
            }
        }
        b
    }

    #[test]
    fn div_meta_pairs_are_skipped_without_misaligning_rows() {
        let mut d0 = Vec::new();
        push_div(
            &mut d0,
            1000.0,
            120.0,
            1,
            1.0,
            0,
            &[(200, 1), (999, 42)],
            &[&[TAP, 0, 0, 0, 0], &[0, 0, 0, 0, 0], &[0, 0, TAP, 0, 0]],
        );
        let mut d1 = Vec::new();
        push_div(
            &mut d1,
            2500.0,
            150.0,
            2,
            0.5,
            0,
            &[(200, 3)],
            &[&[0, TAP, 0, 0, 0]],
        );
        let data = make_nx20(5, &[(1, 100)], vec![vec![d0], vec![d1]]);

        let chart = parse("18a1", "HalfDouble_24", &data).expect("divMeta 포함 NX20 파싱");
        assert_eq!(chart.notes.len(), 3);
        assert_eq!(chart.notes[0].lane_index, 0);
        assert!((chart.notes[0].time_sec - 1.0).abs() < 1e-6);
        assert_eq!(chart.notes[1].lane_index, 2);
        assert!((chart.notes[1].time_sec - 2.0).abs() < 1e-6);
        assert_eq!(chart.notes[2].lane_index, 1);
        assert!((chart.notes[2].time_sec - 2.5).abs() < 1e-6);
        assert_eq!(chart.bpm_events.len(), 2);
        assert!(chart.raw_preview_text.contains("divMeta[0.0.0]: key=200, val=1"));
        assert!(chart.raw_preview_text.contains("divMeta[0.0.1]: key=999, val=42"));
        assert!(chart.raw_preview_text.contains("divMeta[1.0.0]: key=200, val=3"));
    }

    #[test]
    fn rejects_invalid_counts_and_non_finite_values() {
        // 잘못된 레인 수
        assert!(parse("p", "S1", &make_nx20(0, &[], vec![])).is_err());
        assert!(parse("p", "S1", &make_nx20(-1, &[], vec![])).is_err());
        assert!(parse("p", "S1", &make_nx20(65, &[], vec![])).is_err());

        // 잘린 divMeta
        let mut trunc = Vec::new();
        for f in [0.0f32, 120.0, 1.0, 0.0, 1.0] {
            trunc.extend_from_slice(&f.to_le_bytes());
        }
        trunc.extend_from_slice(&[4, 4, 0, 0]);
        trunc.extend_from_slice(&5i32.to_le_bytes()); // nDivMeta=5인데 데이터 없음
        trunc.extend_from_slice(&0i32.to_le_bytes());
        assert!(parse("p", "S1", &make_nx20(5, &[], vec![vec![trunc]])).is_err());

        // 음수 row 수
        let mut neg_rows = Vec::new();
        for f in [0.0f32, 120.0, 1.0, 0.0, 1.0] {
            neg_rows.extend_from_slice(&f.to_le_bytes());
        }
        neg_rows.extend_from_slice(&[4, 4, 0, 0]);
        neg_rows.extend_from_slice(&0i32.to_le_bytes());
        neg_rows.extend_from_slice(&(-1i32).to_le_bytes());
        assert!(parse("p", "S1", &make_nx20(5, &[], vec![vec![neg_rows]])).is_err());

        // NaN msStart
        let mut nan_ms = Vec::new();
        push_div(&mut nan_ms, f32::NAN, 120.0, 1, 1.0, 0, &[], &[]);
        assert!(parse("p", "S1", &make_nx20(5, &[], vec![vec![nan_ms]])).is_err());

        // Infinity bpm / NaN beatPerLine은 안전 기본값/직전 BPM으로 폴백
        let mut inf_bpm = Vec::new();
        push_div(
            &mut inf_bpm,
            0.0,
            f32::INFINITY,
            0,
            f32::NAN,
            0,
            &[],
            &[&[TAP, 0, 0, 0, 0]],
        );
        let chart = parse("p", "S1", &make_nx20(5, &[], vec![vec![inf_bpm]])).unwrap();
        assert_eq!(chart.initial_bpm, 120.0);
        assert!(chart.notes[0].time_sec.is_finite());

        // 극단적 finite f32 값도 f64 범위에서 비유한 값 없이 안전하게 파싱되는지 확인
        let mut extreme_finite = Vec::new();
        push_div(
            &mut extreme_finite,
            f32::MAX,
            f32::from_bits(1),
            4,
            f32::MAX,
            0,
            &[],
            &[&[0, 0, 0, 0, 0], &[TAP, 0, 0, 0, 0]],
        );
        let chart = parse("p", "S1", &make_nx20(5, &[], vec![vec![extreme_finite]])).unwrap();
        assert!(chart.notes[0].time_sec.is_finite());
        assert!(chart.notes[0].measure_beat.is_finite());

        // checked_add EOF 검사
        let mut r = LeReader::new(&[1, 2, 3]);
        assert!(r.read_bytes(usize::MAX).is_err());
    }

    // ---- timing_*: .NET판 Nx20TimingTests.cs와 같은 값 ----

    struct Div<'a> {
        ms: f32,
        bpm: f32,
        split: u8,
        bpl: Option<f32>,
        flags: u8,
        lane0: &'a [u8],
    }

    fn div(ms: f32, bpm: f32, split: u8, lane0: &[u8]) -> Div<'_> {
        Div {
            ms,
            bpm,
            split,
            bpl: None,
            flags: 0,
            lane0,
        }
    }

    fn parse_blocks(blocks: Vec<Vec<Div>>) -> ParsedChart {
        let blocks = blocks
            .into_iter()
            .map(|divs| {
                divs.into_iter()
                    .map(|d| {
                        let rows: Vec<[u8; 5]> = d.lane0.iter().map(|&a| [a, 0, 0, 0, 0]).collect();
                        let rows: Vec<&[u8]> = rows.iter().map(|r| r.as_slice()).collect();
                        let mut buf = Vec::new();
                        let bpl = d.bpl.unwrap_or(1.0 / d.split as f32);
                        push_div(&mut buf, d.ms, d.bpm, d.split, bpl, d.flags, &[], &rows);
                        buf
                    })
                    .collect()
            })
            .collect();
        parse("1001", "S10", &make_nx20(5, &[], blocks)).unwrap()
    }

    fn beats(chart: &ParsedChart) -> Vec<f64> {
        chart.notes.iter().map(|n| n.measure_beat).collect()
    }

    fn secs(chart: &ParsedChart) -> Vec<f64> {
        let round = |v: f64| (v * 10000.0).round() / 10000.0;
        chart.notes.iter().map(|n| round(n.time_sec)).collect()
    }

    fn round3(v: f64) -> f64 {
        (v * 1000.0).round() / 1000.0
    }

    /// 뽑은 BMS로 다시 계산한 시각이 게임 시각과 1.5ms 안에서 같은지 본다.
    fn assert_round_trip(chart: &ParsedChart) {
        let out = to_bms_report(chart, None);
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
        let first = chart.bpm_events[0].time_sec;
        let changes: Vec<(f64, f64)> = chart
            .bpm_events
            .iter()
            .skip(1)
            .map(|e| (e.measure_beat, round3(e.bpm)))
            .collect();
        for n in &chart.notes {
            let sec = first + chart_seconds_at(n.measure_beat, round3(chart.initial_bpm), &changes);
            assert!(
                (sec - n.time_sec).abs() < 0.0015,
                "{} != {}",
                sec,
                n.time_sec
            );
        }
    }

    #[test]
    fn timing_rest_between_blocks_is_kept() {
        let chart = parse_blocks(vec![
            vec![div(32.0, 100.0, 4, &[TAP, 0, 0, 0])],
            vec![div(2882.0, 100.0, 4, &[TAP])],
        ]);
        assert_eq!(beats(&chart), [0.0, 0.25 + 3.75 / 4.0]);
        assert_eq!(chart.bpm_events.len(), 1);
        assert_round_trip(&chart);
    }

    #[test]
    fn timing_odd_rest_is_absorbed_by_bpm() {
        let chart = parse_blocks(vec![
            vec![div(0.0, 120.0, 4, &[TAP, 0, 0, 0])],
            vec![div(817.0, 120.0, 4, &[TAP, 0, TAP, 0])],
            vec![div(1317.0, 150.0, 4, &[TAP])],
        ]);
        for b in beats(&chart) {
            assert!((b * 48.0 - (b * 48.0).round()).abs() < 1e-6);
        }
        assert_round_trip(&chart);
    }

    #[test]
    fn timing_skip_block_takes_no_time() {
        let mut skip = div(500.0, 120.0, 4, &[0, 0, 0, TAP]);
        skip.flags = 3;
        let chart = parse_blocks(vec![
            vec![div(0.0, 120.0, 4, &[TAP, 0, 0, 0])],
            vec![skip],
            vec![div(500.0, 120.0, 4, &[0, TAP])],
        ]);
        assert_eq!(secs(&chart), [0.0, 0.5, 0.625]);
        assert_eq!(beats(&chart), [0.0, 0.25, 0.3125]);
        assert_round_trip(&chart);
    }

    #[test]
    fn timing_row_time_uses_split_not_beat_per_line() {
        let mut first = div(0.0, 205.0, 10, &[TAP, TAP]);
        first.bpl = Some(0.0);
        let chart = parse_blocks(vec![vec![first], vec![div(58.5366, 205.0, 10, &[TAP])]]);
        assert!((chart.notes[1].time_sec * 1000.0 - 29.268).abs() < 0.01);
        assert_round_trip(&chart);
    }

    #[test]
    fn timing_overlapping_and_rewinding_blocks_keep_their_times() {
        let chart = parse_blocks(vec![
            vec![div(0.0, 120.0, 4, &[TAP, 0, 0, 0, TAP, 0, 0, TAP])],
            vec![div(500.0, 60.0, 4, &[TAP, TAP, 0, 0])],
            vec![div(400.0, 120.0, 4, &[0, 0, TAP, 0])],
        ]);
        assert_eq!(secs(&chart), [0.0, 0.5, 0.5, 0.65, 0.75, 0.875]);
        assert_round_trip(&chart);
    }

    #[test]
    fn timing_block_starts_are_on_the_bms_grid() {
        let mut blocks = Vec::new();
        let mut ms = 0.0f64;
        for _ in 0..20 {
            blocks.push(vec![div(ms as f32, 360.0, 4, &[TAP])]);
            ms += 60000.0 / 360.0 / 4.0;
            blocks.push(vec![div(ms as f32, 11.25, 128, &[0])]);
            ms += 60000.0 / 11.25 / 128.0;
        }
        blocks.push(vec![div(ms as f32, 180.0, 8, &[TAP, 0, TAP])]);
        let chart = parse_blocks(blocks);
        for e in &chart.bpm_events {
            let cell = e.measure_beat * 768.0;
            assert!((cell - cell.round()).abs() < 1e-6, "{cell}");
        }
        assert_round_trip(&chart);
    }

    #[test]
    fn decorations_and_items_are_not_notes() {
        let chart = parse_blocks(vec![vec![div(
            0.0,
            120.0,
            4,
            &[
                DECO_TAP,
                TAP,
                ITEM,
                DECO_START,
                DECO_MIDDLE,
                DECO_END,
                HOLD_START,
                HOLD_MIDDLE,
                HOLD_END,
            ],
        )]]);
        assert_eq!(secs(&chart), [0.125, 0.75]);
        assert!((chart.notes[1].end_time_sec - 1.0).abs() < 1e-6);
        assert!(chart
            .raw_preview_text
            .contains("판정 없는 장식 2개, 아이템·특수 칸 1개"));

        // 머리만 판정하지 않는 홀드는 몸통을 판정하므로 남긴다
        let chart = parse_blocks(vec![vec![div(
            0.0,
            120.0,
            4,
            &[DECO_START, HOLD_MIDDLE, HOLD_END],
        )]]);
        assert_eq!(chart.notes.len(), 1);
    }

    #[test]
    fn only_the_first_division_is_played() {
        let chart = parse_blocks(vec![
            vec![
                div(0.0, 120.0, 4, &[TAP, 0, 0, 0]),
                div(0.0, 120.0, 4, &[TAP, TAP, TAP, TAP]),
            ],
            vec![div(500.0, 120.0, 4, &[TAP])],
        ]);
        assert_eq!(beats(&chart), [0.0, 0.25]);
    }

    #[test]
    fn blocks_after_the_last_note_are_ignored() {
        let chart = parse_blocks(vec![
            vec![div(0.0, 120.0, 4, &[TAP, TAP])],
            vec![div(100250.0, 240.0, 4, &[DECO_TAP])],
        ]);
        assert_eq!(chart.bpm_events.len(), 1);
        assert!((chart.duration_sec - 0.125).abs() < 1e-6);
    }
}
