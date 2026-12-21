use std::collections::HashMap;
use std::fmt::Write;

use crate::models::{BpmEvent, ParsedChart, ParsedNote};

const MAX_LANES: i32 = 64;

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

    let mut bpm_events: Vec<BpmEvent> = Vec::new();
    let mut notes: Vec<ParsedNote> = Vec::new();
    let mut active_holds: HashMap<i32, (f64, f64)> = HashMap::new();
    let mut cur_measure_beat: f64 = 0.0;
    let mut last_bpm: f64 = -1.0;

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
            let _bm_flags = r.read_u8()?;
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
            let eff_bpl = if beat_per_line.is_finite() && beat_per_line > 0.0 {
                beat_per_line
            } else if n_beat_split > 0 {
                1.0 / (n_beat_split as f64)
            } else {
                0.25
            };
            let ms_per_line = 60000.0 / eff_bpm * eff_bpl;
            if !ms_per_line.is_finite() {
                return Err(format!(
                    "유효하지 않은 msPerLine 계산 결과입니다 (bpm={eff_bpm}, bpl={eff_bpl})"
                ));
            }

            if has_valid_bpm && (bpm - last_bpm).abs() > 0.001 {
                bpm_events.push(BpmEvent {
                    time_sec: ms_start / 1000.0,
                    measure_beat: cur_measure_beat,
                    bpm,
                });
                last_bpm = bpm;
            }

            let _ = writeln!(
                raw_sb,
                "Block {bi}.{di}: msStart={}, BPM={}, split={n_beat_split}, bpl={}, rows={n_rows}",
                fmt_trim(ms_start, 1),
                fmt_trim(bpm, 2),
                fmt_trim(eff_bpl, 3)
            );

            for row in 0..n_rows {
                if r.remaining() < 4 {
                    break;
                }
                let row_f = row as f64;
                let row_sec = (ms_start + row_f * ms_per_line) / 1000.0;
                let row_beat = cur_measure_beat + (row_f * eff_bpl) / 4.0;
                if !row_sec.is_finite() || !row_beat.is_finite() {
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

                    if typ == 0 {
                        continue;
                    }

                    if lng == 4 {
                        // LongStart
                        active_holds.insert(lane, (row_sec, row_beat));
                    } else if lng == 12 {
                        // LongEnd
                        if let Some((start_sec, start_beat)) = active_holds.remove(&lane) {
                            notes.push(ParsedNote {
                                time_sec: start_sec,
                                end_time_sec: row_sec,
                                measure_beat: start_beat,
                                end_measure_beat: row_beat,
                                lane_index: lane,
                            });
                        } else {
                            notes.push(ParsedNote {
                                time_sec: row_sec,
                                end_time_sec: row_sec,
                                measure_beat: row_beat,
                                end_measure_beat: row_beat,
                                lane_index: lane,
                            });
                        }
                    } else if lng == 8 {
                        // LongMiddle: 홀드 몸통은 스킵
                    } else {
                        // Tap
                        notes.push(ParsedNote {
                            time_sec: row_sec,
                            end_time_sec: row_sec,
                            measure_beat: row_beat,
                            end_measure_beat: row_beat,
                            lane_index: lane,
                        });
                    }
                }
            }

            let next_beat = cur_measure_beat + (n_rows as f64 * eff_bpl) / 4.0;
            if !next_beat.is_finite() {
                return Err("유효하지 않은 마디 누적값입니다.".into());
            }
            cur_measure_beat = next_beat;
        }
    }

    // 미종료 홀드는 단타로 마무리
    for (lane, (start_sec, start_beat)) in active_holds {
        notes.push(ParsedNote {
            time_sec: start_sec,
            end_time_sec: start_sec,
            measure_beat: start_beat,
            end_measure_beat: start_beat,
            lane_index: lane,
        });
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

    fn push_div(
        buf: &mut Vec<u8>,
        ms_start: f32,
        bpm: f32,
        bpl: f32,
        div_meta: &[(i32, i32)],
        rows: &[&[u8]],
    ) {
        for f in [ms_start, bpm, bpl, 0.0, 1.0] {
            buf.extend_from_slice(&f.to_le_bytes());
        }
        buf.extend_from_slice(&[4, 4, 0, 0]);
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

    fn make_nx20(n_lanes: i32, meta: &[(i32, i32)], divs: Vec<Vec<u8>>) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"NX20");
        for v in [2i32, n_lanes, 0, meta.len() as i32] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        for &(k, v) in meta {
            b.extend_from_slice(&k.to_le_bytes());
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&1i32.to_le_bytes()); // nBlocks
        b.extend_from_slice(&[0u8; 4]); // block_ht
        b.extend_from_slice(&0i32.to_le_bytes()); // unk
        b.extend_from_slice(&(divs.len() as i32).to_le_bytes()); // nDivs
        for d in divs {
            b.extend_from_slice(&d);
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
            1.0,
            &[(200, 1), (999, 42)],
            &[&[1, 0, 0, 0, 0], &[0, 0, 0, 0, 0], &[0, 0, 1, 0, 0]],
        );
        let mut d1 = Vec::new();
        push_div(&mut d1, 2500.0, 150.0, 0.5, &[(200, 3)], &[&[0, 1, 0, 0, 0]]);
        let data = make_nx20(5, &[(1, 100)], vec![d0, d1]);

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
        assert!(chart.raw_preview_text.contains("divMeta[0.1.0]: key=200, val=3"));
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
        assert!(parse("p", "S1", &make_nx20(5, &[], vec![trunc])).is_err());

        // 음수 row 수
        let mut neg_rows = Vec::new();
        for f in [0.0f32, 120.0, 1.0, 0.0, 1.0] {
            neg_rows.extend_from_slice(&f.to_le_bytes());
        }
        neg_rows.extend_from_slice(&[4, 4, 0, 0]);
        neg_rows.extend_from_slice(&0i32.to_le_bytes());
        neg_rows.extend_from_slice(&(-1i32).to_le_bytes());
        assert!(parse("p", "S1", &make_nx20(5, &[], vec![neg_rows])).is_err());

        // NaN msStart
        let mut nan_ms = Vec::new();
        push_div(&mut nan_ms, f32::NAN, 120.0, 1.0, &[], &[]);
        assert!(parse("p", "S1", &make_nx20(5, &[], vec![nan_ms])).is_err());

        // Infinity bpm / NaN beatPerLine은 안전 기본값/직전 BPM으로 폴백
        let mut inf_bpm = Vec::new();
        push_div(&mut inf_bpm, 0.0, f32::INFINITY, f32::NAN, &[], &[&[1, 0, 0, 0, 0]]);
        let chart = parse("p", "S1", &make_nx20(5, &[], vec![inf_bpm])).unwrap();
        assert_eq!(chart.initial_bpm, 120.0);
        assert!(chart.notes[0].time_sec.is_finite());

        // 극단적 finite f32 값도 f64 범위에서 비유한 값 없이 안전하게 파싱되는지 확인
        let mut extreme_finite = Vec::new();
        push_div(
            &mut extreme_finite,
            f32::MAX,
            f32::from_bits(1),
            f32::MAX,
            &[],
            &[&[0, 0, 0, 0, 0], &[1, 0, 0, 0, 0]],
        );
        let chart = parse("p", "S1", &make_nx20(5, &[], vec![extreme_finite])).unwrap();
        assert!(chart.notes[0].time_sec.is_finite());
        assert!(chart.notes[0].measure_beat.is_finite());

        // checked_add EOF 검사
        let mut r = LeReader::new(&[1, 2, 3]);
        assert!(r.read_bytes(usize::MAX).is_err());
    }
}
