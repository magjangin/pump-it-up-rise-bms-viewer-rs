//! 게임의 곡 표(`defaultlocalgroup_assets_db_*` 번들의 TextAsset `db`)에서 제목과 아티스트를 읽는다.
//! 채보와 같은 방식으로 잠겨 있고, 풀면 .NET BinaryFormatter로 저장한 `Dictionary<string, Data.Song>`이다.
//! 같은 번들의 `acdb`는 오락실판 표라서 RISE 곡이 일부 빠져 있다.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::crypto;
use crate::jackets::reader::Reader;
use crate::jackets::{some_text, AssetFile, JacketRef, ListRow};
use crate::models::{ChartSlot, SongEntry};

#[derive(Debug, Clone, PartialEq)]
struct SongTitle {
    korean: String,
    english: Option<String>,
    artist: Option<String>,
}

/// 곡 목록에 보일 제목과 자켓을 채운다.
pub fn apply(songs: &mut [SongEntry], bundles_dir: &Path) {
    let titles = load(bundles_dir).unwrap_or_else(|e| {
        eprintln!("[piu-rise] 곡 표를 읽지 못했습니다: {e}"); // 제목 없이 곡 번호로 보여 준다.
        HashMap::new()
    });
    for song in songs {
        let (title, artist) = match titles.get(&song.id) {
            Some(SongTitle {
                korean,
                english: Some(english),
                artist,
            }) if korean != english => (format!("{korean} ({english})"), artist.clone()),
            Some(found) => (found.korean.clone(), found.artist.clone()),
            None => (song.title.clone(), None),
        };
        song.row = ListRow {
            title,
            artist,
            info: Some(format!("{}  ·  {}", describe_levels(&song.charts), song.id)),
            jacket: song
                .cover_bundle_path
                .as_ref()
                .map(|file| JacketRef::new(file, "")),
        };
    }
}

/// `S 3-18  D 7-20`처럼 모드마다 가장 낮은 난이도와 가장 높은 난이도
fn describe_levels(charts: &[ChartSlot]) -> String {
    let range = |(mode, label): (&str, &str)| {
        let levels = charts.iter().filter(|c| c.mode == mode).map(|c| c.level);
        let (min, max) = (levels.clone().min()?, levels.max()?);
        Some(if min == max {
            format!("{label} {min}")
        } else {
            format!("{label} {min}-{max}")
        })
    };
    let modes = [("Single", "S"), ("HalfDouble", "HD"), ("Double", "D")];
    modes
        .into_iter()
        .filter_map(range)
        .collect::<Vec<_>>()
        .join("  ")
}

fn load(bundles_dir: &Path) -> Result<HashMap<String, SongTitle>, String> {
    let path = fs::read_dir(bundles_dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .find(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("defaultlocalgroup_assets_db_") && name.ends_with(".bundle")
        })
        .ok_or("곡 표 번들이 없습니다.")?;
    let encrypted = AssetFile::open(&path)?
        .read_text("db")?
        .ok_or("번들에 db가 없습니다.")?;
    parse(&crypto::decrypt_bytes(&encrypted)?)
}

fn parse(data: &[u8]) -> Result<HashMap<String, SongTitle>, String> {
    let mut titles = HashMap::new();
    for song in Nrbf::read_objects(data, "Data.Song")? {
        let text = |name: &str| song.get(name).and_then(|x| some_text(x));
        let english = text("TitleEng");
        if let (Some(id), Some(korean)) = (text("ID"), text("TitleKor").or_else(|| english.clone()))
        {
            let artist = text("ArtistKor").or_else(|| text("ArtistEng"));
            titles.entry(id).or_insert(SongTitle {
                korean,
                english,
                artist,
            });
        }
    }
    Ok(titles)
}

#[derive(Clone)]
struct Layout {
    name: String,
    members: Vec<String>,
    types: Vec<Kind>,
}

#[derive(Clone, Copy)]
enum Kind {
    Primitive(u8),
    Object,
}

enum Value {
    Text(String),
    Reference(i32),
    Nulls(usize),
    Other,
}

const MAX_NRBF_DEPTH: usize = 64;

/// BinaryFormatter 자료를 값으로만 읽는다. BinaryFormatter처럼 자료가 시키는 형식을 만들어 내지 않으므로 안전하다(MS-NRBF).
/// 곡 표에는 글자만 필요하므로 나머지 값은 건너뛴다.
struct Nrbf<'a> {
    r: Reader<'a>,
    layouts: HashMap<i32, Layout>,
    texts: HashMap<i32, String>,
    classes: Vec<(String, Vec<(String, Value)>)>,
}

impl<'a> Nrbf<'a> {
    fn read_objects(
        data: &'a [u8],
        type_name: &str,
    ) -> Result<Vec<HashMap<String, String>>, String> {
        let r = Reader::new(data);
        let mut file = Self {
            r,
            layouts: HashMap::new(),
            texts: HashMap::new(),
            classes: Vec::new(),
        };
        if file.r.u8()? != 0 {
            return Err("BinaryFormatter 자료가 아닙니다.".into());
        }
        file.r.skip(16)?; // 뿌리·머리말 번호, 버전
        while data.get(file.r.position()) != Some(&11) {
            file.value(0)?; // 11 = 끝
        }
        let Self { texts, classes, .. } = file;
        let text = |value: Value| match value {
            Value::Text(text) => Some(text),
            Value::Reference(id) => texts.get(&id).cloned(),
            _ => None,
        };
        Ok(classes
            .into_iter()
            .filter(|(name, _)| name == type_name)
            .map(|(_, members)| {
                members
                    .into_iter()
                    .filter_map(|(name, value)| Some((name, text(value)?)))
                    .collect()
            })
            .collect())
    }

    fn value(&mut self, depth: usize) -> Result<Value, String> {
        if depth > MAX_NRBF_DEPTH {
            return Err("BinaryFormatter 중첩 깊이가 한도를 넘었습니다.".into());
        }
        let mut record = self.r.u8()?;
        while record == 12 {
            self.r.skip(4)?; // 어셈블리 이름
            self.text()?;
            record = self.r.u8()?;
        }
        match record {
            1 => {
                self.r.skip(4)?;
                let id = self.r.i32()?;
                let layout = self
                    .layouts
                    .get(&id)
                    .cloned()
                    .ok_or("앞에 나오지 않은 형식을 가리킵니다.")?;
                self.members(layout, depth + 1)
            }
            4 | 5 => {
                let id = self.r.i32()?;
                let name = self.text()?;
                let members = (0..self.r.count(1)?)
                    .map(|_| self.text())
                    .collect::<Result<Vec<_>, _>>()?;
                let types = self.types(members.len())?;
                if record == 5 {
                    self.r.skip(4)?;
                }
                let layout = Layout {
                    name,
                    members,
                    types,
                };
                self.layouts.insert(id, layout.clone());
                self.members(layout, depth + 1)
            }
            6 => {
                let id = self.r.i32()?;
                let text = self.text()?;
                self.texts.insert(id, text.clone());
                Ok(Value::Text(text))
            }
            7 => {
                self.r.skip(4)?;
                if self.r.u8()? > 2 {
                    return Err("시작 번호가 따로 있는 배열은 읽지 않습니다.".into());
                }
                let mut length = 1usize;
                for _ in 0..self.r.count(4)? {
                    let dim = usize::try_from(self.r.i32()?).map_err(|_| "배열이 너무 깁니다.")?;
                    length = length.checked_mul(dim).ok_or("배열이 너무 깁니다.")?;
                }
                let kind = self.types(1)?[0];
                self.items(length, kind, depth + 1)
            }
            8 => {
                let primitive = self.r.u8()?;
                self.primitive(primitive)
            }
            9 => Ok(Value::Reference(self.r.i32()?)),
            10 => Ok(Value::Other),
            13 => Ok(Value::Nulls(self.r.u8()? as usize)),
            14 => Ok(Value::Nulls(
                self.r
                    .i32()?
                    .try_into()
                    .map_err(|_| "빈 칸 수가 이상합니다.")?,
            )),
            15 => {
                self.r.skip(4)?;
                let length = self.r.i32()?;
                let primitive = self.r.u8()?;
                self.items(
                    length.try_into().map_err(|_| "배열 길이가 이상합니다.")?,
                    Kind::Primitive(primitive),
                    depth + 1,
                )
            }
            16 | 17 => {
                self.r.skip(4)?;
                let length = self.r.i32()?;
                self.items(
                    length.try_into().map_err(|_| "배열 길이가 이상합니다.")?,
                    Kind::Object,
                    depth + 1,
                )
            }
            other => Err(format!("모르는 기록 종류 {other}")),
        }
    }

    /// 길이가 7비트씩 앞에 적힌 문자열 (MS-NRBF 7-bit Int32 인코딩)
    fn text(&mut self) -> Result<String, String> {
        let mut length = 0usize;
        for shift in (0..35).step_by(7) {
            let byte = self.r.u8()?;
            if shift == 28 && byte > 0x07 {
                return Err("문자열 길이가 이상합니다.".into());
            }
            length |= ((byte & 0x7F) as usize) << shift;
            if byte < 0x80 {
                return Ok(String::from_utf8_lossy(self.r.take(length)?).into_owned());
            }
        }
        Err("문자열 길이가 이상합니다.".into())
    }

    fn types(&mut self, count: usize) -> Result<Vec<Kind>, String> {
        let kinds = self.r.take(count)?;
        kinds
            .iter()
            .map(|kind| {
                Ok(match kind {
                    0 => Kind::Primitive(self.r.u8()?),
                    7 => {
                        self.r.skip(1)?;
                        Kind::Object
                    }
                    3 | 4 => {
                        self.text()?;
                        if *kind == 4 {
                            self.r.skip(4)?;
                        }
                        Kind::Object
                    }
                    _ => Kind::Object,
                })
            })
            .collect()
    }

    fn members(&mut self, layout: Layout, depth: usize) -> Result<Value, String> {
        let mut values = Vec::with_capacity(layout.members.len());
        for (name, kind) in layout.members.into_iter().zip(layout.types) {
            values.push((name, self.item(kind, depth)?));
        }
        self.classes.push((layout.name, values));
        Ok(Value::Other)
    }

    fn items(&mut self, length: usize, kind: Kind, depth: usize) -> Result<Value, String> {
        if matches!(kind, Kind::Primitive(17)) && length > 0 {
            return Err("비정상적인 빈 원소 배열입니다.".into());
        }
        let mut at = 0usize;
        while at < length {
            let step = match self.item(kind, depth)? {
                Value::Nulls(count) => count.max(1),
                _ => 1,
            };
            at = at.saturating_add(step);
        }
        Ok(Value::Other)
    }

    fn item(&mut self, kind: Kind, depth: usize) -> Result<Value, String> {
        match kind {
            Kind::Primitive(primitive) => self.primitive(primitive),
            Kind::Object => self.value(depth),
        }
    }

    fn primitive(&mut self, kind: u8) -> Result<Value, String> {
        let size = match kind {
            5 | 18 => return Ok(Value::Text(self.text()?)),
            17 => 0,
            1 | 2 | 10 => 1,
            7 | 14 => 2,
            8 | 11 | 15 => 4,
            6 | 9 | 12 | 13 | 16 => 8,
            other => return Err(format!("모르는 값 종류 {other}")),
        };
        self.r.skip(size)?;
        Ok(Value::Other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(out: &mut Vec<u8>, text: &str) {
        out.push(text.len() as u8);
        out.extend(text.as_bytes());
    }

    fn int(out: &mut Vec<u8>, value: i32) {
        out.extend(value.to_le_bytes());
    }

    /// `Data.Song` 두 개. 두 번째는 첫 번째의 형식과 글자를 다시 가리킨다.
    fn sample() -> Vec<u8> {
        let mut d = vec![0; 17];
        d.push(12);
        int(&mut d, 2);
        text(&mut d, "Assembly-CSharp");
        d.push(5);
        int(&mut d, 1);
        text(&mut d, "Data.Song");
        int(&mut d, 5);
        for name in ["ID", "Bpm", "TitleKor", "TitleEng", "ArtistEng"] {
            text(&mut d, name);
        }
        d.extend([1, 0, 1, 1, 1, 6]); // 글자, 기본형(double), 글자 셋
        int(&mut d, 2);
        for (id, value) in [
            (3, "204"),
            (0, ""),
            (4, "파이널"),
            (5, "Final"),
            (6, "BanYa"),
        ] {
            if id == 0 {
                d.extend(150f64.to_le_bytes());
                continue;
            }
            d.push(6);
            int(&mut d, id);
            text(&mut d, value);
        }
        d.push(1);
        int(&mut d, 7);
        int(&mut d, 1);
        d.push(6);
        int(&mut d, 8);
        text(&mut d, "205");
        d.extend(120f64.to_le_bytes());
        d.push(10);
        for id in [5, 6] {
            d.push(9);
            int(&mut d, id);
        }
        d.push(11);
        d
    }

    #[test]
    fn song_table_follows_references() {
        let titles = parse(&sample()).unwrap();
        let title = |korean: &str| SongTitle {
            korean: korean.into(),
            english: Some("Final".into()),
            artist: Some("BanYa".into()),
        };
        assert_eq!(
            titles,
            HashMap::from([
                ("204".to_string(), title("파이널")),
                ("205".to_string(), title("Final"))
            ])
        );
    }

    #[test]
    fn broken_tables_are_errors() {
        let data = sample();
        assert!(parse(&data[..data.len() - 5]).is_err());
        assert!(parse(&[1; 40]).is_err());
        assert!(parse(&[]).is_err());

        // 깊이 제한 초과 (중첩 배열 70단계)
        let mut deep = vec![0; 17];
        for _ in 0..70 {
            deep.push(16);
            int(&mut deep, 1);
            int(&mut deep, 1);
        }
        deep.push(10);
        deep.push(11);
        assert!(parse(&deep).is_err());

        // 첫 차원이 0이고 둘째 차원이 음수인 다차원 배열
        let mut neg_dim = vec![0; 17];
        neg_dim.push(7);
        int(&mut neg_dim, 1);
        neg_dim.push(0); // BinaryArrayTypeEnum::Single
        int(&mut neg_dim, 2); // rank
        int(&mut neg_dim, 0);
        int(&mut neg_dim, -1);
        neg_dim.push(1);
        neg_dim.push(11);
        assert!(parse(&neg_dim).is_err());

        // 7비트 인코딩 문자열 길이가 Int32 양수 범위를 넘으면 거부
        let mut overflow_len = vec![0; 17];
        overflow_len.push(6);
        int(&mut overflow_len, 1);
        overflow_len.extend([0x80, 0x80, 0x80, 0x80, 0x08]);
        overflow_len.push(11);
        assert!(parse(&overflow_len).is_err());
    }

    #[test]
    fn levels_are_grouped_by_mode() {
        let chart = |mode: &str, level| ChartSlot {
            name: String::new(),
            mode: mode.into(),
            level,
            encrypted_step_path: String::new(),
        };
        let charts = [
            chart("Single", 3),
            chart("Single", 18),
            chart("HalfDouble", 9),
            chart("Double", 20),
            chart("Double", 7),
        ];
        assert_eq!(describe_levels(&charts), "S 3-18  HD 9  D 7-20");
    }

    #[test]
    fn real_songs_have_titles_and_jackets() {
        let root = crate::scanner::get_default_game_path();
        if !Path::new(&root).is_dir() {
            return;
        }
        let songs = crate::scanner::scan_songs(Path::new(&root)).unwrap();
        crate::jackets::check_rows(songs.iter().map(|s| &s.row));
        assert!(songs.iter().filter(|s| s.row.artist.is_some()).count() * 10 > songs.len() * 9);
    }
}
