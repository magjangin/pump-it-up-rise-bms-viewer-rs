//! NX20 블록(절대 시작 시각을 가진 구간)을 BMS가 표현할 수 있는 "마디 위치 + BPM" 시간표로 이어 붙인다.
//!
//! - 블록 시작은 항상 BMS 격자(1/768마디) 위에 둔다. BPM 변경이 격자에서 밀리면 뒤가 모두 어긋난다.
//! - 앞 블록이 끝난 뒤 쉬는 시간(msGap)은 1/48마디 단위의 빈 박자로 바꾼다.
//! - 앞 블록이 끝나기 전에 시작하는 블록(겹침·되감기)은 시작 시각에서 앞 구간을 잘라 잇는다.
//! - 격자에 맞추느라 생긴 오차는 그 구간의 BPM으로 흡수한다. 1ms 이하는 고치지 않고 다음 이음새로 넘긴다
//!   (시계는 BMS로 다시 읽은 시각 기준이라 쌓이지 않는다).
//!
//! .NET판 `Parsers/StepTimeline.cs`와 같은 계산이어야 한다.

use std::collections::HashMap;

const SEAM_TOLERANCE_MS: f64 = 1.0;
const REST_GRID: f64 = 48.0;
const FINE_GRID: f64 = 768.0;
const MS_PER_MEASURE: f64 = 240_000.0;

/// `ms`: BMS로 다시 읽었을 때의 시각, `pos`: 마디 위치, `bpm`: 여기부터의 BPM.
#[derive(Clone, Copy, Debug)]
pub struct Knot {
    pub ms: f64,
    pub pos: f64,
    pub bpm: f64,
}

#[derive(Clone, Copy)]
struct Placed {
    start_ms: f64,
    pos: f64,
    bpm: f64,
    ms_per_line: f64,
    pos_per_line: f64,
    rows: i32,
    until_ms: f64,
}

impl Placed {
    fn row_ms(&self, row: f64) -> f64 {
        self.start_ms + row * self.ms_per_line
    }

    fn row_pos(&self, row: f64) -> f64 {
        self.pos + row * self.pos_per_line
    }
}

#[derive(Default)]
pub struct StepTimeline {
    knots: Vec<Knot>,
    placed: HashMap<usize, Placed>,
    tail: Option<usize>,
}

impl StepTimeline {
    pub fn knots(&self) -> &[Knot] {
        &self.knots
    }

    /// 시간이 흐르는 블록을 파일에 적힌 순서대로 잇는다. 건너뛰기 블록은 넣지 않는다.
    pub fn append(
        &mut self,
        block_index: usize,
        start_ms: f64,
        bpm: f64,
        ms_per_line: f64,
        pos_per_line: f64,
        rows: i32,
    ) {
        let (mut clock, mut pos) = (start_ms, 0.0);
        let tail = self.tail.map(|i| (i, self.placed[&i]));
        match tail {
            Some((tail_index, tail)) if start_ms > tail.start_ms + SEAM_TOLERANCE_MS => {
                (clock, pos) = self.join_after(&tail, start_ms);
                if let Some(p) = self.placed.get_mut(&tail_index) {
                    p.until_ms = start_ms - SEAM_TOLERANCE_MS;
                }
            }
            Some(_) => {
                // 앞 블록보다 먼저(또는 같은 때) 시작한다: 이미 놓은 구간을 시작 시각까지 걷어 낸다
                while let Some(k) = self
                    .knots
                    .pop_if(|k| k.ms >= start_ms - SEAM_TOLERANCE_MS)
                {
                    (clock, pos) = (k.ms, k.pos);
                }
                for p in self.placed.values_mut() {
                    p.until_ms = p.until_ms.min(start_ms - SEAM_TOLERANCE_MS);
                }
                match self.knots.last().copied() {
                    None => clock = start_ms,
                    Some(from) if (clock - start_ms).abs() > SEAM_TOLERANCE_MS => {
                        let raw = from.pos + (start_ms - from.ms) * from.bpm / MS_PER_MEASURE;
                        pos = at_least_one_cell(from.pos, snap(raw, FINE_GRID));
                        clock = self.fit(from.ms, from.pos, from.bpm, start_ms, pos);
                    }
                    Some(_) => {}
                }
            }
            None => {}
        }

        self.set_bpm(clock, pos, bpm);
        self.placed.insert(
            block_index,
            Placed {
                start_ms: clock,
                pos,
                bpm,
                ms_per_line,
                pos_per_line,
                rows,
                until_ms: f64::INFINITY,
            },
        );
        self.tail = Some(block_index);
    }

    /// 블록의 줄 위치. 뒤 블록에 잘린 줄과 건너뛰기 블록은 시각으로 찾는다.
    pub fn position_of(&self, block_index: usize, row: i32, ms: f64) -> f64 {
        match self.placed.get(&block_index) {
            Some(p) if ms < p.until_ms => p.row_pos(row as f64),
            _ => self.position_at(ms),
        }
    }

    fn position_at(&self, ms: f64) -> f64 {
        let Some(mut knot) = self.knots.first().copied() else {
            return 0.0;
        };
        for k in &self.knots {
            if (k.ms - ms).abs() <= SEAM_TOLERANCE_MS {
                return k.pos;
            }
            if k.ms > ms {
                break;
            }
            knot = *k;
        }
        knot.pos + (ms - knot.ms) * knot.bpm / MS_PER_MEASURE
    }

    /// 앞 블록의 끝(또는 잘린 자리)에서 `start_ms`까지 이어, 새 블록이 놓일 시각과 위치를 구한다.
    fn join_after(&mut self, tail: &Placed, start_ms: f64) -> (f64, f64) {
        let natural_end = tail.row_ms(tail.rows as f64);
        let is_cut = start_ms < natural_end - tail.ms_per_line * 0.5;
        let has_gap = start_ms > natural_end + tail.ms_per_line * 0.5;
        let played_rows = if is_cut {
            (start_ms - tail.start_ms) / tail.ms_per_line
        } else {
            tail.rows as f64
        };

        // BPM을 바꿔 오차를 흡수할 수 있는 마지막 줄: 이미 지난 줄이면서 격자 위에 있어야 한다
        let mut anchor = ((played_rows - 1e-6).ceil() as i64 - 1).max(0);
        while anchor > 0 && !is_on_grid(tail.row_pos(anchor as f64)) {
            anchor -= 1;
        }

        let from_pos = snap(tail.row_pos(anchor as f64), FINE_GRID);
        let pos = at_least_one_cell(from_pos, snap(tail.row_pos(played_rows), FINE_GRID));
        let to_ms = if has_gap { natural_end } else { start_ms };
        let clock = self.fit(tail.row_ms(anchor as f64), from_pos, tail.bpm, to_ms, pos);
        if !has_gap {
            return (clock, pos);
        }

        self.set_bpm(clock, pos, tail.bpm);
        let rest = (start_ms - clock) * tail.bpm / MS_PER_MEASURE;
        let mut next = snap(pos + rest, REST_GRID);
        if next - pos < rest * 0.5 {
            next = at_least_one_cell(pos, snap(pos + rest, FINE_GRID));
        }
        (self.fit(clock, pos, tail.bpm, start_ms, next), next)
    }

    /// 두 위치 사이가 걸리는 시간을 `to_ms`에 맞춘다. 1ms 넘게 어긋날 때만 BPM을 바꾸고, BMS로 읽었을 때의 도착 시각을 돌려준다.
    fn fit(&mut self, from_ms: f64, from_pos: f64, bpm: f64, to_ms: f64, to_pos: f64) -> f64 {
        let measure_ms = (to_pos - from_pos) * MS_PER_MEASURE;
        let clock = from_ms + measure_ms / bpm;
        if (clock - to_ms).abs() <= SEAM_TOLERANCE_MS || to_ms <= from_ms {
            return clock;
        }

        // BMS 출력 자릿수(소수 셋째 자리)로 반올림한 BPM으로 시계를 맞춘다
        let fitted = (measure_ms / (to_ms - from_ms) * 1000.0).round() / 1000.0;
        if !fitted.is_finite() || fitted <= 0.0 {
            return clock;
        }
        self.set_bpm(from_ms, from_pos, fitted);
        from_ms + measure_ms / fitted
    }

    fn set_bpm(&mut self, ms: f64, pos: f64, bpm: f64) {
        match self.knots.last_mut() {
            Some(last) if (last.pos - pos).abs() < 1e-9 => last.bpm = bpm,
            _ => self.knots.push(Knot { ms, pos, bpm }),
        }
    }
}

fn snap(pos: f64, grid: f64) -> f64 {
    (pos * grid).round() / grid
}

fn at_least_one_cell(from_pos: f64, pos: f64) -> f64 {
    pos.max(from_pos + 1.0 / FINE_GRID)
}

fn is_on_grid(pos: f64) -> bool {
    (pos * FINE_GRID - (pos * FINE_GRID).round()).abs() < 1e-6
}
