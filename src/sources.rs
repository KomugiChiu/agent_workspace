// Read-only discovery of Linux sessions from a locally mounted projects folder.
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub root: PathBuf,
    pub host: String,
}
impl Source {
    pub fn value(&self) -> Value {
        json!({"root":self.root,"host":self.host})
    }
    pub fn from_value(v: &Value) -> Option<Self> {
        let root = PathBuf::from(v["root"].as_str()?);
        if !root.is_absolute() {
            return None;
        }
        Some(Self {
            root,
            host: crate::ssh::parse_host(v["host"].as_str()?).ok()?,
        })
    }
}
#[derive(Clone)]
struct Cached {
    size: u64,
    modified: Option<SystemTime>,
    identity: u64,
    entry: Option<Value>,
}
#[derive(Default)]
pub struct Cache {
    files: HashMap<PathBuf, Cached>,
}
fn inspect(file: &Path, id: &str) -> io::Result<Option<Value>> {
    let mut reader = BufReader::new(fs::File::open(file)?);
    let mut line = Vec::new();
    let mut cwd = None;
    let mut title = None;
    let mut total = 0;
    for _ in 0..64 {
        line.clear();
        let n = reader
            .by_ref()
            .take(1024 * 1024 + 1)
            .read_until(b'\n', &mut line)?;
        total += n;
        if n == 0 || total > 1024 * 1024 {
            break;
        }
        let Ok(v) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        if v["isSidechain"] == true {
            continue;
        }
        if cwd.is_none() {
            cwd = v["cwd"]
                .as_str()
                .filter(|s| s.starts_with('/') && !s.contains('\0'))
                .map(str::to_owned)
        }
        if v["type"] == "user" && v["isMeta"] != true {
            let content = &v["message"]["content"];
            let text = content.as_str().map(str::to_owned).or_else(|| {
                content.as_array().map(|a| {
                    a.iter()
                        .filter_map(|p| p["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n")
                })
            });
            if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
                title = Some(
                    t.lines()
                        .next()
                        .unwrap_or("")
                        .chars()
                        .take(120)
                        .collect::<String>(),
                )
            }
        }
        if cwd.is_some() && title.is_some() {
            break;
        }
    }
    let Some(path) = cwd else { return Ok(None) };
    let size = reader.get_ref().metadata()?.len();
    reader.seek(SeekFrom::Start(size.saturating_sub(16384)))?;
    let mut tail = Vec::new();
    reader.take(16384).read_to_end(&mut tail)?;
    for line in tail.split(|b| *b == b'\n').rev() {
        if let Ok(v) = serde_json::from_slice::<Value>(line)
            && let Some(t) = v["customTitle"].as_str()
        {
            title = Some(t.chars().take(120).collect());
            break;
        }
    }
    Ok(Some(
        json!({"path":path,"id":id,"title":title.unwrap_or_else(||id[..8].into()),"file":file}),
    ))
}
impl Cache {
    pub fn retain_sources(&mut self, sources: &[Source]) {
        self.files
            .retain(|p, _| sources.iter().any(|s| p.starts_with(&s.root)));
    }
    pub fn scan(&mut self, source: &Source) -> io::Result<Vec<Value>> {
        // A failed/disconnected drive never falls back to the local Claude root.
        let dirs = fs::read_dir(&source.root)?;
        let mut seen = HashSet::new();
        let mut groups: BTreeMap<String, Vec<(SystemTime, Value)>> = BTreeMap::new();
        let mut count = 0;
        for dir in dirs {
            let dir = dir?;
            if !dir.file_type()?.is_dir() {
                continue;
            }
            for item in fs::read_dir(dir.path())? {
                let file = item?;
                if !file.file_type()?.is_file() {
                    continue;
                }
                let path = file.path();
                if path.extension().is_none_or(|e| e != "jsonl") {
                    continue;
                }
                let Some(id) = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| uuid::Uuid::parse_str(s).is_ok())
                else {
                    continue;
                };
                count += 1;
                if count > 20000 {
                    return Err(io::Error::other(
                        "Session 來源超過 20,000 個檔案，請選擇較小的 projects 來源",
                    ));
                }
                let info = file.metadata()?;
                let modified = info.modified().ok();
                let identity = crate::platform::file_identity(&info);
                seen.insert(path.clone());
                let cached = self.files.get(&path).filter(|c| {
                    c.size == info.len() && c.modified == modified && c.identity == identity
                });
                let entry = if let Some(c) = cached {
                    c.entry.clone()
                } else {
                    let entry = inspect(&path, id)?;
                    self.files.insert(
                        path.clone(),
                        Cached {
                            size: info.len(),
                            modified,
                            identity,
                            entry: entry.clone(),
                        },
                    );
                    entry
                };
                if let Some(entry) = entry {
                    groups
                        .entry(entry["path"].as_str().unwrap().into())
                        .or_default()
                        .push((modified.unwrap_or(SystemTime::UNIX_EPOCH), entry));
                }
            }
        }
        self.files
            .retain(|p, _| !p.starts_with(&source.root) || seen.contains(p));
        Ok(groups
            .into_iter()
            .map(|(path, mut items)| {
                items.sort_by(|a, b| b.0.cmp(&a.0));
                let mut ids = HashSet::new();
                let sessions = items
                    .into_iter()
                    .map(|(_, e)| e)
                    .filter(|e| ids.insert(e["id"].as_str().unwrap().to_owned()))
                    .collect::<Vec<_>>();
                json!({"path":path,"cli":"claude","sessions":sessions})
            })
            .collect())
    }
}
pub fn load() -> Vec<Source> {
    fs::read(crate::claude::data().join("session-sources.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(Source::from_value)
        .collect()
}
pub fn save(sources: &[Source]) -> io::Result<()> {
    fs::create_dir_all(crate::claude::data())?;
    let path = crate::claude::data().join("session-sources.json");
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(
        &temp,
        serde_json::to_vec_pretty(&sources.iter().map(Source::value).collect::<Vec<_>>())?,
    )?;
    fs::rename(temp, path)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mounted_linux_metadata_and_changes() {
        let root = std::env::temp_dir().join(format!("komugi-source-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(root.join("encoded-folder")).unwrap();
        let source = Source {
            root: root.clone(),
            host: "linux".into(),
        };
        let id = uuid::Uuid::new_v4().to_string();
        let file = root.join("encoded-folder").join(format!("{id}.jsonl"));
        let write = |cwd: &str, title: &str| {
            fs::write(
                &file,
                format!(
                    "{}\n{{\"type\":",
                    json!({"type":"user","cwd":cwd,"message":{"content":title}})
                ),
            )
            .unwrap()
        };
        write("/work/中文 ' project", "Hello");
        let mut cache = Cache::default();
        let data = cache.scan(&source).unwrap();
        assert_eq!(data[0]["path"], "/work/中文 ' project");
        assert_eq!(data[0]["sessions"][0]["id"], id);
        write("/work/中文 ' project", "Updated title");
        assert_eq!(
            cache.scan(&source).unwrap()[0]["sessions"][0]["title"],
            "Updated title"
        );
        fs::write(&file, format!("{}\n{}\n{{",json!({"type":"user","cwd":"/work/中文 ' project","message":{"content":"Original"}}),json!({"type":"custom-title","customTitle":"Renamed"}))).unwrap();
        assert_eq!(
            cache.scan(&source).unwrap()[0]["sessions"][0]["title"],
            "Renamed"
        );
        write(r"C:\work\windows", "Not a Linux session");
        assert!(cache.scan(&source).unwrap().is_empty());
        fs::remove_dir_all(&root).unwrap();
        assert!(cache.scan(&source).is_err());
    }
}
