use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

use crate::models::ParsedChart;

const TICKS_PER_MEASURE: usize = 192;
const LANE_CHANNELS: [&str; 10] = ["16", "11", "12", "13", "14", "26", "21", "22", "23", "24"];

fn format_num(val: f64) -> String {
    let s = format!("{:.3}", val);
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a
}

fn gcd_all(arr: &[String]) -> usize {
    let mut g = TICKS_PER_MEASURE;
    for (i, item) in arr.iter().enumerate() {
        if item != "00" {
            g = gcd(g, i);
        }
    }
    g.max(1)
}

/// PUMP IT UP RISE NX20 파싱 결과를 `#BMSEDITER_PROFILE pump_it_up_rise` 규격(.bms)으로 변환한다.
pub fn to_bms(chart: &ParsedChart, title_override: Option<&str>) -> String {
    let mut sb = String::with_capacity(4096);
    let title = title_override.unwrap_or(&chart.song_id);

    let _ = writeln!(sb, "*---------------------- HEADER FIELD");
    let _ = writeln!(sb, "#PLAYER 1");
    let _ = writeln!(sb, "#TITLE {title} [{}]", chart.chart_name);
    let _ = writeln!(sb, "#SUBTITLE PUMP IT UP RISE");
    let _ = writeln!(sb, "#BPM {}", format_num(chart.initial_bpm));
    let _ = writeln!(sb, "#BMSEDITER_PROFILE pump_it_up_rise");
    let _ = writeln!(sb, "#WAV01 tap.wav");
    let _ = writeln!(sb, "#WAV02 hold_start.wav");
    let _ = writeln!(sb, "#WAV03 hold_end.wav");

    // 소수점 3자리 반올림 기준(milli-bpm 정수 키) 중복 제거
    let mut bpm_ids: HashMap<i64, String> = HashMap::new();
    let mut next_bpm_idx: usize = 1;
    for ev in chart.bpm_events.iter().skip(1) {
        let key = (ev.bpm * 1000.0).round() as i64;
        if bpm_ids.contains_key(&key) {
            continue;
        }
        let id = format!("{:02X}", next_bpm_idx);
        let rounded = (key as f64) / 1000.0;
        let _ = writeln!(sb, "#BPM{id} {}", format_num(rounded));
        bpm_ids.insert(key, id);
        next_bpm_idx += 1;
        if next_bpm_idx > 255 {
            break;
        }
    }

    sb.push('\n');
    let _ = writeln!(sb, "*---------------------- MAIN DATA FIELD");

    let mut events_by_measure: BTreeMap<(usize, String), Vec<String>> = BTreeMap::new();

    let mut place_event = |beat: f64, channel: &str, code: &str| {
        let b = beat.max(0.0);
        let mut measure = b.floor() as usize;
        let mut tick = ((b - (measure as f64)) * (TICKS_PER_MEASURE as f64)).round() as usize;
        if tick >= TICKS_PER_MEASURE {
            measure += 1;
            tick -= TICKS_PER_MEASURE;
        }
        let arr = events_by_measure
            .entry((measure, channel.to_string()))
            .or_insert_with(|| vec!["00".to_string(); TICKS_PER_MEASURE]);
        arr[tick] = code.to_string();
    };

    for ev in chart.bpm_events.iter().skip(1) {
        let key = (ev.bpm * 1000.0).round() as i64;
        if let Some(id) = bpm_ids.get(&key) {
            place_event(ev.measure_beat, "08", id);
        }
    }

    for note in &chart.notes {
        if note.lane_index < 0 || (note.lane_index as usize) >= LANE_CHANNELS.len() {
            continue;
        }
        let ch = LANE_CHANNELS[note.lane_index as usize];
        if note.is_hold() {
            place_event(note.measure_beat, ch, "02");
            place_event(note.end_measure_beat, ch, "03");
        } else {
            place_event(note.measure_beat, ch, "01");
        }
    }

    for ((measure, channel), arr) in &events_by_measure {
        let step = gcd_all(arr);
        let _ = write!(sb, "#{measure:03}{channel}:");
        let mut i = 0;
        while i < TICKS_PER_MEASURE {
            sb.push_str(&arr[i]);
            i += step;
        }
        sb.push('\n');
    }

    sb
}
