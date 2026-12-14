#![cfg_attr(windows, windows_subsystem = "windows")]
mod claude;
#[cfg(feature = "heap-probe")]
mod heap_probe;
mod notifications;
mod platform;
mod preferences;
mod sources;
mod ssh;
mod terminal;
mod watch;
use claude::Event;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};
mod markdown;
mod ui;

use slint::{ComponentHandle, Model, SharedString, VecModel};
use std::{cell::RefCell, rc::Rc, time::Duration};
use ui::{App, Entry, Message};

const CHATS: usize = 0;

fn message(mine: bool, body: &str) -> Message {
    Message {
        mine,
        body: body.into(),
    }
}

struct Chat {
    shell: bool,
    remote_saved: bool,
    remote_missing: bool,
    remote_checked: bool,
    cursor: claude::Cursor,
    id: Option<String>,
    file: Option<PathBuf>,
    group: usize,
    title: SharedString,
    messages: Rc<VecModel<Message>>,
    draft: SharedString,
    terminal_draft: SharedString,
}

impl Chat {
    fn new(group: usize, title: &str, messages: Vec<Message>) -> Self {
        Self {
            shell: false,
            remote_saved: false,
            remote_missing: false,
            remote_checked: false,
            cursor: Default::default(),
            id: None,
            file: None,
            group,
            title: title.into(),
            messages: Rc::new(VecModel::from(messages)),
            draft: SharedString::new(),
            terminal_draft: SharedString::new(),
        }
    }
}

struct Project {
    remote: Option<ssh::Remote>,
    dir: PathBuf,
    open: bool,
}
struct Job {
    input: claude::Input,
    requests: std::collections::VecDeque<claude::Permission>,
    rx: mpsc::Receiver<Event>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    response: String,
    row: Option<usize>,
    pending_id: Option<String>,
    prompt: String,
}
impl Job {
    fn show_prompt(&self, app: &App) {
        if let Some(req) = self.requests.front() {
            #[cfg(feature = "heap-probe")]
            heap_probe::sample();
            app.set_tool(req.tool.as_str().into());
            app.set_args(
                serde_json::to_string_pretty(&req.input)
                    .unwrap_or_default()
                    .into(),
            );
            app.set_permission_id(req.id.as_str().into());
        } else {
            app.set_permission_id("".into());
            app.set_args("".into());
            app.set_tool("".into());
        }
    }
    fn answer(&mut self, app: &App, id: &str, allow: bool) {
        if self.stop.load(Ordering::Relaxed) || self.requests.front().is_none_or(|r| r.id != id) {
            return;
        }
        let req = self.requests.pop_front().unwrap();
        if self.input.send(Some(req.reply(allow))).is_err() {
            self.stop.store(true, Ordering::Relaxed);
        }
        self.show_prompt(app);
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
struct State {
    notifier: Option<notifications::Notifier>,
    sources: Vec<sources::Source>,
    source_cache: Arc<std::sync::Mutex<sources::Cache>>,
    source_busy: bool,
    source_seq: u64,
    source_last: std::time::Instant,
    remote_seq: u64,
    remote_inflight: bool,
    remote_last: std::time::Instant,
    terminal_mode: bool,
    closing_terminals: std::collections::HashMap<usize, Arc<AtomicBool>>,
    terminals: std::collections::HashMap<usize, terminal::Terminal>,
    projects: Vec<Project>,
    chats: Vec<Chat>,
    current: usize,
    job: Option<Job>,
    demo: bool,
    hidden: std::collections::HashSet<String>,
}
impl State {
    fn notify(&mut self, app: &App, index: usize, event: notifications::Event, test: bool) {
        let title = format!(
            "{} · {}",
            self.name(self.chats[index].group),
            self.chats[index].title
        );
        if let Some(notifier) = &mut self.notifier {
            notifier.send(app, index, event, &title, test);
        }
    }
    fn poll_notifications(&mut self, app: &App) {
        let events = self
            .terminals
            .iter()
            .flat_map(|(i, t)| t.notifications().into_iter().map(|e| (*i, e)))
            .collect::<Vec<_>>();
        for (i, event) in events {
            self.notify(app, i, event, false);
        }
    }

    fn detach_sources(&mut self) {
        self.source_cache
            .lock()
            .unwrap()
            .retain_sources(&self.sources);
        for (g, p) in self.projects.iter_mut().enumerate() {
            if let Some(r) = &mut p.remote
                && let Some(root) = &r.source
                && !self
                    .sources
                    .iter()
                    .any(|s| s.root == *root && s.host == r.host)
            {
                r.source = None;
                for c in self.chats.iter_mut().filter(|c| c.group == g) {
                    c.remote_checked = false;
                    c.file = None;
                }
            }
        }
    }
    fn source_list(&self, app: &App) {
        app.set_source_entries(
            self.sources
                .iter()
                .enumerate()
                .map(|(id, s)| ui::SourceEntry {
                    id: id as i32,
                    label: format!("{} · {}", s.host, s.root.display()).into(),
                })
                .collect::<Vec<_>>()
                .as_slice()
                .into(),
        );
    }
    fn refresh_sources(
        &mut self,
        app: &App,
        edit: Option<(usize, sources::Source)>,
        target: Option<usize>,
        focus: bool,
    ) {
        if self.source_busy {
            return;
        }
        self.source_seq = self.source_seq.wrapping_add(1);
        self.source_busy = true;
        self.source_last = std::time::Instant::now();
        app.set_source_busy(true);
        app.set_source_error("正在讀取 Session 來源…".into());
        let token = self.source_seq;
        let mut sources = self.sources.clone();
        let edit_index = edit.as_ref().map(|(i, _)| *i);
        let edited = edit.is_some();
        if let Some((i, s)) = edit {
            if let Some(old) = sources.get_mut(i) {
                *old = s
            } else {
                sources.push(s)
            }
        }
        let cache = self.source_cache.clone();
        let weak = app.as_weak();
        std::thread::spawn(move || {
            let results = sources
                .iter()
                .map(|s| {
                    let mut result = serde_json::json!({"root":s.root,"host":s.host});
                    match cache.lock().unwrap().scan(s) {
                        Ok(groups) => result["projects"] = groups.into(),
                        Err(e) => result["error"] = format!("{}：{e}", s.root.display()).into(),
                    }
                    result
                })
                .collect::<Vec<_>>();
            let event = serde_json::json!({"token":token,"sources":results,"edited":edited,"edit_index":edit_index,"target":target,"focus":focus});
            let _ = weak
                .upgrade_in_event_loop(move |a| a.invoke_source_result(event.to_string().into()));
        });
    }
    fn source_result(&mut self, app: &App, event: serde_json::Value) {
        if event["token"].as_u64() != Some(self.source_seq) {
            return;
        }
        self.source_busy = false;
        app.set_source_busy(false);
        let items = event["sources"].as_array().cloned().unwrap_or_default();
        let errors = items
            .iter()
            .filter_map(|s| s["error"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let edit_failed = event["edit_index"]
            .as_u64()
            .and_then(|i| items.get(i as usize))
            .is_some_and(|s| s["error"].is_string());
        if event["edited"] == true && !edit_failed {
            let sources = items
                .iter()
                .filter_map(sources::Source::from_value)
                .collect::<Vec<_>>();
            if let Err(e) = sources::save(&sources) {
                app.set_source_error(format!("儲存來源失敗：{e}").into());
                return;
            }
            self.sources = sources;
            self.detach_sources();
            self.source_list(app);
        } else if event["edited"] == true {
            self.source_cache
                .lock()
                .unwrap()
                .retain_sources(&self.sources);
            app.set_source_error(errors.into());
            return;
        }
        let mut groups =
            std::collections::BTreeMap::<(String, String), (PathBuf, Vec<serde_json::Value>)>::new(
            );
        for item in &items {
            if item["error"].is_string() {
                continue;
            }
            let Some(source) = sources::Source::from_value(item) else {
                continue;
            };
            for group in item["projects"].as_array().into_iter().flatten() {
                let Some(path) = group["path"].as_str() else {
                    continue;
                };
                let entry = groups
                    .entry((source.host.clone(), path.into()))
                    .or_insert_with(|| (source.root.clone(), vec![]));
                for session in group["sessions"].as_array().into_iter().flatten() {
                    if !entry.1.iter().any(|old| old["id"] == session["id"]) {
                        entry.1.push(session.clone())
                    }
                }
            }
        }
        for (g, p) in self.projects.iter().enumerate() {
            let Some(remote) = &p.remote else { continue };
            let scanned = remote.source.as_ref().is_some_and(|root| {
                items.iter().any(|s| {
                    s["host"] == remote.host
                        && s["root"].as_str() == root.to_str()
                        && !s["error"].is_string()
                })
            });
            if scanned && !groups.contains_key(&(remote.host.clone(), remote.path.clone())) {
                for c in self.chats.iter_mut().filter(|c| c.group == g) {
                    c.remote_missing |= c.remote_saved;
                    c.remote_saved = false;
                    c.remote_checked = true;
                }
            }
        }
        let count = groups.len();
        for ((host, path), (root, sessions)) in groups {
            let data = serde_json::json!({"path":path,"sessions":sessions});
            let remote = ssh::Remote {
                host,
                path,
                cli: "claude".into(),
                source: Some(root),
            };
            self.merge_remote(app, remote, &data, None, false);
        }
        self.sidebar(app);
        self.save_remote(app);
        app.set_source_error(if errors.is_empty() {
            format!("已讀取 {count} 個 Linux Project；點選 Session 透過 SSH 繼續。").into()
        } else {
            errors.clone().into()
        });
        app.set_notice(errors.into());
        if let Some(i) = event["target"]
            .as_u64()
            .map(|i| i as usize)
            .filter(|&i| i < self.chats.len())
        {
            // A missing/disconnected source must not silently turn resume into a new session.
            let source = self.projects[self.chats[i].group]
                .remote
                .as_ref()
                .and_then(|r| r.source.as_ref());
            let failed = source.is_some_and(|root| {
                items
                    .iter()
                    .any(|s| s["error"].is_string() && s["root"].as_str() == root.to_str())
            });
            if !failed {
                self.switch(app, i)
            }
        }
    }

    fn remote_request(
        &mut self,
        app: &App,
        host: String,
        action: &'static str,
        path: String,
        target: Option<usize>,
        focus: bool,
    ) {
        if self.remote_inflight {
            return;
        }
        self.remote_seq = self.remote_seq.wrapping_add(1);
        self.remote_inflight = true;
        self.remote_last = std::time::Instant::now();
        app.set_remote_busy(true);
        app.set_remote_error("正在連線…".into());
        ssh::dispatch(
            app.as_weak(),
            host,
            action,
            path,
            self.remote_seq,
            target,
            focus,
        );
    }
    fn remote_group(&mut self, app: &App, g: usize, target: Option<usize>, focus: bool) {
        if let Some(remote) = self.projects[g].remote.clone() {
            if remote.source.is_some() {
                self.refresh_sources(
                    app,
                    None,
                    target.or_else(|| {
                        if focus {
                            self.chats.iter().position(|c| c.group == g)
                        } else {
                            None
                        }
                    }),
                    focus,
                );
                return;
            }
            self.remote_request(app, remote.host, "project", remote.path, target, focus);
        }
    }
    fn remote_result(&mut self, app: &App, event: serde_json::Value) {
        if event["token"].as_u64() != Some(self.remote_seq) {
            return;
        }
        self.remote_inflight = false;
        app.set_remote_busy(false);
        if let Some(error) = event["error"].as_str() {
            app.set_remote_error(error.into());
            app.set_notice(error.into());
            return;
        }
        app.set_notice("".into());
        app.set_remote_error("".into());
        let data = &event["data"];
        if event["action"] == "browse" {
            let mut dirs = vec![];
            if let Some(parent) = data["parent"].as_str() {
                dirs.push(ui::RemoteDir {
                    name: ".. 上一層".into(),
                    path: parent.into(),
                });
            }
            if let Some(items) = data["dirs"].as_array() {
                for d in items {
                    if let (Some(name), Some(path)) = (d["name"].as_str(), d["path"].as_str()) {
                        dirs.push(ui::RemoteDir {
                            name: name.into(),
                            path: path.into(),
                        });
                    }
                }
            }
            app.set_remote_dirs(dirs.as_slice().into());
            app.set_remote_path(data["path"].as_str().unwrap_or("~").into());
            if data["truncated"] == true {
                app.set_remote_error("只顯示前 1,000 個子資料夾，可直接輸入完整路徑".into())
            }
            return;
        }
        let remote = ssh::Remote {
            host: event["host"].as_str().unwrap_or_default().into(),
            path: data["path"].as_str().unwrap_or_default().into(),
            cli: data["cli"].as_str().unwrap_or_default().into(),
            source: event["source"].as_str().map(PathBuf::from),
        };
        self.merge_remote(
            app,
            remote,
            data,
            event["target"].as_u64().map(|i| i as usize),
            event["focus"] == true,
        );
        self.save_remote(app);
    }
    fn merge_remote(
        &mut self,
        app: &App,
        remote: ssh::Remote,
        data: &serde_json::Value,
        target: Option<usize>,
        focus: bool,
    ) {
        let g = match self.projects.iter().position(|p| {
            p.remote
                .as_ref()
                .is_some_and(|r| r.host == remote.host && r.path == remote.path)
        }) {
            Some(g) => g,
            None => {
                self.projects.push(Project {
                    dir: PathBuf::from(&remote.path),
                    open: true,
                    remote: Some(remote.clone()),
                });
                self.projects.len() - 1
            }
        };
        self.projects[g].remote = Some(remote);
        if focus {
            self.projects[g].open = true;
        }
        let ids = data["sessions"].as_array().cloned().unwrap_or_default();
        for chat in self.chats.iter_mut().filter(|c| c.group == g) {
            chat.remote_missing |= chat.remote_saved;
            chat.remote_saved = false;
            chat.remote_checked = true;
        }
        for item in ids {
            let Some(id) = item["id"]
                .as_str()
                .filter(|s| uuid::Uuid::parse_str(s).is_ok())
            else {
                continue;
            };
            let title = item["title"].as_str().unwrap_or(id);
            if let Some(c) = self
                .chats
                .iter_mut()
                .find(|c| c.group == g && c.id.as_deref() == Some(id))
            {
                c.title = title.into();
                c.file = None;
                c.remote_missing = false;
                c.remote_saved = true;
                c.remote_checked = true;
            } else {
                let mut c = Chat::new(g, title, vec![]);
                c.id = Some(id.into());
                c.file = None;
                c.remote_missing = false;
                c.remote_saved = true;
                c.remote_checked = true;
                self.chats.push(c);
            }
        }
        self.terminal_mode = true;
        app.set_terminal_mode(true);
        if focus {
            app.set_remote_open(false);
        }
        if let Some(i) = target.filter(|&i| i < self.chats.len() && self.chats[i].group == g) {
            self.switch(app, i);
        } else if focus {
            self.show_group(app, g);
        } else {
            self.sidebar(app);
            self.terminal_tabs(app);
        }
    }
    fn save_remote(&self, app: &App) {
        let remote_values = self
            .projects
            .iter()
            .filter_map(|p| p.remote.as_ref().map(ssh::Remote::value))
            .collect::<Vec<_>>();
        let saved = (|| -> io::Result<()> {
            fs::create_dir_all(claude::data())?;
            fs::write(
                claude::data().join("remote-projects.json"),
                serde_json::to_vec(&remote_values)?,
            )?;
            Ok(())
        })();
        if let Err(e) = saved {
            app.set_notice(format!("遠端清單未能儲存：{e}").into());
        }
    }
    fn hidden_key(&self, i: usize) -> Option<String> {
        let chat = self.chats.get(i)?;
        let id = chat.id.as_ref()?;
        Some(if let Some(r) = &self.projects[chat.group].remote {
            format!("ssh:{}:{}:{}", r.host, r.path, id)
        } else {
            id.clone()
        })
    }
    fn terminal_tabs(&self, app: &App) {
        let mut ids = self.terminals.keys().copied().collect::<Vec<_>>();
        ids.sort_unstable();
        let tabs = ids
            .into_iter()
            .map(|id| ui::TermTab {
                id: id as i32,
                active: id == self.current,
                title: format!(
                    "{} {}",
                    if self.terminals[&id].alive() {
                        "●"
                    } else {
                        "○"
                    },
                    self.chats[id].title
                )
                .into(),
            })
            .collect::<Vec<_>>();
        app.set_terminal_tabs(tabs.as_slice().into());
    }
    fn terminal_open(&mut self, app: &App) {
        if !self.terminal_mode {
            return;
        }
        let i = self.current;
        if self
            .closing_terminals
            .get(&i)
            .is_some_and(|alive| alive.load(Ordering::Relaxed))
        {
            app.set_terminal_status("終端正在關閉，請稍後再開啟".into());
            return;
        }
        self.closing_terminals.remove(&i);
        if self.terminals.contains_key(&i) {
            self.terminal_frame(app, true);
            app.invoke_focus_terminal();
            return;
        }
        let g = self.chats[i].group;
        if self.projects[g].remote.is_some()
            && self.chats[i].id.is_some()
            && !self.chats[i].remote_checked
        {
            self.remote_group(app, g, Some(i), false);
            return;
        }
        let c = &mut self.chats[i];
        if c.remote_missing && !c.shell {
            app.set_terminal_status("Session 已不在來源中，請確認掛載資料夾或重整清單。".into());
            return;
        }
        let dir = &self.projects[c.group].dir;
        if c.group == 0
            && let Err(e) = fs::create_dir_all(dir)
        {
            app.set_terminal_status(e.to_string().into());
            return;
        }
        let resume = c.id.is_some()
            && if self.projects[c.group].remote.is_some() {
                c.remote_saved
            } else {
                c.file.as_ref().is_some_and(|f| f.is_file())
            };
        let id =
            c.id.clone()
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let (r, k) = terminal_size(app);
        let launched = if let Some(remote) = &self.projects[c.group].remote {
            terminal::Terminal::launch_remote(
                remote,
                &id,
                resume,
                c.shell,
                r,
                k,
                app.get_notify_done() || app.get_notify_permission(),
            )
        } else if c.shell {
            terminal::Terminal::launch_shell(dir, r, k)
        } else {
            terminal::Terminal::launch(
                dir,
                &id,
                resume,
                r,
                k,
                app.get_notify_done() || app.get_notify_permission(),
            )
        };
        match launched {
            Ok(term) => {
                if !c.shell {
                    c.id = Some(id);
                }
                self.terminals.insert(i, term);
                self.terminal_tabs(app);
                self.terminal_frame(app, true);
                self.sidebar(app);
                app.invoke_focus_terminal();
            }
            Err(e) => {
                app.set_terminal_status(format!("無法開啟終端：{e}").into());
            }
        }
    }
    fn terminal_frame(&self, app: &App, force: bool) {
        let Some(term) = self.terminals.get(&self.current) else {
            if !force {
                return;
            }
            app.set_terminal_connected(false);
            app.set_terminal_cursor_visible(false);
            app.set_terminal_cells(Default::default());
            app.set_terminal_text("".into());
            app.set_terminal_status("終端已關閉，對話紀錄仍保留。按「重新開啟」繼續。".into());
            return;
        };
        if app.get_terminal_connected() != term.alive() {
            self.terminal_tabs(app);
            self.sidebar(app);
        }
        app.set_terminal_connected(term.alive());
        app.set_terminal_status(
            term.status()
                .unwrap_or_else(|| {
                    format!(
                        "PID {} · Ctrl+C 中斷 · Ctrl+V 貼上 · Shift+PageUp 回看",
                        term.pid.unwrap_or(0)
                    )
                })
                .into(),
        );
        if let Some(frame) = term.frame(force) {
            app.set_terminal_cells(frame.cells.as_slice().into());
            app.set_terminal_text(frame.text.into());
            app.set_terminal_cursor_row(frame.cursor.0 as i32);
            app.set_terminal_cursor_col(frame.cursor.1 as i32);
            app.set_terminal_cursor_visible(frame.cursor_visible);
            if frame.scrollback > 0 {
                app.set_terminal_status(
                    format!("回看 {} 行 · 按「回到最新」繼續輸入", frame.scrollback).into(),
                )
            }
        }
    }
    fn terminal_close(&mut self, app: &App, id: usize) {
        if let Some(c) = self.chats.get_mut(id) {
            c.remote_checked = false;
        }
        if let Some(term) = self.terminals.remove(&id) {
            self.closing_terminals.insert(id, term.lifetime());
            drop(term);
        }
        if id == self.current {
            self.terminal_frame(app, true)
        }
        self.terminal_tabs(app);
        self.sidebar(app);
    }
    fn live() -> Self {
        let dir = claude::data().join("chats");
        let mut state = Self {
            notifier: None,
            sources: sources::load(),
            source_cache: Default::default(),
            source_busy: false,
            source_seq: 0,
            source_last: std::time::Instant::now() - Duration::from_secs(30),
            remote_seq: 0,
            remote_inflight: false,
            remote_last: std::time::Instant::now(),
            terminal_mode: false,
            closing_terminals: Default::default(),
            terminals: Default::default(),
            projects: vec![Project {
                dir,
                open: true,
                remote: None,
            }],
            chats: vec![Chat::new(0, "新對話", vec![])],
            current: 0,
            job: None,
            demo: false,
            hidden: fs::read(claude::data().join("hidden.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default(),
        };
        let _ = state.sync(0);
        if let Ok(bytes) = fs::read(claude::data().join("projects.json"))
            && let Ok(paths) = serde_json::from_slice::<Vec<PathBuf>>(&bytes)
        {
            for path in paths {
                if path.is_dir() {
                    let _ = state.add(&path, false);
                }
            }
        }
        if let Ok(bytes) = fs::read(claude::data().join("remote-projects.json"))
            && let Ok(values) = serde_json::from_slice::<Vec<serde_json::Value>>(&bytes)
        {
            for remote in values.iter().filter_map(ssh::Remote::from_value) {
                state.projects.push(Project {
                    dir: PathBuf::from(&remote.path),
                    open: false,
                    remote: Some(remote),
                });
            }
        }
        state.detach_sources();
        state
    }
    fn sync(&mut self, g: usize) -> io::Result<()> {
        if self.projects[g].remote.is_some() {
            return Ok(());
        }
        let mut index = std::collections::HashMap::new();
        for (i, c) in self.chats.iter().enumerate() {
            if c.group == g
                && let Some(id) = &c.id
            {
                index.insert(id.clone(), i);
            }
        }
        for item in claude::list(&self.projects[g].dir)? {
            if let Some(&i) = index.get(&item.id) {
                let chat = &mut self.chats[i];
                chat.file = Some(item.file);
                chat.title = item.title.into();
            } else {
                let mut chat = Chat::new(g, &item.title, vec![]);
                chat.id = Some(item.id);
                chat.file = Some(item.file);
                self.chats.push(chat);
            }
        }
        Ok(())
    }
    fn add(&mut self, path: &Path, save: bool) -> io::Result<usize> {
        let dir = platform::canonical(path)?;
        if !dir.is_dir() {
            return Err(io::Error::other("請選擇資料夾"));
        }
        let group = if let Some(i) = self
            .projects
            .iter()
            .position(|p| p.remote.is_none() && p.dir == dir)
        {
            i
        } else {
            self.projects.push(Project {
                dir,
                open: save,
                remote: None,
            });
            self.projects.len() - 1
        };
        self.sync(group)?;
        if save {
            self.projects[group].open = true;
            let paths = self
                .projects
                .iter()
                .skip(1)
                .filter(|p| p.remote.is_none())
                .map(|p| &p.dir)
                .collect::<Vec<_>>();
            let data = claude::data();
            fs::create_dir_all(&data)?;
            let temp = data.join(format!("projects-{}.tmp", std::process::id()));
            fs::write(&temp, serde_json::to_vec(&paths)?)?;
            fs::rename(temp, data.join("projects.json"))?;
        }
        Ok(group)
    }
    fn open(&mut self, app: &App, path: &Path) {
        match self.add(path, true) {
            Ok(g) => self.show_group(app, g),
            Err(e) => app.set_notice(e.to_string().into()),
        }
    }
    fn show_group(&mut self, app: &App, g: usize) {
        if let Some(i) = self.chats.iter().enumerate().position(|(i, c)| {
            c.group == g
                && (app.get_show_hidden()
                    || self
                        .hidden_key(i)
                        .is_none_or(|key| !self.hidden.contains(&key)))
        }) {
            self.switch(app, i)
        } else {
            self.create(app, g)
        }
    }
    fn create(&mut self, app: &App, g: usize) {
        let i = self.chats.len();
        self.chats.push(Chat::new(g, "新對話", vec![]));
        self.switch(app, i);
    }
    fn name(&self, g: usize) -> SharedString {
        if g == 0 {
            return "獨立對話".into();
        }
        if let Some(r) = &self.projects[g].remote {
            return format!(
                "{} · {}",
                r.host,
                r.path.rsplit('/').find(|s| !s.is_empty()).unwrap_or("/")
            )
            .into();
        }
        let path = &self.projects[g].dir;
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .as_ref()
            .into()
    }
    fn sidebar(&self, app: &App) {
        let mut rows = vec![Entry {
            title: "專案".into(),
            id: -1,
            ..Default::default()
        }];
        for g in (1..self.projects.len()).chain([0]) {
            if g == 0 {
                rows.push(Entry {
                    title: self.name(0),
                    id: -1,
                    ..Default::default()
                })
            } else {
                rows.push(Entry {
                    title: self.name(g),
                    group: true,
                    expanded: self.projects[g].open,
                    id: -2 - g as i32,
                    ..Default::default()
                });
                if !self.projects[g].open {
                    continue;
                }
            }
            for (i, c) in self.chats.iter().enumerate().filter(|(_, c)| c.group == g) {
                if !app.get_show_hidden()
                    && self
                        .hidden_key(i)
                        .is_some_and(|key| self.hidden.contains(&key))
                {
                    continue;
                }
                if (c.remote_missing
                    || (self.projects[g].remote.is_none()
                        && c.file.as_ref().is_some_and(|p| !p.is_file())))
                    && c.draft.is_empty()
                    && i != self.current
                    && !self.terminals.contains_key(&i)
                {
                    continue;
                }
                rows.push(Entry {
                    title: if self.terminals.contains_key(&i) {
                        format!("● {}", c.title).into()
                    } else if self
                        .hidden_key(i)
                        .is_some_and(|key| self.hidden.contains(&key))
                    {
                        format!("(隱藏) {}", c.title).into()
                    } else {
                        c.title.clone()
                    },
                    nested: g != 0,
                    active: self.current == i,
                    id: i as i32,
                    ..Default::default()
                });
            }
        }
        app.set_entries(rows.as_slice().into());
    }
    fn switch(&mut self, app: &App, i: usize) {
        if self.job.is_some() {
            return;
        }
        app.set_notice("".into());
        app.set_actual_model("".into());
        self.chats[self.current].draft = app.get_draft();
        self.chats[self.current].terminal_draft = app.get_terminal_draft();
        if !self.demo && i != self.current && self.chats[self.current].file.is_some() {
            self.chats[self.current].messages = Rc::default();
        }
        self.current = i;
        let c = &mut self.chats[i];
        if !self.terminal_mode
            && self.projects[c.group].remote.is_none()
            && let Some(path) = &c.file
        {
            c.cursor = Default::default();
            match c.cursor.read(path) {
                Ok(rows) => {
                    c.messages = Rc::new(VecModel::from(
                        rows.rows
                            .into_iter()
                            .map(|(mine, text)| message(mine, &text))
                            .collect::<Vec<_>>(),
                    ))
                }
                Err(e) => app.set_notice(format!("無法載入歷史紀錄：{e}").into()),
            }
        }
        let g = c.group;
        self.projects[g].open = true;
        app.set_heading(c.title.clone());
        app.set_draft(c.draft.clone());
        app.set_terminal_draft(c.terminal_draft.clone());
        app.set_messages(c.messages.clone().into());
        app.set_project(self.name(g));
        app.set_in_project(g != 0);
        app.set_remote_project(self.projects[g].remote.is_some());
        app.set_location(if let Some(r) = &self.projects[g].remote {
            format!("ssh {} · {}", r.host, r.path).into()
        } else {
            self.projects[g].dir.to_string_lossy().as_ref().into()
        });
        self.sidebar(app);
        if self.terminal_mode {
            if let Some(t) = self.terminals.get(&i) {
                let (r, c) = terminal_size(app);
                let _ = t.resize(r, c);
            }
            self.terminal_open(app);
        } else {
            scroll_end(app);
        }
    }
    fn changed(&mut self, app: &App, path: &Path) -> io::Result<()> {
        let all = path.as_os_str().is_empty();
        let active = self.current;
        let group = self.chats[active].group;
        let current = all || self.chats[active].file.as_deref() == Some(path);
        let mut title_changed = false;
        if current && self.job.is_none() && !self.terminal_mode {
            let chat = &mut self.chats[active];
            if let Some(file) = &chat.file {
                if !file.exists() {
                    app.set_notice("這段對話已移除，無法繼續傳送".into());
                } else {
                    let pinned = app.get_at_end();
                    let update = chat.cursor.read(file)?;
                    if update.reset {
                        chat.messages.set_vec(vec![])
                    }
                    let appended = !update.rows.is_empty();
                    for (mine, text) in update.rows {
                        chat.messages.push(message(mine, &text))
                    }
                    if let Some(title) = update.title {
                        title_changed = true;
                        chat.title = title.into();
                        app.set_heading(chat.title.clone());
                    }
                    if pinned && appended {
                        scroll_end(app);
                    }
                }
            }
        }
        let before = self.chats.len();
        if !all && !path.exists() {
            self.sidebar(app);
        }
        if !current || all || self.terminal_mode {
            for g in 0..self.projects.len() {
                if !self.projects[g].open || (self.job.is_some() && g == group) {
                    continue;
                }
                if self.projects[g].remote.is_some() {
                    continue;
                }
                let dir = &self.projects[g].dir;
                if all {
                    self.sync(g)?;
                } else if claude::matches_folder(dir, path)
                    && path.is_file()
                    && let Some((_, item)) = claude::inspect(path, dir)?
                {
                    if let Some(c) = self.chats.iter_mut().find(|c| {
                        c.group == g
                            && (c.file.as_deref() == Some(path)
                                || c.id.as_deref() == Some(item.id.as_str()))
                    }) {
                        title_changed = c.title != item.title;
                        c.title = item.title.into();
                        c.file = Some(item.file);
                    } else {
                        let mut c = Chat::new(g, &item.title, vec![]);
                        c.id = Some(item.id);
                        c.file = Some(item.file);
                        self.chats.push(c);
                    }
                }
            }
        }
        let c = &self.chats[active];
        if !self.terminal_mode
            && self.job.is_none()
            && group != 0
            && c.id.is_none()
            && c.messages.row_count() == 0
            && app.get_draft().is_empty()
            && let Some(i) = (before..self.chats.len()).find(|&i| self.chats[i].group == group)
        {
            self.switch(app, i);
        } else if before != self.chats.len() || all || title_changed {
            self.sidebar(app);
        }
        if self.terminal_mode {
            self.terminal_tabs(app);
            app.set_heading(self.chats[active].title.clone());
        }
        Ok(())
    }
    fn send(&mut self, app: &App) {
        let draft = app.get_draft();
        if draft.trim().is_empty() || self.job.is_some() {
            return;
        }
        let c = &mut self.chats[self.current];
        let dir = &self.projects[c.group].dir;
        if !self.demo {
            if c.group == 0
                && let Err(e) = fs::create_dir_all(dir)
            {
                app.set_notice(e.to_string().into());
                return;
            }
            if !dir.is_dir()
                || (c.group != 0 && platform::canonical(dir).ok().as_ref() != Some(dir))
                || c.file.as_ref().is_some_and(|f| !f.is_file())
            {
                app.set_notice("原專案或對話檔已不存在，請重新開啟專案".into());
                return;
            }
        }
        if c.messages.row_count() == 0 {
            c.title = draft
                .trim()
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(40)
                .collect::<String>()
                .into();
            app.set_heading(c.title.clone());
        }
        c.messages.push(message(true, &draft));
        if self.demo {
            c.messages.push(message(false, "離線示範回覆。"))
        } else {
            let (tx, rx) = mpsc::channel();
            let stop = Arc::new(AtomicBool::new(false));
            let (input, thread) = claude::start(
                dir.clone(),
                c.id.clone(),
                draft.to_string(),
                claude::Options {
                    model: app.get_model_choice().to_string(),
                    effort: ["", "low", "medium", "high", "xhigh", "max"]
                        [app.get_effort_index() as usize]
                        .into(),
                    permissions: ["", "manual", "acceptEdits", "auto", "plan"]
                        [app.get_permission_index() as usize]
                        .into(),
                },
                tx,
                stop.clone(),
            );
            self.job = Some(Job {
                input,
                requests: Default::default(),
                rx,
                stop,
                thread: Some(thread),
                response: String::new(),
                row: None,
                pending_id: None,
                prompt: draft.to_string(),
            });
            app.set_busy(true);
            app.set_notice("Claude 正在回覆…".into());
        }
        app.set_draft("".into());
        self.sidebar(app);
        scroll_end(app);
    }
    fn poll(&mut self, app: &App) {
        let Some(job) = &mut self.job else { return };
        let c = &mut self.chats[self.current];
        let mut dirty = false;
        let mut done = None;
        let mut permission_notification = false;
        while let Ok(ev) = job.rx.try_recv() {
            match ev {
                Event::Permission(p) => {
                    if !job.stop.load(Ordering::Relaxed) {
                        permission_notification = true;
                        job.requests.push_back(p);
                        job.show_prompt(app)
                    }
                }
                Event::Cancel(id) => {
                    job.requests.retain(|p| p.id != id);
                    job.show_prompt(app)
                }
                Event::Model(model) => app.set_actual_model(model.into()),
                Event::Id(id) => job.pending_id = Some(id),
                Event::Tool(t) => {
                    job.response.push_str(&format!("\n\n工具 · {t}\n\n"));
                    dirty = true
                }
                Event::Text(t) => {
                    job.response.push_str(&t);
                    dirty = true
                }
                Event::Done(r) => {
                    done = Some(r);
                    break;
                }
            }
        }
        if dirty {
            let msg = message(false, &job.response);
            if let Some(i) = job.row {
                c.messages.set_row_data(i, msg)
            } else {
                job.row = Some(c.messages.row_count());
                c.messages.push(msg);
            }
            app.invoke_jump(c.messages.row_count() as i32 - 1);
        }
        let completed =
            done.as_ref().is_some_and(|r| r.is_ok()) && !job.stop.load(Ordering::Relaxed);
        if let Some(result) = done {
            job.requests.clear();
            job.show_prompt(app);
            app.set_busy(false);
            let g = c.group;
            if let Some(id) = job.pending_id.take()
                && (result.is_ok()
                    || claude::list(&self.projects[g].dir)
                        .is_ok_and(|v| v.iter().any(|s| s.id == id)))
            {
                c.id = Some(id)
            }
            match result {
                Ok(()) => app.set_notice("".into()),
                Err(e) => {
                    let reason = e.to_string();
                    let info = if reason.contains("login")
                        || reason.contains("logged in")
                        || reason.contains("authentication")
                    {
                        "請在 Terminal 執行 claude auth login，再重新送出。"
                    } else {
                        &reason
                    };
                    app.set_notice(info.into());
                    if app.get_draft().is_empty() {
                        app.set_draft(job.prompt.as_str().into())
                    }
                    if job.row.is_none() {
                        c.messages.remove(c.messages.row_count() - 1);
                    }
                }
            }
            self.job = None;
            if let Err(e) = self.sync(g) {
                app.set_notice(format!("讀取對話清單失敗：{e}").into());
            }
            let chat = &mut self.chats[self.current];
            if let Some(file) = &chat.file {
                let _ = chat.cursor.mark_end(file);
            }
            self.sidebar(app);
            scroll_end(app);
        }
        if completed {
            self.notify(app, self.current, notifications::Event::Done, false);
        }
        if permission_notification
            && self
                .job
                .as_ref()
                .is_some_and(|j| !j.requests.is_empty() && !j.stop.load(Ordering::Relaxed))
        {
            self.notify(app, self.current, notifications::Event::Permission, false);
        }
    }
    fn demo() -> Self {
        let answer = message(
            false,
            "可以先分成**三個階段**檢查，從系統日誌確認裝置在哪一步停止。\n\n1.  偵測連接：檢查 USB 埠是否收到裝置接入事件。\n2.  裝置列舉：確認系統能讀到廠商與產品識別碼。\n3.  驅動綁定：檢查核心選用的驅動程式。\n\n```bash\ndmesg | grep -i usb\nlsusb\nlsusb -t\n```",
        );
        let mut chats = vec![Chat::new(
            0,
            "USB 裝置偵測流程",
            vec![
                message(true, "USB 裝置插入後沒有反應，該怎麼排查？"),
                answer,
                message(true, "如果 lsusb 看得到裝置呢？"),
                message(
                    false,
                    "代表系統已經辨識裝置。接著查看 `lsusb -t` 的 **Driver** 欄位，確認是否有驅動程式綁定。",
                ),
            ],
        )];
        for (group, title, question, reply) in [
            (
                0,
                "Kernel panic 分析",
                "先看哪段日誌？",
                "先找出第一次錯誤的時間點，再從呼叫堆疊確認當時的執行路徑。",
            ),
            (
                0,
                "Device Tree 設定",
                "如何檢查節點？",
                "對照板子的 DTS 和共用的 DTSI，確認節點狀態及引用關係。",
            ),
            (
                1,
                "開機流程",
                "U-Boot 的任務是什麼？",
                "初始化硬體，載入核心與裝置樹，再將控制權交給核心。",
            ),
            (
                2,
                "映像檔大小",
                "哪裡可以節省空間？",
                "可先統計各目錄的容量，找出佔空間最多的套件。",
            ),
            (
                3,
                "Python 筆記",
                "如何逐行讀檔？",
                "使用 with open 開啟檔案，再用 for 逐行迭代。",
            ),
            (
                3,
                "Linux 常用指令",
                "如何查看記憶體？",
                "free -h 可以顯示整體的記憶體使用概況。",
            ),
        ] {
            chats.push(Chat::new(
                group,
                title,
                vec![message(true, question), message(false, reply)],
            ));
        }
        for c in &mut chats {
            c.group = (c.group + 1) % 4;
        }
        Self {
            chats,
            notifier: None,
            sources: sources::load(),
            source_cache: Default::default(),
            source_busy: false,
            source_seq: 0,
            source_last: std::time::Instant::now() - Duration::from_secs(30),
            remote_seq: 0,
            remote_inflight: false,
            remote_last: std::time::Instant::now(),
            terminal_mode: false,
            closing_terminals: Default::default(),
            terminals: Default::default(),
            projects: ["", "linux-kernel", "u-boot", "rootfs"]
                .into_iter()
                .map(|s| Project {
                    remote: None,
                    dir: s.into(),
                    open: s == "linux-kernel",
                })
                .collect(),
            current: 0,
            job: None,
            demo: true,
            hidden: Default::default(),
        }
    }
}
fn scroll_end(app: &App) {
    let weak = app.as_weak();
    slint::Timer::single_shot(Duration::from_millis(50), move || {
        if let Some(app) = weak.upgrade() {
            let count = app.get_messages().row_count();
            if count > 0 {
                app.invoke_jump(count as i32 - 1);
            }
        }
    });
}

fn terminal_size(app: &App) -> (u16, u16) {
    (
        app.get_terminal_rows().clamp(6, 200) as u16,
        app.get_terminal_cols().clamp(20, 400) as u16,
    )
}
fn apply_preferences(app: &App, prefs: &preferences::Preferences) {
    app.set_ui_family(prefs.ui_font.as_str().into());
    app.set_code_family(prefs.terminal_font.as_str().into());
    app.set_ui_font_size(prefs.ui_size);
    app.set_terminal_font_size(prefs.terminal_size);
    app.set_compose_enabled(prefs.compose);
    app.set_dark(prefs.dark);
    app.set_side_width(prefs.sidebar_width);
    app.set_notify_done(prefs.notify_done);
    app.set_notify_permission(prefs.notify_permission);
    app.set_notify_background(prefs.notify_background);
}
fn main() -> Result<(), slint::PlatformError> {
    if notifications::emit_hook() {
        return Ok(());
    }
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .select()?;
    let app = App::new()?;

    #[cfg(windows)]
    {
        let fonts = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("Fonts");
        let family = if fonts.join("msjh.ttc").exists() {
            "Microsoft JhengHei UI"
        } else if fonts.join("NotoSansCJK-Regular.ttc").exists() {
            "Noto Sans CJK TC"
        } else if fonts.join("msyh.ttc").exists() {
            "Microsoft YaHei UI"
        } else {
            "Segoe UI"
        };
        app.set_ui_family(family.into());
        app.set_code_family(
            if fonts.join("consola.ttf").exists() {
                "Consolas"
            } else {
                family
            }
            .into(),
        );
    }
    let defaults = preferences::Preferences::defaults(&app.get_ui_family(), &app.get_code_family());
    match preferences::Preferences::load(defaults.clone()) {
        Ok(prefs) => apply_preferences(&app, &prefs),
        Err(e) => app.set_settings_error(format!("無法讀取設定：{e}").into()),
    }
    let weak = app.as_weak();
    app.on_apply_settings(move || {
        let app = weak.unwrap();
        let prefs = preferences::Preferences {
            ui_font: app.get_settings_ui_font().to_string(),
            ui_size: app.get_settings_ui_size(),
            terminal_font: app.get_settings_terminal_font().to_string(),
            terminal_size: app.get_settings_terminal_size(),
            compose: app.get_settings_compose(),
            dark: app.get_dark(),
            sidebar_width: app.get_side_width(),
            notify_done: app.get_notify_done(),
            notify_permission: app.get_notify_permission(),
            notify_background: app.get_notify_background(),
        };
        if prefs.ui_font.trim().is_empty() || prefs.terminal_font.trim().is_empty() {
            app.set_settings_error("字型名稱不能留空".into());
            return;
        }
        let prefs = prefs.normalized();
        match prefs.save() {
            Ok(()) => {
                apply_preferences(&app, &prefs);
                app.set_settings_error("".into());
                app.set_settings_open(false);
            }
            Err(e) => app.set_settings_error(format!("設定儲存失敗：{e}").into()),
        }
    });
    let weak = app.as_weak();
    app.on_reset_settings(move || {
        let app = weak.unwrap();
        app.set_settings_ui_font(defaults.ui_font.as_str().into());
        app.set_settings_terminal_font(defaults.terminal_font.as_str().into());
        app.set_settings_ui_size(defaults.ui_size);
        app.set_settings_terminal_size(defaults.terminal_size);
        app.set_settings_compose(defaults.compose);
        app.set_settings_error("".into());
    });
    app.on_render(markdown::render);
    if std::env::args().any(|s| s == "--dark") {
        app.set_dark(true);
    }
    let scenario = std::env::args()
        .skip(1)
        .find(|s| s != "--dark" && s != "--terminal" && s != "--chat-ui")
        .unwrap_or_default();
    let demo = matches!(scenario.as_str(), "--demo" | "--empty" | "--long");
    app.set_demo(demo);
    let mut state = if demo { State::demo() } else { State::live() };
    match scenario.as_str() {
        "--empty" => state.chats.push(Chat::new(CHATS, "新對話", vec![])),
        "--long" => {
            let messages = (1..=5000)
                .map(|i| {
                    let body = if i % 2 == 1 {
                        "請檢查本次開機的 USB 裝置列舉日誌。"
                    } else {
                        "已完成模擬檢查。裝置識別碼和驅動名稱相符，下一步可比對兩次啟動的時間差。"
                    };
                    message(i % 2 == 1, &format!("#{i}  {body}"))
                })
                .collect();
            state.chats.push(Chat::new(CHATS, "長對話測試", messages));
        }
        "" | "--demo" | "--project" => (),
        _ => panic!("usage: komugi-agent-workspace [--dark] [--demo|--empty|--long|--project DIR]"),
    }
    let notifier = notifications::Notifier::new(app.as_weak());
    {
        use i_slint_backend_winit::{EventResult, WinitWindowAccessor, winit};
        let focused = notifier.focused.clone();
        app.window().on_winit_window_event(move |_, event| {
            if let winit::event::WindowEvent::Focused(active) = event {
                focused.store(*active, Ordering::Relaxed);
            }
            EventResult::Propagate
        });
    }
    state.notifier = Some(notifier);
    state.switch(
        &app,
        if !matches!(scenario.as_str(), "--long" | "--empty") {
            0
        } else {
            state.chats.len() - 1
        },
    );

    if scenario == "--project" {
        if let Some(path) = std::env::args_os().skip_while(|x| x != "--project").nth(1) {
            state.open(&app, Path::new(&path))
        } else {
            app.set_notice("請指定 --project 資料夾".into())
        }
    }
    state.terminal_mode = !demo
        && !std::env::args().any(|a| a == "--chat-ui")
        && (cfg!(windows) || std::env::args().any(|a| a == "--terminal"));
    app.set_terminal_mode(state.terminal_mode);
    if state.terminal_mode {
        if scenario == "--project" {
            state.terminal_open(&app)
        } else {
            state.terminal_frame(&app, true)
        }
    }
    let state = Rc::new(RefCell::new(state));
    let s = state.clone();
    let weak = app.as_weak();
    app.on_notification_test(move || {
        let a = weak.unwrap();
        let mut state = s.borrow_mut();
        let current = state.current;
        state.notify(&a, current, notifications::Event::Done, true);
        a.set_notification_status("已送出測試通知；請檢查系統通知區。".into());
    });
    let weak = app.as_weak();
    app.on_notification_error(move |error| {
        let a = weak.unwrap();
        a.set_notification_status(format!("通知失敗：{error}").into());
    });
    let weak = app.as_weak();
    app.on_notification_save(move || {
        let a = weak.unwrap();
        let prefs = preferences::Preferences {
            ui_font: a.get_ui_family().to_string(),
            ui_size: a.get_ui_font_size(),
            terminal_font: a.get_code_family().to_string(),
            terminal_size: a.get_terminal_font_size(),
            compose: a.get_compose_enabled(),
            dark: a.get_dark(),
            sidebar_width: a.get_side_width(),
            notify_done: a.get_notify_done(),
            notify_permission: a.get_notify_permission(),
            notify_background: a.get_notify_background(),
        };
        match prefs.save() {
            Ok(()) => a.set_notification_open(false),
            Err(e) => a.set_notification_status(e.to_string().into()),
        }
    });
    let s = state.clone();
    let weak = app.as_weak();
    app.on_source_manage(move || {
        let a = weak.unwrap();
        s.borrow().source_list(&a);
        a.set_source_open(true);
    });
    let s = state.clone();
    let weak = app.as_weak();
    app.on_source_select(move |id| {
        let a = weak.unwrap();
        if let Some(source) = s.borrow().sources.get(id as usize) {
            a.set_source_selected(id);
            a.set_source_root(source.root.to_string_lossy().as_ref().into());
            a.set_source_host(format!("ssh {}", source.host).into());
        }
    });
    let s = state.clone();
    let weak = app.as_weak();
    app.on_source_save(move || {
        let a = weak.unwrap();
        let mut state = s.borrow_mut();
        let host = match ssh::parse_host(&a.get_source_host()) {
            Ok(h) => h,
            Err(e) => {
                a.set_source_error(e.to_string().into());
                return;
            }
        };
        let root = PathBuf::from(a.get_source_root().trim());
        if !root.is_absolute() {
            a.set_source_error("請輸入完整來源路徑，例如 I:/claude/projects".into());
            return;
        }
        let selected = a.get_source_selected();
        if state
            .sources
            .iter()
            .enumerate()
            .any(|(i, s)| i as i32 != selected && s.root == root && s.host == host)
        {
            a.set_source_error("這個來源與 SSH Host 已經加入".into());
            return;
        }
        let i = if selected < 0 {
            state.sources.len()
        } else {
            selected as usize
        };
        state.refresh_sources(&a, Some((i, sources::Source { root, host })), None, false);
    });
    let s = state.clone();
    let weak = app.as_weak();
    app.on_source_remove(move || {
        let a = weak.unwrap();
        let mut state = s.borrow_mut();
        let i = a.get_source_selected();
        if state.source_busy || i < 0 || i as usize >= state.sources.len() {
            return;
        }
        let mut sources = state.sources.clone();
        sources.remove(i as usize);
        if let Err(e) = sources::save(&sources) {
            a.set_source_error(e.to_string().into());
            return;
        }
        state.sources = sources;
        state.detach_sources();
        state.save_remote(&a);
        state.source_list(&a);
        a.set_source_selected(-1);
        a.set_source_root("".into());
        a.set_source_host("ssh ".into());
        a.set_source_error("已移除來源，SSH Project 與對話保留。".into());
    });
    let s = state.clone();
    let weak = app.as_weak();
    app.on_source_refresh(move || {
        s.borrow_mut()
            .refresh_sources(&weak.unwrap(), None, None, false)
    });
    let s = state.clone();
    let weak = app.as_weak();
    app.on_source_result(move |event| {
        if let Ok(event) = serde_json::from_str(&event) {
            s.borrow_mut().source_result(&weak.unwrap(), event)
        }
    });
    let weak = app.as_weak();
    app.on_source_pick(move || {
        let weak = weak.clone();
        std::thread::spawn(move || {
            let result = platform::pick();
            let _ = weak.upgrade_in_event_loop(move |a| match result {
                Ok(Some(path)) => a.set_source_root(path.to_string_lossy().as_ref().into()),
                Ok(None) => (),
                Err(e) => a.set_source_error(e.to_string().into()),
            });
        });
    });

    let s = state.clone();
    let weak = app.as_weak();
    app.on_remote_result(move |event| {
        if let Ok(event) = serde_json::from_str(&event) {
            s.borrow_mut().remote_result(&weak.unwrap(), event)
        }
    });
    let s = state.clone();
    let weak = app.as_weak();
    app.on_remote_browse(move || {
        let app = weak.unwrap();
        match ssh::parse_host(&app.get_remote_host()) {
            Ok(host) => s.borrow_mut().remote_request(
                &app,
                host,
                "browse",
                app.get_remote_path().to_string(),
                None,
                false,
            ),
            Err(e) => app.set_remote_error(e.to_string().into()),
        }
    });
    let s = state.clone();
    let weak = app.as_weak();
    app.on_remote_add(move || {
        let app = weak.unwrap();
        match ssh::parse_host(&app.get_remote_host()) {
            Ok(host) => s.borrow_mut().remote_request(
                &app,
                host,
                "project",
                app.get_remote_path().to_string(),
                None,
                true,
            ),
            Err(e) => app.set_remote_error(e.to_string().into()),
        }
    });
    let s = state.clone();
    let weak = app.as_weak();
    app.on_remote_cancel(move || {
        let app = weak.unwrap();
        let mut state = s.borrow_mut();
        state.remote_seq = state.remote_seq.wrapping_add(1);
        state.remote_inflight = false;
        app.set_remote_open(false);
        app.set_remote_busy(false);
    });
    let weak = app.as_weak();
    let s = state.clone();
    app.on_terminal_write(move |text, paste| {
        let a = weak.unwrap();
        let state = s.borrow();
        if let Some(t) = state.terminals.get(&state.current)
            && let Err(e) = t.write(&text, paste)
        {
            a.set_terminal_status(e.to_string().into())
        }
    });
    let weak = app.as_weak();
    let s = state.clone();
    app.on_terminal_key(move |key, c, alt, shift| {
        let a = weak.unwrap();
        let state = s.borrow();
        if let Some(t) = state.terminals.get(&state.current)
            && let Err(e) = t.key(&key, c, alt, shift)
        {
            a.set_terminal_status(e.to_string().into())
        }
    });
    let weak = app.as_weak();
    let s = state.clone();
    app.on_terminal_scroll(move |delta| {
        let state = s.borrow();
        if let Some(t) = state.terminals.get(&state.current) {
            t.scroll(delta);
            state.terminal_frame(&weak.unwrap(), true);
        }
    });
    let weak = app.as_weak();
    let s = state.clone();
    app.on_terminal_resize(move |_, _| {
        let a = weak.unwrap();
        let state = s.borrow();
        let (r, c) = terminal_size(&a);
        if let Some(t) = state.terminals.get(&state.current) {
            let _ = t.resize(r, c);
        }
    });
    let weak = app.as_weak();
    let s = state.clone();
    app.on_terminal_close(move |id| s.borrow_mut().terminal_close(&weak.unwrap(), id as usize));
    let weak = app.as_weak();
    let s = state.clone();
    app.on_terminal_open(move || {
        let a = weak.unwrap();
        let mut state = s.borrow_mut();
        let i = state.current;
        if state.terminals.get(&i).is_some_and(|t| !t.alive()) {
            state.terminals.remove(&i);
        }
        let g = state.chats[i].group;
        let _ = state.sync(g);
        state.terminal_open(&a);
    });
    let weak = app.as_weak();
    let s = state.clone();
    app.on_terminal_shell(move || {
        let app = weak.unwrap();
        let mut state = s.borrow_mut();
        let g = state.chats[state.current].group;
        let i = state.chats.len();
        let mut chat = Chat::new(
            g,
            if state.projects[g].remote.is_some() {
                "SSH Shell"
            } else if cfg!(windows) {
                "命令提示字元"
            } else {
                "Shell"
            },
            vec![],
        );
        chat.shell = true;
        state.chats.push(chat);
        state.switch(&app, i);
    });
    let terminal_timer = slint::Timer::default();
    {
        let weak = app.as_weak();
        let s = state.clone();
        terminal_timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(40),
            move || {
                if let Some(a) = weak.upgrade() {
                    let mut state = s.borrow_mut();
                    if !state.demo
                        && !state.sources.is_empty()
                        && !state.source_busy
                        && state.source_last.elapsed() > Duration::from_secs(10)
                    {
                        state.refresh_sources(&a, None, None, false);
                    }
                    state.poll_notifications(&a);
                    if state.terminal_mode {
                        state.terminal_frame(&a, false);
                        if !state.remote_inflight
                            && !a.get_remote_open()
                            && state.remote_last.elapsed() > Duration::from_secs(10)
                        {
                            let g = state.chats[state.current].group;
                            if state.projects[g]
                                .remote
                                .as_ref()
                                .is_some_and(|r| r.source.is_none())
                            {
                                state.remote_group(&a, g, None, false);
                            }
                        }
                    }
                }
            },
        );
    }
    let s = state.clone();
    let weak = app.as_weak();
    app.on_filter(move || s.borrow().sidebar(&weak.unwrap()));
    let s = state.clone();
    let weak = app.as_weak();
    app.on_hide_chat(move || {
        let app = weak.unwrap();
        let mut state = s.borrow_mut();
        if state.job.is_some() {
            return;
        }
        let current = state.current;
        let Some(id) = state.hidden_key(current) else {
            app.set_notice("送出第一則訊息後即可隱藏對話".into());
            return;
        };
        if !state.hidden.remove(&id) {
            state.hidden.insert(id.clone());
        }
        let result = (|| -> io::Result<()> {
            fs::create_dir_all(claude::data())?;
            fs::write(
                claude::data().join("hidden.json"),
                serde_json::to_vec(&state.hidden)?,
            )?;
            Ok(())
        })();
        if let Err(e) = result {
            app.set_notice(e.to_string().into());
            return;
        }
        if !app.get_show_hidden() && state.hidden.contains(&id) {
            let g = state.chats[current].group;
            state.show_group(&app, g);
        } else {
            state.sidebar(&app)
        }
    });
    let s = state.clone();
    let weak = app.as_weak();
    app.on_hide_session(move |i| {
        let a = weak.unwrap();
        let mut state = s.borrow_mut();
        if i < 0 || i as usize >= state.chats.len() || state.job.is_some() {
            return;
        }
        let Some(id) = state.hidden_key(i as usize) else {
            return;
        };
        let previously_hidden = state.hidden.remove(&id);
        if !previously_hidden {
            state.hidden.insert(id.clone());
        }
        let result = (|| -> io::Result<()> {
            fs::create_dir_all(claude::data())?;
            fs::write(
                claude::data().join("hidden.json"),
                serde_json::to_vec(&state.hidden)?,
            )?;
            Ok(())
        })();
        if let Err(e) = result {
            if previously_hidden {
                state.hidden.insert(id);
            } else {
                state.hidden.remove(&id);
            }
            a.set_notice(e.to_string().into());
        }
        state.sidebar(&a);
    });
    let weak = app.as_weak();
    let s = state.clone();
    app.on_select(move |id| {
        let app = weak.unwrap();
        let mut state = s.borrow_mut();
        if state.job.is_some() {
            return;
        }
        if id >= 0 {
            state.switch(&app, id as usize)
        } else if id < -1 {
            let g = (-id - 2) as usize;
            if state.projects[g].open {
                state.projects[g].open = false;
                state.sidebar(&app)
            } else {
                if state.projects[g].remote.is_some() {
                    state.remote_group(&app, g, None, true);
                    return;
                }
                if !state.demo
                    && let Err(e) = state.sync(g)
                {
                    app.set_notice(e.to_string().into());
                    return;
                }
                state.show_group(&app, g)
            }
        }
    });
    let weak = app.as_weak();
    let s = state.clone();
    app.on_pick(move || {
        let app = weak.unwrap();
        if app.get_busy() {
            return;
        }
        match platform::pick() {
            Ok(Some(dir)) => s.borrow_mut().open(&app, &dir),
            Ok(None) => (),
            Err(e) => {
                app.set_notice(format!("無法開啟選擇器：{e}，請用 --project DIR 啟動").into())
            }
        }
    });
    let weak = app.as_weak();
    let s = state.clone();
    app.on_refresh(move || {
        let app = weak.unwrap();
        let mut state = s.borrow_mut();
        if app.get_busy() {
            return;
        }
        let i = state.current;
        let g = state.chats[i].group;
        if state.projects[g].remote.is_some() {
            state.remote_group(&app, g, None, false);
            return;
        }
        match state.sync(g) {
            Ok(()) => state.switch(&app, i),
            Err(e) => app.set_notice(e.to_string().into()),
        }
    });
    let weak = app.as_weak();
    let s = state.clone();
    app.on_create(move |in_project| {
        let app = weak.unwrap();
        if app.get_busy() {
            return;
        }
        let mut state = s.borrow_mut();
        let g = if in_project {
            state.chats[state.current].group
        } else {
            0
        };
        state.create(&app, g);
    });
    let weak = app.as_weak();
    let s = state.clone();
    let timer = Rc::new(slint::Timer::default());
    app.on_send(move || {
        let app = weak.unwrap();
        s.borrow_mut().send(&app);
        if !app.get_busy() {
            return;
        }
        let weak = app.as_weak();
        let s = s.clone();
        let t = Rc::downgrade(&timer);
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(40),
            move || {
                let Some(app) = weak.upgrade() else { return };
                s.borrow_mut().poll(&app);
                if !app.get_busy()
                    && let Some(t) = t.upgrade()
                {
                    t.stop()
                }
            },
        );
    });
    let s = state.clone();
    let weak = app.as_weak();
    app.on_answer(move |id, allow| {
        if let Some(job) = &mut s.borrow_mut().job {
            job.answer(&weak.unwrap(), &id, allow)
        }
    });
    let s = state.clone();
    let weak = app.as_weak();
    app.on_cancel(move || {
        weak.unwrap().set_permission_id("".into());
        if let Some(job) = &s.borrow().job {
            job.stop.store(true, Ordering::Relaxed)
        }
    });
    if scenario == "--long" {
        for (index, row) in [0, 1250, 2500, 3750, 4999].into_iter().enumerate() {
            let weak = app.as_weak();
            slint::Timer::single_shot(Duration::from_millis(400 * (index + 1) as u64), move || {
                if let Some(app) = weak.upgrade() {
                    app.invoke_jump(row);
                }
            });
        }
    }
    if !demo {
        let weak = app.as_weak();
        let s = state.clone();
        app.on_changed(move |path| {
            let app = weak.unwrap();
            if let Err(e) = s.borrow_mut().changed(&app, Path::new(path.as_str())) {
                app.set_notice(format!("同步失敗：{e}").into())
            }
        });
        match watch::start(app.as_weak()) {
            Ok(()) => {
                app.set_watching(true);
                app.invoke_changed("".into())
            }
            Err(e) => app.set_notice(format!("監聽不可用，請手動重整：{e}").into()),
        }
    }
    let result = app.run();
    if !demo {
        let prefs = preferences::Preferences {
            ui_font: app.get_ui_family().to_string(),
            ui_size: app.get_ui_font_size(),
            terminal_font: app.get_code_family().to_string(),
            terminal_size: app.get_terminal_font_size(),
            compose: app.get_compose_enabled(),
            dark: app.get_dark(),
            sidebar_width: app.get_side_width(),
            notify_done: app.get_notify_done(),
            notify_permission: app.get_notify_permission(),
            notify_background: app.get_notify_background(),
        };
        if let Err(e) = prefs.save() {
            eprintln!("儲存外觀設定失敗：{e}");
        }
    }
    state.borrow_mut().job = None;
    state.borrow_mut().terminals.clear();
    state.borrow_mut().notifier = None;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drafts_and_replies_stay_in_their_chat() {
        slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name("software".into())
            .select()
            .unwrap();
        let app = App::new().unwrap();
        let mut state = State::demo();
        state.switch(&app, 0);
        app.set_draft("專案草稿".into());
        app.set_terminal_draft("第一個終端\n中文草稿".into());
        let other = state.chats.len();
        state.chats.push(Chat::new(CHATS, "新對話", vec![]));
        state.switch(&app, other);
        assert!(app.get_draft().is_empty());
        assert!(app.get_terminal_draft().is_empty());
        app.set_terminal_draft("第二個終端".into());
        state.send(&app);
        assert_eq!(app.get_messages().row_count(), 0);
        app.set_draft("測試".into());
        state.send(&app);
        assert_eq!(app.get_messages().row_count(), 2);
        assert_eq!(app.get_heading(), "測試");
        assert!(app.get_draft().is_empty());
        state.switch(&app, 0);
        assert_eq!(app.get_draft(), "專案草稿");
        assert_eq!(app.get_terminal_draft(), "第一個終端\n中文草稿");
        state.switch(&app, other);
        assert_eq!(app.get_terminal_draft(), "第二個終端");
        state.switch(&app, 0);
        assert_eq!(app.get_messages().row_count(), 4);
    }
}
