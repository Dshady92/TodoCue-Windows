//! Read-only adapter for VibeBar 0.1.19. No CLI calls, account data or session paths cross IPC.
use chrono::{DateTime, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};

#[derive(Deserialize, Serialize)]
pub struct Metric {
    remaining_percent: f64,
    resets_in: Option<String>,
}

#[derive(Deserialize)]
struct Group {
    name: String,
    weekly: Option<Metric>,
    five_hour: Option<Metric>,
}

#[derive(Deserialize)]
struct Snapshot {
    provider: String,
    plan: Option<String>,
    fetched_at: DateTime<Utc>,
    groups: Vec<Group>,
}

#[derive(Serialize)]
pub struct Quota {
    plan: Option<String>,
    fetched_at: DateTime<Utc>,
    weekly: Option<Metric>,
    five_hour: Option<Metric>,
}

impl Quota {
    fn is_dual(&self) -> bool {
        self.weekly.is_some() && self.five_hour.is_some()
    }
}

fn small_file<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let f = File::open(path).ok()?;
    if f.metadata().ok()?.len() > 512 * 1024 {
        return None;
    }
    serde_json::from_reader(std::io::BufReader::new(f.take(512 * 1024))).ok()
}

fn quota(path: &Path, provider: &str, group: &str) -> Option<Quota> {
    let snap: Snapshot = small_file(path)?;
    if snap.provider != provider || snap.groups.is_empty() {
        return None;
    }
    let index = snap
        .groups
        .iter()
        .position(|g| g.name.to_ascii_lowercase().contains(group))
        .unwrap_or(0);
    let row = snap.groups.into_iter().nth(index)?;
    let valid = |m: &Metric| (0.0..=100.0).contains(&m.remaining_percent);
    Some(Quota {
        plan: snap.plan,
        fetched_at: snap.fetched_at,
        weekly: row.weekly.filter(valid),
        five_hour: row.five_hour.filter(valid),
    })
}

#[derive(Deserialize)]
struct Index {
    format_version: u32,
    providers: BTreeMap<String, Section>,
}
#[derive(Deserialize)]
struct Section {
    entries: BTreeMap<String, Entry>,
}
#[derive(Deserialize)]
struct Entry {
    payload: Payload,
}

#[derive(Deserialize)]
#[serde(tag = "k")]
enum Payload {
    Codex {
        is_zstd: bool,
        logical_name: String,
        turns: Vec<Row>,
    },
    Antigravity {
        daily: Vec<Row>,
    },
    Gemini {
        session_id: String,
        path: String,
        turns: Vec<Row>,
    },
    CompactedDaily {
        daily: Vec<Row>,
        session_key: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct Row {
    local_date: NaiveDate,
    resp_id: Option<String>,
    msg_id: Option<String>,
    totals: Counts,
}

#[derive(Default, Deserialize)]
struct Counts {
    total_tokens: u64,
    turns: u64,
    input_tokens: u64,
    cached_input_tokens: u64,
}

impl Counts {
    fn add(&mut self, row: &Row) {
        let c = &row.totals;
        self.total_tokens = self.total_tokens.saturating_add(c.total_tokens);
        self.turns = self.turns.saturating_add(c.turns);
        self.input_tokens = self.input_tokens.saturating_add(c.input_tokens);
        self.cached_input_tokens = self
            .cached_input_tokens
            .saturating_add(c.cached_input_tokens);
    }
}

#[derive(Clone, Serialize, Debug)]
pub struct Usage {
    updated_at: DateTime<Utc>,
    total_tokens: u64,
    turns: u64,
    hit_percent: Option<f64>,
}

fn project(
    index: &Index,
    provider: &str,
    today: NaiveDate,
    updated_at: DateTime<Utc>,
) -> Option<Usage> {
    // "v1" is the filename, not the schema. Do not guess at a future schema.
    if index.format_version != 2 || updated_at.with_timezone(&Local).date_naive() != today {
        return None;
    }
    let mut sum = Counts::default();
    let mut found = false;
    let section = index.providers.get(provider)?;
    let mut entries: Vec<_> = section.entries.values().map(|e| &e.payload).collect();
    // Raw sessions win over their compressed duplicates and compacted daily summaries.
    entries.sort_by_key(|p| match p {
        Payload::Codex { is_zstd: true, .. } => 1,
        Payload::CompactedDaily { .. } => 2,
        _ => 0,
    });
    let jsonl: HashSet<_> = entries
        .iter()
        .filter_map(|p| match p {
            Payload::Gemini { path, .. } => path.strip_suffix(".jsonl"),
            _ => None,
        })
        .collect();
    let mut sessions = HashSet::new();
    let mut replies = HashSet::new();
    let mut messages = HashSet::new();
    for entry in entries {
        match entry {
            Payload::Codex {
                logical_name,
                turns,
                ..
            } => {
                if !logical_name.is_empty() && !sessions.insert(logical_name) {
                    continue;
                }
                for row in turns {
                    if row.local_date == today
                        && row.totals.total_tokens > 0
                        && !row.resp_id.as_ref().is_some_and(|id| !replies.insert(id))
                    {
                        sum.add(row);
                    }
                }
            }
            Payload::Gemini {
                session_id,
                path,
                turns,
            } => {
                if path
                    .strip_suffix(".json")
                    .is_some_and(|s| jsonl.contains(s))
                {
                    continue;
                }
                for row in turns {
                    if row.local_date == today
                        && (session_id.is_empty()
                            || !row
                                .msg_id
                                .as_ref()
                                .is_some_and(|id| !messages.insert((session_id, id))))
                    {
                        sum.add(row);
                    }
                }
            }
            Payload::Antigravity { daily } | Payload::CompactedDaily { daily, .. } => {
                if let Payload::CompactedDaily {
                    session_key: Some(id),
                    ..
                } = entry
                {
                    if !id.is_empty() && !sessions.insert(id) {
                        continue;
                    }
                }
                for row in daily.iter().filter(|r| r.local_date == today) {
                    sum.add(row)
                }
            }
            Payload::Other => return None,
        }
        found = true;
    }
    let prompt = sum.input_tokens as f64 + sum.cached_input_tokens as f64;
    found.then(|| Usage {
        updated_at,
        total_tokens: sum.total_tokens,
        turns: sum.turns,
        hit_percent: (prompt > 0.0).then(|| 100.0 * sum.cached_input_tokens as f64 / prompt),
    })
}

fn read_index(path: &Path, provider: &str, day: NaiveDate, modified: SystemTime) -> Option<Usage> {
    const LIMIT: u64 = 64 * 1024 * 1024;
    let mut decoder = zstd::stream::read::Decoder::new(File::open(path).ok()?).ok()?;
    decoder.window_log_max(26).ok()?;
    let mut bytes = Vec::new();
    decoder.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    let index: Index = serde_json::from_slice(&bytes).ok()?;
    project(&index, provider, day, modified.into())
}

#[derive(Default)]
struct Cache {
    stamp: Option<(SystemTime, u64, NaiveDate, String)>,
    usage: Option<Usage>,
}

impl Cache {
    fn load(&mut self, path: &Path, provider: &str, day: NaiveDate) -> Option<Usage> {
        let meta = fs::metadata(path).ok()?;
        let modified = meta.modified().ok()?;
        let stamp = (modified, meta.len(), day, provider.to_owned());
        if self.stamp.as_ref() != Some(&stamp) {
            self.usage = read_index(path, provider, day, modified);
            self.stamp = Some(stamp);
        }
        self.usage.clone()
    }
}

#[derive(Default, Clone)]
pub struct Reader(Arc<Mutex<Cache>>);

#[derive(Deserialize)]
struct Preferences {
    active_provider: String,
    show_tray_tokens: Option<bool>,
}
#[derive(Serialize)]
pub struct Summary {
    provider: String,
    quota: Option<Quota>,
    usage: Option<Usage>,
    background: Option<bool>,
}

fn folder() -> Option<PathBuf> {
    dirs::data_dir().map(|p| p.join("vibebar"))
}

pub fn installed() -> bool {
    folder().is_some_and(|p| p.join("settings.json").is_file())
}

// The initial window needs the quota shape before it is shown, without decoding the token index.
fn active_quota(dir: &Path) -> Option<(Preferences, Option<Quota>)> {
    let config: Preferences = small_file(&dir.join("settings.json"))?;
    let provider = config.active_provider.as_str();
    let quota = match provider {
        "codex" => quota(&dir.join("last-quota-codex.json"), provider, "codex"),
        "antigravity" => quota(&dir.join("last-quota.json"), provider, "gemini"),
        _ => None,
    };
    Some((config, quota))
}

pub fn initial_dual_quota() -> bool {
    folder()
        .and_then(|dir| active_quota(&dir)?.1)
        .is_some_and(|q| q.is_dual())
}

impl Reader {
    fn read(&self, dir: &Path) -> Result<Summary, String> {
        let (config, quota) = active_quota(dir).ok_or("VibeBar settings unavailable")?;
        let provider = config.active_provider;
        let usage = match provider.as_str() {
            "codex" | "antigravity" => self.0.lock().ok().and_then(|mut c| {
                c.load(
                    &dir.join("token-index-v1.json.zst"),
                    &provider,
                    Local::now().date_naive(),
                )
            }),
            _ => None,
        };
        Ok(Summary {
            provider,
            quota,
            usage,
            background: config.show_tray_tokens,
        })
    }
}

#[tauri::command]
pub async fn get_vibe_usage(app: tauri::AppHandle, reader: tauri::State<'_, Reader>) -> Result<Summary, String> {
    let dir = folder().ok_or("VibeBar data folder unavailable")?;
    let reader = reader.inner().clone();
    let summary = tauri::async_runtime::spawn_blocking(move || reader.read(&dir))
        .await
        .map_err(|e| e.to_string())??;
    if let Some(quota) = &summary.quota {
        crate::sync_quota_layout(&app, quota.is_dual());
    }
    Ok(summary)
}

#[tauri::command]
pub fn open_vibebar() -> Result<(), String> {
    let exe = dirs::data_local_dir()
        .into_iter()
        .chain(std::env::var_os("ProgramFiles").map(PathBuf::from))
        .map(|d| d.join("VibeBar").join("vibebar.exe"))
        .find(|p| p.is_file())
        .ok_or("VibeBar not installed in standard path")?;
    // The official single-instance handler brings its existing dashboard forward.
    std::process::Command::new(exe)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn isolates_active_provider_without_double_counting_or_carryover() {
        let now = Utc::now();
        let day = now.with_timezone(&Local).date_naive();
        let row = json!({"local_date":day,"resp_id":"a","totals":{"input_tokens":10,"cached_input_tokens":90,"total_tokens":115,"turns":1}});
        let mut old = row.clone();
        old["local_date"] = json!(day.pred_opt().unwrap());
        let data = json!({"format_version":2,"providers":{
            "codex":{"entries":{
                "one":{"payload":{"k":"Codex","logical_name":"abc","is_zstd":false,"turns":[row,row]}},
                "two":{"payload":{"k":"Codex","logical_name":"abc","is_zstd":true,"turns":[row]}}}},
            "antigravity":{"entries":{"x":{"payload":{"k":"Antigravity","daily":[row,old]}}}}
        }});
        let mut index: Index = serde_json::from_value(data).unwrap();
        let result = project(&index, "codex", day, now).unwrap();
        assert_eq!(
            (result.total_tokens, result.turns, result.hit_percent),
            (115, 1, Some(90.0))
        );
        assert!(project(&index, "codex", day.succ_opt().unwrap(), now).is_none());
        let agy = project(&index, "antigravity", day, now).unwrap();
        assert_eq!((agy.total_tokens, agy.turns), (115, 1));
        index.format_version = 3;
        assert!(project(&index, "codex", day, now).is_none());
    }

    #[test]
    fn recovers_after_invalid_index_is_replaced() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        let file = dir.join("token-index-v1.json.zst");
        let reader = Reader::default();
        let settings = dir.join("settings.json");
        fs::write(&settings, r#"{"active_provider":"antigravity"}"#).unwrap();
        fs::write(&file, b"bad frame").unwrap();
        assert!(reader.read(&dir).unwrap().usage.is_none());
        let data = json!({"format_version":2,"providers":{"antigravity":{"entries":{"x":{"payload":{"k":"Antigravity","daily":[]}}}}}});
        fs::write(
            &file,
            zstd::encode_all(data.to_string().as_bytes(), 1).unwrap(),
        )
        .unwrap();
        let result = reader.read(&dir).unwrap().usage.unwrap();
        assert_eq!(result.turns, 0);
        assert_eq!(result.hit_percent, None);
        fs::write(&settings, r#"{"active_provider":"codex"}"#).unwrap();
        let codex = reader.read(&dir).unwrap();
        assert_eq!(codex.provider, "codex");
        assert!(codex.usage.is_none());
        assert!(codex.quota.is_none());
        fs::write(&settings, r#"{"active_provider":"antigravity"}"#).unwrap();
        assert!(reader.read(&dir).unwrap().usage.is_some());
        fs::remove_file(settings).unwrap();
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    #[ignore = "requires the local VibeBar installation"]
    fn local_snapshot() {
        let summary = Reader::default().read(&folder().unwrap()).unwrap();
        assert!(summary.usage.is_some());
        assert!(summary.quota.unwrap().weekly.is_some());
    }
}
