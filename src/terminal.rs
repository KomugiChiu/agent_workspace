// Interactive PTY transport and bounded VT screen. Windows uses ConPTY through
// portable-pty. Parser/output continue while a session is in the background.
use crate::ui::TermCell;
use portable_pty::{CommandBuilder, MasterPty, PtySize};
use slint::Color;
use std::{
    io::{self, Read, Write},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

enum Input {
    Bytes(Vec<u8>),
    Resize(u16, u16),
    Close,
}
struct Replies {
    tx: mpsc::SyncSender<Input>,
    token: String,
    events: mpsc::SyncSender<crate::notifications::Event>,
}
impl vt100::Callbacks for Replies {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        _: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        let first = params.first().and_then(|p| p.first()).copied().unwrap_or(0);
        let response = match (c, first) {
            ('n', 6) => {
                let (r, c) = screen.cursor_position();
                format!("\x1b[{};{}R", r + 1, c + 1)
            }
            ('n', 5) => "\x1b[0n".into(),
            ('c', _) => "\x1b[?1;2c".into(),
            ('t', 18) => {
                let (r, c) = screen.size();
                format!("\x1b[8;{r};{c}t")
            }
            _ => return,
        };
        let _ = self.tx.try_send(Input::Bytes(response.into_bytes()));
    }
    fn unhandled_osc(&mut self, _: &mut vt100::Screen, params: &[&[u8]]) {
        if params.first().copied() == Some(b"9") {
            if let Some(event) = params
                .get(1)
                .and_then(|body| crate::notifications::parse(&self.token, body))
            {
                let _ = self.events.try_send(event);
            }
            return;
        }
        if params.get(1).copied() != Some(b"?") {
            return;
        }
        let response = match params.first().copied() {
            Some(b"10") => b"\x1b]10;rgb:eded/eded/e8e8\x1b\\".as_slice(),
            Some(b"11") => b"\x1b]11;rgb:1818/1919/1818\x1b\\".as_slice(),
            _ => return,
        };
        let _ = self.tx.try_send(Input::Bytes(response.to_vec()));
    }
}
struct Screen {
    parser: vt100::Parser<Replies>,
    dirty: bool,
}
pub struct Terminal {
    tx: mpsc::SyncSender<Input>,
    screen: Arc<Mutex<Screen>>,
    alive: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    pub pid: Option<u32>,
    events: mpsc::Receiver<crate::notifications::Event>,
}
fn err(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}
impl Terminal {
    pub fn launch(
        dir: &Path,
        id: &str,
        resume: bool,
        rows: u16,
        cols: u16,
        notifications: bool,
    ) -> io::Result<Self> {
        #[cfg(windows)]
        let cli = crate::platform::cli()?;
        #[cfg(not(windows))]
        let cli = std::process::Command::new(crate::claude::executable());
        let mut cmd = CommandBuilder::new(cli.get_program());
        cmd.args(cli.get_args());
        cmd.args([if resume { "--resume" } else { "--session-id" }, id]);
        let token = uuid::Uuid::new_v4().to_string();
        if notifications {
            cmd.args(["--settings", &crate::notifications::hooks(&token, false)?]);
        }
        cmd.cwd(dir);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        Self::spawn_with_token(cmd, rows, cols, token)
    }
    pub fn launch_remote(
        remote: &crate::ssh::Remote,
        id: &str,
        resume: bool,
        shell: bool,
        rows: u16,
        cols: u16,
        notifications: bool,
    ) -> io::Result<Self> {
        let mut cmd = CommandBuilder::new(crate::ssh::executable()?);
        cmd.args(crate::ssh::options(false));
        cmd.arg("--");
        cmd.arg(&remote.host);
        let token = uuid::Uuid::new_v4().to_string();
        let settings = if notifications && !shell {
            Some(crate::notifications::hooks(&token, true)?)
        } else {
            None
        };
        cmd.arg(crate::ssh::terminal_command_with_settings(
            remote,
            id,
            resume,
            shell,
            settings.as_deref(),
        )?);
        cmd.env("TERM", "xterm-256color");
        Self::spawn_with_token(cmd, rows, cols, token)
    }
    pub fn launch_shell(dir: &Path, rows: u16, cols: u16) -> io::Result<Self> {
        #[cfg(windows)]
        let mut cmd = {
            let exe = std::env::var_os("WINDIR")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| r"C:\Windows".into())
                .join("System32/cmd.exe");
            let mut command = CommandBuilder::new(exe);
            command.arg("/D");
            command
        };
        #[cfg(not(windows))]
        let mut cmd = CommandBuilder::new("/bin/sh");
        cmd.cwd(dir);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        Self::spawn(cmd, rows, cols)
    }
    pub fn spawn(cmd: CommandBuilder, rows: u16, cols: u16) -> io::Result<Self> {
        Self::spawn_with_token(cmd, rows, cols, uuid::Uuid::new_v4().to_string())
    }
    pub fn notifications(&self) -> Vec<crate::notifications::Event> {
        self.events.try_iter().collect()
    }
    fn spawn_with_token(
        cmd: CommandBuilder,
        rows: u16,
        cols: u16,
        token: String,
    ) -> io::Result<Self> {
        let (events_tx, events) = mpsc::sync_channel(8);
        let pair = portable_pty::native_pty_system()
            .openpty(size(rows, cols))
            .map_err(err)?;
        let mut reader = pair.master.try_clone_reader().map_err(err)?;
        let mut writer = pair.master.take_writer().map_err(err)?;
        let mut child = pair.slave.spawn_command(cmd).map_err(err)?;
        drop(pair.slave);
        #[cfg(windows)]
        let job = match crate::platform::terminal_job(&*child) {
            Ok(job) => job,
            Err(e) => {
                let _ = child.kill();
                return Err(e);
            }
        };
        let pid = child.process_id();
        let (tx, rx) = mpsc::sync_channel(64);
        let screen = Arc::new(Mutex::new(Screen {
            parser: vt100::Parser::new_with_callbacks(
                rows,
                cols,
                2000,
                Replies {
                    tx: tx.clone(),
                    token,
                    events: events_tx,
                },
            ),
            dirty: true,
        }));
        let alive = Arc::new(AtomicBool::new(true));
        let error = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let out = screen.clone();
        let read_error = error.clone();
        let read_alive = alive.clone();
        thread::spawn(move || {
            let mut buf = [0; 16384];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let mut s = out.lock().unwrap();
                        s.parser.process(&buf[..n]);
                        s.dirty = true;
                    }
                    Err(e) => {
                        if read_alive.load(Ordering::Relaxed) {
                            *read_error.lock().unwrap() = Some(e.to_string())
                        }
                        break;
                    }
                }
            }
        });
        let stopping = stop.clone();
        let control_screen = screen.clone();
        let control_alive = alive.clone();
        let control_error = error.clone();
        thread::spawn(move || {
            let master = pair.master;
            loop {
                if stopping.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                if let Ok(Some(status)) = child.try_wait() {
                    *control_error.lock().unwrap() =
                        Some(format!("CLI 已結束（{}）", status.exit_code()));
                    break;
                }
                match rx.recv_timeout(std::time::Duration::from_millis(40)) {
                    Ok(Input::Bytes(bytes)) => {
                        if let Err(e) = writer.write_all(&bytes).and_then(|_| writer.flush()) {
                            *control_error.lock().unwrap() = Some(e.to_string());
                            let _ = child.kill();
                            break;
                        }
                    }
                    Ok(Input::Resize(r, c)) => {
                        if let Err(e) = resize(&*master, &control_screen, r, c) {
                            *control_error.lock().unwrap() = Some(e.to_string());
                        }
                    }
                    Ok(Input::Close) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
            #[cfg(windows)]
            drop(job);
            // Closing ConPTY can block until its output is drained. The reader
            // remains active on a separate thread while master is released.
            drop(writer);
            drop(master);
            control_alive.store(false, Ordering::Relaxed);
        });
        Ok(Self {
            tx,
            screen,
            alive,
            stop,
            error,
            pid,
            events,
        })
    }
    pub fn lifetime(&self) -> Arc<AtomicBool> {
        self.alive.clone()
    }
    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }
    pub fn status(&self) -> Option<String> {
        self.error.lock().unwrap().clone()
    }
    pub fn write(&self, text: &str, paste: bool) -> io::Result<()> {
        if !self.alive() {
            return Err(io::Error::other("終端已結束，請關閉後重新開啟"));
        }
        let bracketed = self
            .screen
            .lock()
            .unwrap()
            .parser
            .screen()
            .bracketed_paste();
        let data = if paste && bracketed {
            format!("\x1b[200~{text}\x1b[201~").into_bytes()
        } else {
            text.as_bytes().to_vec()
        };
        self.tx.try_send(Input::Bytes(data)).map_err(err)?;
        self.scroll(i32::MIN);
        Ok(())
    }
    pub fn key(&self, key: &str, ctrl: bool, alt: bool, shift: bool) -> io::Result<()> {
        let app = self
            .screen
            .lock()
            .unwrap()
            .parser
            .screen()
            .application_cursor();
        if shift && (key == "PageUp" || key == "PageDown") {
            self.scroll(if key == "PageUp" { 20 } else { -20 });
            return Ok(());
        }
        let code = match key {
            "Enter" => {
                if shift {
                    "\x1b\r"
                } else {
                    "\r"
                }
            }
            "Backspace" => "\x7f",
            "Tab" => {
                if shift {
                    "\x1b[Z"
                } else {
                    "\t"
                }
            }
            "Escape" => "\x1b",
            "F1" => "\x1bOP",
            "F2" => "\x1bOQ",
            "F3" => "\x1bOR",
            "F4" => "\x1bOS",
            "F5" => "\x1b[15~",
            "F6" => "\x1b[17~",
            "F7" => "\x1b[18~",
            "F8" => "\x1b[19~",
            "F9" => "\x1b[20~",
            "F10" => "\x1b[21~",
            "F11" => "\x1b[23~",
            "F12" => "\x1b[24~",
            "Delete" => "\x1b[3~",
            "Insert" => "\x1b[2~",
            "PageUp" => "\x1b[5~",
            "PageDown" => "\x1b[6~",
            "Home" => {
                if app {
                    "\x1bOH"
                } else {
                    "\x1b[H"
                }
            }
            "End" => {
                if app {
                    "\x1bOF"
                } else {
                    "\x1b[F"
                }
            }
            "Up" => {
                if app {
                    "\x1bOA"
                } else {
                    "\x1b[A"
                }
            }
            "Down" => {
                if app {
                    "\x1bOB"
                } else {
                    "\x1b[B"
                }
            }
            "Right" => {
                if app {
                    "\x1bOC"
                } else {
                    "\x1b[C"
                }
            }
            "Left" => {
                if app {
                    "\x1bOD"
                } else {
                    "\x1b[D"
                }
            }
            _ => key,
        };
        if matches!(key, "Up" | "Down" | "Left" | "Right" | "Home" | "End")
            && (ctrl || alt || shift)
        {
            let suffix = match key {
                "Up" => "A",
                "Down" => "B",
                "Right" => "C",
                "Left" => "D",
                "Home" => "H",
                _ => "F",
            };
            let modifier = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
            return self.write(&format!("\x1b[1;{modifier}{suffix}"), false);
        }
        let text = if ctrl && key.len() == 1 {
            let b = key.as_bytes()[0].to_ascii_uppercase();
            if (b'@'..=b'_').contains(&b) {
                String::from_utf8(vec![b & 31]).unwrap()
            } else {
                code.into()
            }
        } else {
            code.into()
        };
        let text = if alt { format!("\x1b{text}") } else { text };
        self.write(&text, false)
    }
    pub fn resize(&self, rows: u16, cols: u16) -> io::Result<()> {
        self.tx.try_send(Input::Resize(rows, cols)).map_err(err)
    }
    pub fn scroll(&self, delta: i32) {
        let mut s = self.screen.lock().unwrap();
        let n = s.parser.screen().scrollback() as i64;
        s.parser
            .screen_mut()
            .set_scrollback((n + delta as i64).max(0) as usize);
        s.dirty = true;
    }
    pub fn frame(&self, force: bool) -> Option<Frame> {
        let mut s = self.screen.lock().unwrap();
        if !s.dirty && !force {
            return None;
        }
        s.dirty = false;
        let screen = s.parser.screen();
        let (rows, cols) = screen.size();
        let mut cells = Vec::new();
        for row in 0..rows {
            for col in 0..cols {
                let c = screen.cell(row, col).unwrap();
                if c.is_wide_continuation() {
                    continue;
                }
                let (mut fg, mut bg) = (color(c.fgcolor(), false), color(c.bgcolor(), true));
                if c.inverse() {
                    std::mem::swap(&mut fg, &mut bg)
                }
                if c.contents().is_empty() && bg == color(vt100::Color::Default, true) {
                    continue;
                }
                cells.push(TermCell {
                    text: c.contents().into(),
                    row: row as i32,
                    col: col as i32,
                    span: if c.is_wide() { 2 } else { 1 },
                    fg,
                    bg,
                    bold: c.bold(),
                    italic: c.italic(),
                    underline: c.underline(),
                });
            }
        }
        let (r, c) = screen.cursor_position();
        Some(Frame {
            cells,
            text: screen.contents(),
            cursor: (r, c),
            cursor_visible: !screen.hide_cursor() && screen.scrollback() == 0,
            scrollback: screen.scrollback(),
        })
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.tx.try_send(Input::Close);
    }
}
pub struct Frame {
    pub cells: Vec<TermCell>,
    pub text: String,
    pub cursor: (u16, u16),
    pub cursor_visible: bool,
    pub scrollback: usize,
}
fn size(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}
fn resize(master: &dyn MasterPty, screen: &Mutex<Screen>, r: u16, c: u16) -> io::Result<()> {
    master.resize(size(r, c)).map_err(err)?;
    let mut s = screen.lock().unwrap();
    s.parser.screen_mut().set_size(r, c);
    s.dirty = true;
    Ok(())
}
fn color(c: vt100::Color, bg: bool) -> Color {
    let rgb = match c {
        vt100::Color::Default => {
            if bg {
                (24, 25, 24)
            } else {
                (237, 237, 232)
            }
        }
        vt100::Color::Rgb(r, g, b) => (r, g, b),
        vt100::Color::Idx(i) => {
            let base = [
                (24, 25, 24),
                (205, 82, 76),
                (123, 181, 102),
                (220, 185, 96),
                (104, 155, 211),
                (181, 130, 192),
                (94, 181, 184),
                (214, 215, 208),
                (108, 111, 105),
                (245, 124, 115),
                (162, 218, 136),
                (248, 218, 140),
                (148, 196, 252),
                (219, 174, 232),
                (138, 218, 220),
                (255, 255, 248),
            ];
            if i < 16 {
                base[i as usize]
            } else if i >= 232 {
                let g = 8 + (i - 232) * 10;
                (g, g, g)
            } else {
                let i = i - 16;
                let v = |x: u8| if x == 0 { 0 } else { 55 + 40 * x };
                (v(i / 36), v(i / 6 % 6), v(i % 6))
            }
        }
    };
    Color::from_rgb_u8(rgb.0, rgb.1, rgb.2)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vt_sequences_wide_text_and_queries() {
        let (tx, rx) = mpsc::sync_channel(8);
        let (events, notifications) = mpsc::sync_channel(8);
        let mut p = vt100::Parser::new_with_callbacks(
            6,
            40,
            100,
            Replies {
                tx,
                token: "test".into(),
                events,
            },
        );
        p.process(b"\x1b]9;komugi:test:");
        p.process(b"done\x07");
        assert_eq!(
            notifications.try_recv().unwrap(),
            crate::notifications::Event::Done
        );
        p.process(b"\x1b]9;komugi:other:permission\x07");
        assert!(notifications.try_recv().is_err());
        p.process(b"first\r\n\x1b[31mred\x1b[0m");
        assert_eq!(
            p.screen().cell(1, 0).unwrap().fgcolor(),
            vt100::Color::Idx(1)
        );
        p.process("中文".as_bytes());
        assert!(p.screen().cell(1, 3).unwrap().is_wide());
        p.process(b"\x1b[6n");
        assert!(matches!(rx.try_recv(),Ok(Input::Bytes(b)) if b==b"\x1b[2;8R"));
        p.process(b"\x1b[?1049hother\x1b[?1049l");
        assert!(p.screen().contents().contains("first"));
    }
}
