use std::collections::HashMap;
use std::fmt::Write;

use crate::models::{BpmEvent, ParsedChart, ParsedNote};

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
        if self.pos + n > self.data.len() {
            return Err(format!(
                "NX20 EOF: pos={} need={} len={}",
                self.pos,
                n,
                self.data.len()
            ));
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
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
    let _unk1 = r.read_i32()?;
    let n_meta = r.read_i32()?;

    let mut raw_sb = String::new();
    let _ = writeln!(raw_sb, "NX20 v{version} | Lanes={n_lanes} | Meta={n_meta}");
    for i in 0..n_meta.max(0) {
        let k = r.read_i32()?;
        let v = r.read_i32()?;
        let _ = writeln!(raw_sb, "  meta[{i}]: key={k}, val={v}");
    }

    let n_blocks = r.read_i32()?;
    let _ = writeln!(raw_sb, "Blocks: {n_blocks}");

    let mut bpm_events: Vec<BpmEvent> = Vec::new();
    let mut notes: Vec<ParsedNote> = Vec::new();
    let mut active_holds: HashMap<i32, (f64, f64)> = HashMap::new();
    let mut cur_measure_beat: f64 = 0.0;
    let mut last_bpm: f64 = -1.0;

    for bi in 0..n_blocks.max(0) {
        if r.remaining() < 12 {
            break;
        }
        let _block_ht = r.read_bytes(4)?;
        let _unk = r.read_i32()?;
        let n_divs = r.read_i32()?;

        for di in 0..n_divs.max(0) {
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

            let _n_note_offset = r.read_i32()?;
            let n_rows = r.read_i32()?;

            let eff_bpm = if bpm > 0.0 {
                bpm
            } else if last_bpm > 0.0 {
                last_bpm
            } else {
                120.0
            };
            let eff_bpl = if beat_per_line > 0.0 {
                beat_per_line
            } else if n_beat_split > 0 {
                1.0 / (n_beat_split as f64)
            } else {
                0.25
            };
            let ms_per_line = 60000.0 / eff_bpm * eff_bpl;

            if bpm > 0.0 && (bpm - last_bpm).abs() > 0.001 {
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

            for row in 0..n_rows.max(0) {
                if r.remaining() < 4 {
                    break;
                }
                let row_f = row as f64;
                let row_sec = (ms_start + row_f * ms_per_line) / 1000.0;
                let row_beat = cur_measure_beat + (row_f * eff_bpl) / 4.0;

                let first = r.read_u32()?;
                if (first & 0xFF) == 0x80 {
                    continue; // 빈 줄 RLE
                }

                for lane in 0..n_lanes.max(0) {
                    let w = if lane == 0 {
                        first
                    } else if r.remaining() >= 4 {
                        r.read_u32()?
                    } else {
                        0u32
                    };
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

            cur_measure_beat += (n_rows.max(0) as f64 * eff_bpl) / 4.0;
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
