#![cfg_attr(windows, windows_subsystem = "windows")]
mod claude;
#[cfg(feature = "heap-probe")]
mod heap_probe;
mod platform;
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
    cursor: claude::Cursor,
    id: Option<String>,
    file: Option<PathBuf>,
    group: usize,
    title: SharedString,
    messages: Rc<VecModel<Message>>,
    draft: SharedString,
}

impl Chat {
    fn new(group: usize, title: &str, messages: Vec<Message>) -> Self {
        Self {
            cursor: Default::default(),
            id: None,
            file: None,
            group,
            title: title.into(),
            messages: Rc::new(VecModel::from(messages)),
            draft: SharedString::new(),
        }
    }
}

struct Project {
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
    projects: Vec<Project>,
    chats: Vec<Chat>,
    current: usize,
    job: Option<Job>,
    demo: bool,
    hidden: std::collections::HashSet<String>,
}
impl State {
    fn live() -> Self {
        let dir = claude::data().join("chats");
        let mut state = Self {
            projects: vec![Project { dir, open: true }],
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
        state
    }
    fn sync(&mut self, g: usize) -> io::Result<()> {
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
        let group = if let Some(i) = self.projects.iter().position(|p| p.dir == dir) {
            i
        } else {
            self.projects.push(Project { dir, open: save });
            self.projects.len() - 1
        };
        self.sync(group)?;
        if save {
            self.projects[group].open = true;
            let paths = self
                .projects
                .iter()
                .skip(1)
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
        if let Some(i) = self.chats.iter().position(|c| {
            c.group == g
                && (app.get_show_hidden()
                    || c.id.as_ref().is_none_or(|id| !self.hidden.contains(id)))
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
                    && c.id.as_ref().is_some_and(|id| self.hidden.contains(id))
                {
                    continue;
                }
                if c.file.as_ref().is_some_and(|p| !p.is_file())
                    && c.draft.is_empty()
                    && i != self.current
                {
                    continue;
                }
                rows.push(Entry {
                    title: if c.id.as_ref().is_some_and(|id| self.hidden.contains(id)) {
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
        if !self.demo && i != self.current && self.chats[self.current].file.is_some() {
            self.chats[self.current].messages = Rc::default();
        }
        self.current = i;
        let c = &mut self.chats[i];
        if let Some(path) = &c.file {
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
        app.set_messages(c.messages.clone().into());
        app.set_project(self.name(g));
        app.set_in_project(g != 0);
        app.set_location(self.projects[g].dir.to_string_lossy().as_ref().into());
        self.sidebar(app);
        scroll_end(app);
    }
    fn changed(&mut self, app: &App, path: &Path) -> io::Result<()> {
        let all = path.as_os_str().is_empty();
        let active = self.current;
        let group = self.chats[active].group;
        let current = all || self.chats[active].file.as_deref() == Some(path);
        let mut title_changed = false;
        if current && self.job.is_none() {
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
        if !current || all {
            for g in 0..self.projects.len() {
                if !self.projects[g].open || (self.job.is_some() && g == group) {
                    continue;
                }
                let dir = &self.projects[g].dir;
                if all {
                    self.sync(g)?;
                } else if claude::matches_folder(dir, path)
                    && path.is_file()
                    && let Some((_, item)) = claude::inspect(path, dir)?
                {
                    if let Some(c) = self
                        .chats
                        .iter_mut()
                        .find(|c| c.group == g && c.file.as_deref() == Some(path))
                    {
                        title_changed = c.title != item.title;
                        c.title = item.title.into();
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
        if self.job.is_none()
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
        while let Ok(ev) = job.rx.try_recv() {
            match ev {
                Event::Permission(p) => {
                    if !job.stop.load(Ordering::Relaxed) {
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
            projects: ["", "linux-kernel", "u-boot", "rootfs"]
                .into_iter()
                .map(|s| Project {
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

fn main() -> Result<(), slint::PlatformError> {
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
    app.on_render(markdown::render);
    app.set_dark(std::env::args().any(|s| s == "--dark"));
    let scenario = std::env::args()
        .skip(1)
        .find(|s| s != "--dark")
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
    let state = Rc::new(RefCell::new(state));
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
        let Some(id) = state.chats[current].id.clone() else {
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
    state.borrow_mut().job = None;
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
        let other = state.chats.len();
        state.chats.push(Chat::new(CHATS, "新對話", vec![]));
        state.switch(&app, other);
        assert!(app.get_draft().is_empty());
        state.send(&app);
        assert_eq!(app.get_messages().row_count(), 0);
        app.set_draft("測試".into());
        state.send(&app);
        assert_eq!(app.get_messages().row_count(), 2);
        assert_eq!(app.get_heading(), "測試");
        assert!(app.get_draft().is_empty());
        state.switch(&app, 0);
        assert_eq!(app.get_draft(), "專案草稿");
        assert_eq!(app.get_messages().row_count(), 4);
    }
}
