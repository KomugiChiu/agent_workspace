// Event-based notifications. Native messages contain only project/session labels.
use serde_json::json;
use slint::ComponentHandle;
use std::{
    collections::HashMap,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    Done,
    Permission,
}
impl Event {
    pub fn key(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Permission => "permission",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Done => "回應完成",
            Self::Permission => "等待權限確認",
        }
    }
}
pub fn sequence(token: &str, event: Event) -> String {
    format!("\x1b]9;komugi:{token}:{}\x07", event.key())
}
pub fn parse(token: &str, body: &[u8]) -> Option<Event> {
    let value = std::str::from_utf8(body)
        .ok()?
        .strip_prefix(&format!("komugi:{token}:"))?;
    match value {
        "done" => Some(Event::Done),
        "permission" => Some(Event::Permission),
        _ => None,
    }
}
pub fn hooks(token: &str, remote: bool) -> io::Result<String> {
    let hook = |event: Event| -> io::Result<serde_json::Value> {
        let output = json!({"terminalSequence":sequence(token,event)}).to_string();
        if cfg!(windows) && !remote {
            Ok(
                json!({"type":"command","command":std::env::current_exe()?,"args":["--emit-notification",token,event.key()],"timeout":5,"onFailure":"continue"}),
            )
        } else {
            Ok(
                json!({"type":"command","command":format!("cat >/dev/null; printf '%s\\n' {}",crate::ssh::quote(&output)),"timeout":5,"onFailure":"continue"}),
            )
        }
    };
    Ok(json!({"hooks":{"Stop":[{"hooks":[hook(Event::Done)?]}],"Notification":[{"matcher":"permission_prompt","hooks":[hook(Event::Permission)?]}]}}).to_string())
}
pub fn emit_hook() -> bool {
    let args = std::env::args().collect::<Vec<_>>();
    if args.get(1).map(String::as_str) != Some("--emit-notification") {
        return false;
    }
    // Drain CLI input so an early exit cannot break its hook's stdin writer.
    let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
    if let (Some(token), Some(kind)) = (args.get(2), args.get(3))
        && uuid::Uuid::parse_str(token).is_ok()
    {
        let event = match kind.as_str() {
            "done" => Some(Event::Done),
            "permission" => Some(Event::Permission),
            _ => None,
        };
        if let Some(event) = event {
            println!("{}", json!({"terminalSequence":sequence(token,event)}))
        }
    }
    true
}
struct Message {
    title: String,
    body: String,
}
pub struct Notifier {
    pub focused: Arc<AtomicBool>,
    tx: Option<mpsc::SyncSender<Message>>,
    worker: Option<std::thread::JoinHandle<()>>,
    recent: HashMap<(usize, Event), Instant>,
    stop: Arc<AtomicBool>,
}
impl Notifier {
    pub fn new(app: slint::Weak<crate::ui::App>) -> Self {
        let (tx, rx) = mpsc::sync_channel(32);
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let worker = std::thread::spawn(move || {
            let mut native = Native::default();
            while !stopping.load(Ordering::Relaxed) {
                match rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(message) => {
                        if let Err(e) = native.show(&message) {
                            let _ = app.upgrade_in_event_loop(move |a| {
                                a.invoke_notification_error(e.to_string().into())
                            });
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => (),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
                native.tick();
            }
        });
        Self {
            focused: Arc::new(AtomicBool::new(false)),
            tx: Some(tx),
            worker: Some(worker),
            recent: HashMap::new(),
            stop,
        }
    }
    pub fn send(
        &mut self,
        app: &crate::ui::App,
        index: usize,
        event: Event,
        session: &str,
        test: bool,
    ) {
        if !test {
            let enabled = match event {
                Event::Done => app.get_notify_done(),
                Event::Permission => app.get_notify_permission(),
            };
            if !enabled
                || (app.get_notify_background()
                    && self.focused.load(Ordering::Relaxed)
                    && !app.window().is_minimized())
            {
                return;
            }
            let key = (index, event);
            let now = Instant::now();
            if self
                .recent
                .get(&key)
                .is_some_and(|t| now.duration_since(*t) < Duration::from_secs(1))
            {
                return;
            }
            self.recent
                .retain(|_, t| now.duration_since(*t) < Duration::from_secs(30));
            self.recent.insert(key, now);
        }
        let message = Message {
            title: format!("komugi · {}", event.label()),
            body: session
                .chars()
                .filter(|c| !c.is_control())
                .take(120)
                .collect(),
        };
        if let Some(tx) = &self.tx {
            let _ = tx.try_send(message);
        }
    }
}
impl Drop for Notifier {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.tx.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
#[cfg(not(windows))]
#[derive(Default)]
struct Native;
#[cfg(not(windows))]
impl Native {
    fn tick(&mut self) {}
    fn show(&mut self, message: &Message) -> io::Result<()> {
        let mut child = std::process::Command::new("notify-send")
            .args([
                "--app-name=komugi agent workspace",
                "--expire-time=8000",
                "--",
                &message.title,
                &message.body,
            ])
            .spawn()?;
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if start.elapsed() > Duration::from_secs(2) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::other("桌面通知服務逾時"));
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other("桌面通知服務無法顯示通知"))
        }
    }
}
#[cfg(windows)]
struct Native {
    data: windows_sys::Win32::UI::Shell::NOTIFYICONDATAW,
    shown: bool,
    expires: Option<Instant>,
}
#[cfg(windows)]
impl Default for Native {
    fn default() -> Self {
        Self {
            data: unsafe { std::mem::zeroed() },
            shown: false,
            expires: None,
        }
    }
}
#[cfg(windows)]
impl Native {
    fn show(&mut self, message: &Message) -> io::Result<()> {
        use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::*};
        unsafe {
            if self.data.hWnd.is_null() {
                self.data.hWnd = CreateWindowExW(
                    0,
                    windows_sys::core::w!("STATIC"),
                    windows_sys::core::w!("komugi notifications"),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                );
                if self.data.hWnd.is_null() {
                    return Err(io::Error::last_os_error());
                }
                self.data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                self.data.uID = 1;
                let module =
                    windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
                self.data.hIcon = LoadIconW(module, 1usize as *const u16);
                if self.data.hIcon.is_null() {
                    self.data.hIcon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
                }

                fill(&mut self.data.szTip, "komugi agent workspace");
            }
            if !self.shown {
                self.data.uFlags = NIF_ICON | NIF_TIP;
                if Shell_NotifyIconW(NIM_ADD, &self.data) == 0 {
                    return Err(io::Error::other("Windows 通知區無法建立圖示"));
                }
                self.shown = true;
                self.data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                Shell_NotifyIconW(NIM_SETVERSION, &self.data);
            }
            self.data.uFlags = NIF_INFO;
            self.data.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
            self.data.szInfoTitle.fill(0);
            self.data.szInfo.fill(0);
            fill(&mut self.data.szInfoTitle, &message.title);
            fill(&mut self.data.szInfo, &message.body);
            self.expires = Some(Instant::now() + Duration::from_secs(12));
            if Shell_NotifyIconW(NIM_MODIFY, &self.data) == 0 {
                Err(io::Error::other("Windows 無法顯示通知"))
            } else {
                Ok(())
            }
        }
    }
    fn tick(&mut self) {
        use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::*};
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if self.shown && self.expires.is_some_and(|t| Instant::now() >= t) {
                Shell_NotifyIconW(NIM_DELETE, &self.data);
                self.shown = false;
            }
        }
    }
}
#[cfg(windows)]
impl Drop for Native {
    fn drop(&mut self) {
        unsafe {
            if self.shown {
                windows_sys::Win32::UI::Shell::Shell_NotifyIconW(
                    windows_sys::Win32::UI::Shell::NIM_DELETE,
                    &self.data,
                );
            }
            if !self.data.hWnd.is_null() {
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(self.data.hWnd);
            }
        }
    }
}
#[cfg(windows)]
fn fill<const N: usize>(target: &mut [u16; N], value: &str) {
    for (out, ch) in target.iter_mut().take(N - 1).zip(value.encode_utf16()) {
        *out = ch
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hook_signal_is_scoped_and_does_not_change_permissions() {
        let token = uuid::Uuid::new_v4().to_string();
        assert_eq!(
            parse(&token, format!("komugi:{token}:done").as_bytes()),
            Some(Event::Done)
        );
        assert_eq!(parse(&token, b"komugi:other:done"), None);
        let settings: serde_json::Value =
            serde_json::from_str(&hooks(&token, true).unwrap()).unwrap();
        assert!(settings.get("permissions").is_none());
        assert_eq!(
            settings["hooks"]["Notification"][0]["matcher"],
            "permission_prompt"
        );
        let command = settings["hooks"]["Stop"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();
        let out = std::process::Command::new("sh")
            .args(["-c", command])
            .output()
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(value["terminalSequence"], sequence(&token, Event::Done));
    }
}
