use serde_json::Value;
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
    time::Duration,
};

#[cfg(windows)]
pub fn home() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .expect("Missing user profile")
}
#[cfg(windows)]
pub fn data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join("AppData/Local"))
        .join("komugi-agent-workspace")
}
#[cfg(not(windows))]
pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .expect("Missing home directory")
}
#[cfg(not(windows))]
pub fn data() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/share"))
        .join("nvt-agents")
}
pub fn root() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".claude"))
        .join("projects")
}
pub struct Session {
    pub id: String,
    pub file: PathBuf,
    pub title: String,
}
fn content(row: &Value) -> Option<(bool, String)> {
    if row["isMeta"] == true || row["isSidechain"] == true {
        return None;
    }
    let mine = match row["type"].as_str()? {
        "user" => true,
        "assistant" => false,
        _ => return None,
    };
    let v = &row["message"]["content"];
    let text = match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter_map(|part| match part["type"].as_str()? {
                "text" => Some(part["text"].as_str()?.to_owned()),
                "tool_use" => Some(format!("使用工具 · {}", part["name"].as_str()?)),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => return None,
    };
    (!text.trim().is_empty()).then_some((mine, text))
}

fn records(path: &Path) -> io::Result<impl Iterator<Item = io::Result<Value>>> {
    Ok(BufReader::new(fs::File::open(path)?)
        .lines()
        .filter_map(|l| match l {
            Ok(line) => serde_json::from_str(&line).ok().map(Ok),
            Err(e) => Some(Err(e)),
        }))
}
#[derive(Default)]
pub struct Cursor {
    offset: u64,
    identity: u64,
    stamp: Option<std::time::SystemTime>,
    suffix: Vec<u8>,
}
pub struct Update {
    pub reset: bool,
    pub rows: Vec<(bool, String)>,
    pub title: Option<String>,
}
impl Cursor {
    pub fn read(&mut self, path: &Path) -> io::Result<Update> {
        use std::io::{Read, Seek, SeekFrom};

        let mut f = fs::File::open(path)?;
        let info = f.metadata()?;
        let stamp = info.modified().ok();
        let mut reset = crate::platform::file_identity(&info) != self.identity
            || info.len() < self.offset
            || (self.offset == info.len() && stamp != self.stamp);
        if !reset {
            f.seek(SeekFrom::Start(self.offset - self.suffix.len() as u64))?;
            let mut tail = vec![0; self.suffix.len()];
            f.read_exact(&mut tail)?;
            reset = tail != self.suffix;
        }
        let mut offset = if reset { 0 } else { self.offset };
        f.seek(SeekFrom::Start(offset))?;
        let mut rows = vec![];
        let mut title = None;
        let mut reader = BufReader::new(f);
        let mut line = Vec::new();
        loop {
            line.clear();
            let bytes = reader.read_until(b'\n', &mut line)?;
            if bytes == 0 {
                break;
            }
            let parsed = serde_json::from_slice::<Value>(&line);
            if !line.ends_with(b"\n") && parsed.is_err() {
                break;
            }
            offset += bytes as u64;
            if let Ok(row) = parsed {
                if let Some(name) = row["customTitle"].as_str() {
                    title = Some(name.to_owned())
                }
                if let Some(msg) = content(&row) {
                    rows.push(msg)
                }
            }
        }
        let len = offset.min(96);
        reader.seek(SeekFrom::Start(offset - len))?;
        let mut suffix = vec![0; len as usize];
        reader.read_exact(&mut suffix)?;
        *self = Self {
            offset,
            identity: crate::platform::file_identity(&info),
            stamp,
            suffix,
        };
        Ok(Update { reset, rows, title })
    }
    pub fn mark_end(&mut self, path: &Path) -> io::Result<()> {
        let info = fs::metadata(path)?;
        *self = Self {
            offset: info.len(),
            identity: crate::platform::file_identity(&info),
            stamp: info.modified().ok(),
            suffix: vec![],
        };
        Ok(())
    }
}
pub fn list(dir: &Path) -> io::Result<Vec<Session>> {
    scan(&root(), dir)
}
pub fn matches_folder(dir: &Path, path: &Path) -> bool {
    path.parent().is_some_and(|p| folder(dir, p))
}
fn folder(dir: &Path, parent: &Path) -> bool {
    let name = parent.file_name().unwrap_or_default().to_string_lossy();
    let key: String = dir
        .to_string_lossy()
        .encode_utf16()
        .map(|v| {
            char::from_u32(v as u32)
                .filter(|c| c.is_ascii_alphanumeric())
                .unwrap_or('-')
        })
        .collect();
    let same = |a: &str, b: &str| {
        if cfg!(windows) {
            a.eq_ignore_ascii_case(b)
        } else {
            a == b
        }
    };
    same(&name, &key)
        || (key.len() > 200
            && name
                .get(..200)
                .is_some_and(|prefix| same(prefix, &key[..200])))
}
fn scan(base: &Path, dir: &Path) -> io::Result<Vec<Session>> {
    let mut found = vec![];
    if !base.try_exists()? {
        return Ok(vec![]);
    }
    for item in fs::read_dir(base)? {
        let item = item?;
        if !item.file_type()?.is_dir() {
            continue;
        }
        for file in fs::read_dir(item.path())? {
            let file = file?;
            if let Some(session) = inspect(&file.path(), dir)? {
                found.push(session);
            }
        }
    }
    found.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
    Ok(found.into_iter().map(|(_, s)| s).collect())
}

pub fn inspect(path: &Path, dir: &Path) -> io::Result<Option<(std::time::SystemTime, Session)>> {
    if !fs::symlink_metadata(path)?.is_file() || path.extension().is_none_or(|x| x != "jsonl") {
        return Ok(None);
    }
    let id = path.file_stem().unwrap().to_string_lossy().to_string();
    if uuid::Uuid::parse_str(&id).is_err() {
        return Ok(None);
    }
    let mut title = None;
    let mut matched = false;
    for line in records(path)? {
        let row = line?;
        if let Some(cwd) = row["cwd"].as_str() {
            if !matched
                && Path::new(cwd) != dir
                && crate::platform::canonical(Path::new(cwd)).as_deref().ok() != Some(dir)
            {
                break;
            }
            matched = true;
        }
        if let Some((true, text)) = content(&row) {
            title = Some(
                text.trim()
                    .lines()
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(72)
                    .collect::<String>(),
            );
        }
        if matched && title.is_some() {
            break;
        }
    }
    if !matched {
        return Ok(None);
    }
    let mut f = fs::File::open(path)?;
    use std::io::{Read, Seek, SeekFrom};
    let stat = f.metadata()?;
    f.seek(SeekFrom::Start(stat.len().saturating_sub(16384)))?;
    let mut tail = Vec::new();
    f.read_to_end(&mut tail)?;
    for line in tail.rsplit(|b| *b == b'\n') {
        if let Ok(row) = serde_json::from_slice::<Value>(line) {
            if let Some(name) = row["customTitle"].as_str() {
                title = Some(name.to_owned());
                break;
            }
        }
    }
    Ok(Some((
        stat.modified()?,
        Session {
            title: title.unwrap_or_else(|| id[..8].to_string()),
            id,
            file: path.to_path_buf(),
        },
    )))
}
#[derive(Debug)]
pub struct Permission {
    pub id: String,
    pub tool: String,
    pub input: Value,
}
impl Permission {
    fn parse(row: &Value) -> Option<Self> {
        let req = &row["request"];
        if req["subtype"] != "can_use_tool" || !req["input"].is_object() {
            return None;
        }
        Some(Self {
            id: row["request_id"].as_str()?.into(),
            tool: req["tool_name"].as_str()?.into(),
            input: req["input"].clone(),
        })
    }
    pub fn reply(self, allow: bool) -> Value {
        let data = if allow {
            serde_json::json!({"behavior":"allow","updatedInput":self.input})
        } else {
            serde_json::json!({"behavior":"deny","message":"User declined this action."})
        };
        serde_json::json!({"type":"control_response","response":{"subtype":"success","request_id":self.id,"response":data}})
    }
}
pub type Input = Sender<Option<Value>>;

pub enum Event {
    Permission(Permission),
    Cancel(String),
    Id(String),
    Model(String),
    Text(String),
    Tool(String),
    Done(Result<(), String>),
}

#[cfg(not(windows))]
pub fn executable() -> PathBuf {
    let local = home().join(".local/bin/claude");
    if local.is_file() {
        return local;
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for p in std::env::split_paths(&paths).filter(|p| p.is_absolute()) {
            let exe = p.join("claude");
            if exe.is_file() {
                return exe;
            }
        }
    }
    // Desktop launchers may not source NVM's shell initialization.
    let mut bins = fs::read_dir(home().join(".nvm/versions/node"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path().join("bin/claude"))
        .filter(|p| p.is_file())
        .collect::<Vec<_>>();
    bins.sort();
    bins.pop().unwrap_or_else(|| "claude".into())
}
#[derive(Default)]
pub struct Options {
    pub model: String,
    pub effort: String,
    pub permissions: String,
}
pub fn start(
    dir: PathBuf,
    id: Option<String>,
    prompt: String,
    options: Options,
    tx: Sender<Event>,
    stop: Arc<AtomicBool>,
) -> (Input, thread::JoinHandle<()>) {
    let (input, rx) = std::sync::mpsc::channel();
    let sender = input.clone();
    let handle = thread::spawn(move || {
        let result =
            run(dir, id, prompt, options, &tx, stop, sender, rx).map_err(|e| e.to_string());
        let _ = tx.send(Event::Done(result));
    });
    (input, handle)
}
fn run(
    dir: PathBuf,
    id: Option<String>,
    prompt: String,
    options: Options,
    tx: &Sender<Event>,
    stop: Arc<AtomicBool>,
    sender: Input,
    rx: std::sync::mpsc::Receiver<Option<Value>>,
) -> io::Result<()> {
    #[cfg(windows)]
    let mut cmd = crate::platform::cli()?;
    #[cfg(not(windows))]
    let mut cmd = std::process::Command::new(executable());
    cmd.current_dir(dir).args([
        "-p",
        "--verbose",
        "--output-format",
        "stream-json",
        "--include-partial-messages",
        "--input-format",
        "stream-json",
        "--permission-prompt-tool",
        "stdio",
    ]);
    if !options.model.is_empty() {
        cmd.args(["--model", &options.model]);
    }
    if !options.effort.is_empty() {
        cmd.args(["--effort", &options.effort]);
    }
    if !options.permissions.is_empty() {
        cmd.args(["--permission-mode", &options.permissions]);
    }
    if let Some(id) = id {
        cmd.args(["--resume", &id]);
    }

    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| io::Error::other(format!("無法啟動 claude，請確認 CLI 和專案路徑：{e}")))?;
    let mut stdin = child.stdin.take().unwrap();
    let _ = sender.send(Some(
        serde_json::json!({"type":"user","message":{"role":"user","content":prompt}}),
    ));
    let writer = thread::spawn(move || -> io::Result<()> {
        while let Ok(Some(msg)) = rx.recv() {
            writeln!(stdin, "{msg}")?;
            stdin.flush()?;
        }
        Ok(())
    });
    let control = sender.clone();
    let stderr = child.stderr.take().unwrap();
    let errors = thread::spawn(move || {
        BufReader::new(stderr)
            .lines()
            .map_while(Result::ok)
            .last()
            .unwrap_or_default()
    });
    let stdout = child.stdout.take().unwrap();
    let out = tx.clone();
    let reader = thread::spawn(move || {
        let mut partial = false;
        let mut got_text = false;
        let mut outcome = Err(io::Error::other(
            "CLI 未回傳結果，請檢查 claude auth status",
        ));
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let Ok(row) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let send = |e| {
                let _ = out.send(e);
            };
            match row["type"].as_str().unwrap_or_default() {
                "control_request" => {
                    if let Some(p) = Permission::parse(&row) {
                        send(Event::Permission(p))
                    } else {
                        let _=control.send(Some(serde_json::json!({"type":"control_response","response":{"subtype":"error","request_id":row["request_id"],"error":"Unsupported request"}})));
                    }
                }
                "control_cancel_request" => {
                    if let Some(id) = row["request_id"].as_str() {
                        send(Event::Cancel(id.into()))
                    }
                }
                "system" if row["subtype"] == "init" => {
                    if let Some(model) = row["model"].as_str() {
                        send(Event::Model(model.into()))
                    }
                    if let Some(id) = row["session_id"].as_str() {
                        send(Event::Id(id.into()))
                    }
                }
                "stream_event" => {
                    let event = &row["event"];
                    if let Some(t) = event["delta"]["text"].as_str() {
                        partial = true;
                        got_text = true;
                        send(Event::Text(t.into()))
                    }
                }
                "assistant" => {
                    if let Some(parts) = row["message"]["content"].as_array() {
                        for b in parts {
                            if b["type"] == "tool_use" {
                                send(Event::Tool(b["name"].as_str().unwrap_or("tool").into()))
                            } else if !partial && let Some(t) = b["text"].as_str() {
                                got_text = true;
                                send(Event::Text(t.into()))
                            }
                        }
                    }
                    partial = false;
                }
                "result" => {
                    if let Some(id) = row["session_id"].as_str() {
                        send(Event::Id(id.into()))
                    }
                    let _ = control.send(None);
                    let t = row["result"].as_str().unwrap_or("");
                    if row["is_error"] == true || row["subtype"] != "success" {
                        outcome = Err(io::Error::other(
                            if t.is_empty() {
                                row["errors"][0].as_str().unwrap_or("Claude 執行失敗")
                            } else {
                                t
                            }
                            .to_owned(),
                        ))
                    } else {
                        if !got_text && !t.is_empty() {
                            send(Event::Text(t.into()))
                        }
                        if row["permission_denials"]
                            .as_array()
                            .is_some_and(|a| !a.is_empty())
                        {
                            send(Event::Tool("部分操作未獲授權".into()))
                        }
                        outcome = Ok(());
                    }
                }
                _ => {}
            }
        }
        outcome
    });
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            break child.wait()?;
        }
        thread::sleep(Duration::from_millis(35));
    };
    let _ = sender.send(None);
    let _ = writer.join();
    let err = errors.join().unwrap_or_default();
    let result = reader
        .join()
        .map_err(|_| io::Error::other("無法讀取 CLI 輸出"))?;
    if stop.load(Ordering::Relaxed) {
        return Err(io::Error::other("已停止"));
    }
    if !status.success() && !err.is_empty() {
        return Err(io::Error::other(err));
    }
    result?;
    if !status.success() {
        return Err(io::Error::other(status.to_string()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_append_and_replace() {
        let file = std::env::temp_dir().join(format!("nvt-append-{}.jsonl", std::process::id()));
        let mut f = fs::File::create_new(&file).unwrap();
        let mut cursor = Cursor::default();
        let line = br#"{"type":"user","message":{"content":"abc"}}"#;
        f.write_all(&line[..15]).unwrap();
        assert!(cursor.read(&file).unwrap().rows.is_empty());
        f.write_all(&line[15..]).unwrap();
        writeln!(f).unwrap();
        assert_eq!(cursor.read(&file).unwrap().rows, vec![(true, "abc".into())]);
        assert!(cursor.read(&file).unwrap().rows.is_empty());
        f.set_len(0).unwrap();
        assert!(cursor.read(&file).unwrap().reset);
        fs::remove_file(file).unwrap();
    }
    #[test]
    fn permission_is_scoped() {
        let row = serde_json::json!({"request_id":"abc","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"content":"test"},"permission_suggestions":[{"mode":"acceptEdits"}]}});
        let yes = Permission::parse(&row).unwrap().reply(true);
        assert_eq!(yes["response"]["request_id"], "abc");
        assert_eq!(
            yes["response"]["response"],
            serde_json::json!({"behavior":"allow","updatedInput":{"content":"test"}})
        );
        let no = Permission::parse(&row).unwrap().reply(false);
        assert_eq!(no["response"]["response"]["behavior"], "deny");
        assert!(
            Permission::parse(
                &serde_json::json!({"request_id":"abc","request":{"subtype":"other"}})
            )
            .is_none()
        );
    }
    #[test]
    fn colliding_folder_keys_and_incomplete_jsonl() {
        let dir = std::env::temp_dir().join(format!("nvt-check-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let encoded = dir.join("cli-version-dependent-folder");
        fs::create_dir(&encoded).unwrap();
        let file = encoded.join("04299515-3103-40ea-98f6-d400b29066da.jsonl");
        fs::write(&file,r#"{"type":"user","cwd":"/work/a_b","message":{"content":"first"}}
{"type":"user","isMeta":true,"message":{"content":"metadata"}}
{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"internal"},{"type":"text","text":"ok"}]}}
{"type":"custom-title","customTitle":"named"}
{"type":"partial""#).unwrap();
        assert!(scan(&dir, Path::new("/work/a-b")).unwrap().is_empty());
        let items = scan(&dir, Path::new("/work/a_b")).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "named");
        assert_eq!(
            Cursor::default().read(&file).unwrap().rows,
            vec![(true, "first".into()), (false, "ok".into())]
        );
        fs::remove_file(file).unwrap();
        fs::remove_dir(encoded).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
