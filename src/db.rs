//! Prosta baza projektów w pliku CSV w bieżącym folderze.
//!
//! Każdy wiersz to jeden zapisany projekt. Kolumny powstają automatycznie ze
//! spłaszczonych parametrów (np. `bin.wall`, `printer.filament_color.0`), więc plik
//! da się otworzyć i edytować w arkuszu. Brakujące kolumny przy wczytywaniu
//! dostają wartości domyślne.

use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::params::Project;

pub const FILE_NAME: &str = "organizer_baza.csv";
/// Kolumny opisowe na początku wiersza — do rozpoznania projektu w arkuszu.
/// Przy wczytywaniu są tylko wyświetlane; projekt odtwarza się z kolumn parametrów.
pub const SUMMARY: [&str; 11] = [
    "modul",
    "raster_mm",
    "wymiary_mm",
    "moduly",
    "komory",
    "komora_mm",
    "pojemnosc_ml",
    "zaokraglenie_mm",
    "masa_g",
    "czas_druku",
    "material",
];

pub struct Record {
    pub id: u32,
    pub saved: String,
    pub name: String,
    /// Wartości kolumn `SUMMARY` (w tej samej kolejności).
    pub summary: Vec<String>,
    pub project: Project,
}

impl Record {
    pub fn summary(&self, col: &str) -> &str {
        SUMMARY
            .iter()
            .position(|c| *c == col)
            .and_then(|i| self.summary.get(i))
            .map(String::as_str)
            .unwrap_or("")
    }
}

pub fn path() -> PathBuf {
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(FILE_NAME)
}

fn flatten(prefix: &str, v: &Value, out: &mut Vec<(String, String)>) {
    let key = |k: &str| {
        if prefix.is_empty() {
            k.to_owned()
        } else {
            format!("{prefix}.{k}")
        }
    };
    match v {
        Value::Object(m) => {
            for (k, v) in m {
                flatten(&key(k), v, out);
            }
        }
        Value::Array(a) => {
            for (i, v) in a.iter().enumerate() {
                flatten(&key(&i.to_string()), v, out);
            }
        }
        Value::String(s) => out.push((prefix.to_owned(), s.clone())),
        other => out.push((prefix.to_owned(), other.to_string())),
    }
}

fn insert(root: &mut Map<String, Value>, path: &[&str], v: Value) {
    if path.len() == 1 {
        root.insert(path[0].to_owned(), v);
        return;
    }
    let child = root
        .entry(path[0].to_owned())
        .or_insert_with(|| Value::Object(Map::new()));
    if let Value::Object(m) = child {
        insert(m, &path[1..], v);
    }
}

/// Obiekty o kluczach 0..n zamieniamy z powrotem na tablice.
fn arrays(v: Value) -> Value {
    match v {
        Value::Object(m) => {
            let is_arr = !m.is_empty() && (0..m.len()).all(|i| m.contains_key(&i.to_string()));
            if is_arr {
                let mut m = m;
                Value::Array((0..m.len()).map(|i| arrays(m.remove(&i.to_string()).unwrap())).collect())
            } else {
                Value::Object(m.into_iter().map(|(k, v)| (k, arrays(v))).collect())
            }
        }
        other => other,
    }
}

fn parse_cell(s: &str) -> Value {
    match s {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => serde_json::from_str::<serde_json::Number>(s)
            .map(Value::Number)
            .unwrap_or_else(|_| Value::String(s.to_owned())),
    }
}

fn quote(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

fn split_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut q = false;
    let mut it = line.chars().peekable();
    while let Some(c) = it.next() {
        match (c, q) {
            ('"', true) if it.peek() == Some(&'"') => {
                cur.push('"');
                it.next();
            }
            ('"', _) => q = !q,
            (',', false) => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

fn columns_of(p: &Project) -> Vec<(String, String)> {
    let mut v = Vec::new();
    flatten("", &serde_json::to_value(p).expect("serializacja projektu"), &mut v);
    v
}

/// Czas UTC jako „RRRR-MM-DD GG:MM”.
fn now_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Algorytm „civil from days” (H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rem / 3600, rem % 3600 / 60)
}

pub fn load() -> Result<Vec<Record>, String> {
    let p = path();
    if !p.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let Some(header) = lines.next() else {
        return Ok(Vec::new());
    };
    let header = split_line(header);
    let mut out = Vec::new();
    for (n, line) in lines.enumerate() {
        let cells = split_line(line);
        let mut root = Map::new();
        let (mut id, mut saved, mut name) = (n as u32 + 1, String::new(), String::new());
        let mut summary = vec![String::new(); SUMMARY.len()];
        for (h, c) in header.iter().zip(cells.iter()) {
            match h.as_str() {
                "id" => id = c.parse().unwrap_or(id),
                "zapisano" => saved = c.clone(),
                "nazwa" => name = c.clone(),
                h if SUMMARY.contains(&h) => {
                    summary[SUMMARY.iter().position(|s| *s == h).unwrap()] = c.clone();
                }
                _ => {
                    let path: Vec<&str> = h.split('.').collect();
                    insert(&mut root, &path, parse_cell(c));
                }
            }
        }
        let project: Project = serde_json::from_value(arrays(Value::Object(root)))
            .map_err(|e| format!("wiersz {}: {e}", n + 2))?;
        out.push(Record {
            id,
            saved,
            name,
            summary,
            project,
        });
    }
    Ok(out)
}

fn write_all(records: &[Record]) -> Result<(), String> {
    let cols: Vec<String> = columns_of(&Project::default()).into_iter().map(|(k, _)| k).collect();
    let mut s = ["id", "nazwa"]
        .iter()
        .chain(SUMMARY.iter())
        .chain(["zapisano"].iter())
        .map(|s| s.to_string())
        .chain(cols.iter().cloned())
        .collect::<Vec<_>>()
        .join(",");
    s.push('\n');
    for r in records {
        let vals: std::collections::HashMap<String, String> = columns_of(&r.project).into_iter().collect();
        let mut row = vec![r.id.to_string(), quote(&r.name)];
        row.extend((0..SUMMARY.len()).map(|i| quote(r.summary.get(i).map(String::as_str).unwrap_or(""))));
        row.push(quote(&r.saved));
        row.extend(cols.iter().map(|c| quote(vals.get(c).map(String::as_str).unwrap_or(""))));
        s.push_str(&row.join(","));
        s.push('\n');
    }
    std::fs::write(path(), s).map_err(|e| e.to_string())
}

/// Dopisuje projekt jako nowy rekord. `summary` — wartości kolumn `SUMMARY`. Zwraca id.
pub fn append(project: &Project, name: &str, summary: Vec<String>) -> Result<u32, String> {
    let mut records = load()?;
    let id = records.iter().map(|r| r.id).max().unwrap_or(0) + 1;
    records.push(Record {
        id,
        saved: now_utc(),
        name: name.trim().to_owned(),
        summary,
        project: project.clone(),
    });
    // Przepisujemy cały plik: nagłówek zawsze zgodny z aktualną wersją programu.
    write_all(&records)?;
    Ok(id)
}

pub fn delete(id: u32) -> Result<(), String> {
    let mut records = load()?;
    records.retain(|r| r.id != id);
    write_all(&records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_load_delete_file() {
        let dir = std::env::temp_dir().join(format!("mos_db_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_current_dir(&dir).unwrap();
        let mut p = Project::default();
        p.bin.units_x = 3;
        let sum = |m: &str| {
            let mut v = vec![String::new(); SUMMARY.len()];
            let at = |c: &str| SUMMARY.iter().position(|s| *s == c).unwrap();
            v[at("modul")] = m.to_owned();
            v[at("raster_mm")] = "42.0".to_owned();
            v[at("wymiary_mm")] = "83.5 x 41.5 x 45.0".to_owned();
            v[at("pojemnosc_ml")] = "95".to_owned();
            v
        };
        assert_eq!(append(&Project::default(), "Śrubki M3, szuflada 2", sum("pojemnik")).unwrap(), 1);
        assert_eq!(append(&p, "Wiertła \"HSS\"", sum("pojemnik")).unwrap(), 2);
        let r = load().unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[1].project, p);
        assert_eq!(r[0].name, "Śrubki M3, szuflada 2");
        assert_eq!(r[1].name, "Wiertła \"HSS\"");
        assert_eq!(r[0].summary("wymiary_mm"), "83.5 x 41.5 x 45.0");
        assert_eq!(r[0].summary("raster_mm"), "42.0");
        delete(1).unwrap();
        let r = load().unwrap();
        assert_eq!((r.len(), r[0].id), (1, 2));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn roundtrip_through_csv_cells() {
        let mut p = Project::default();
        p.bin.wall = 1.67;
        p.printer.filament_color = [1, 2, 3];
        p.bin.stacking_lip = false;
        let cols = columns_of(&p);
        let line = cols.iter().map(|(_, v)| quote(v)).collect::<Vec<_>>().join(",");
        let cells = split_line(&line);
        let mut root = Map::new();
        for ((k, _), c) in cols.iter().zip(cells) {
            insert(&mut root, &k.split('.').collect::<Vec<_>>(), parse_cell(&c));
        }
        let back: Project = serde_json::from_value(arrays(Value::Object(root))).unwrap();
        assert_eq!(back, p);
    }
}
