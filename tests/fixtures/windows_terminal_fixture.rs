// Standalone Windows executable for ConPTY transport tests. No network or model.
use std::{
    fs::OpenOptions,
    io::{Read, Write},
};
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetStdHandle(id: u32) -> *mut std::ffi::c_void;
    fn SetConsoleMode(h: *mut std::ffi::c_void, mode: u32) -> i32;
    fn GetCurrentProcessId() -> u32;
}
fn log(line: &str) {
    if let Some(path) = std::env::var_os("KOMUGI_TERMINAL_TEST_LOG") {
        let mut f = OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)
            .unwrap();
        writeln!(f, "{line}").unwrap();
    }
}
fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let id = args.last().cloned().unwrap_or_default();
    log(&format!(
        "start {} {} {:?}",
        unsafe { GetCurrentProcessId() },
        id,
        args
    ));
    unsafe {
        SetConsoleMode(GetStdHandle(-10i32 as u32), 0x200);
        SetConsoleMode(GetStdHandle(-11i32 as u32), 7);
    }
    print!("\x1b[2J\x1b[H\x1b[36mConPTY fixture 中文\x1b[0m\r\nSession {id}\r\n> ");
    std::io::stdout().flush().unwrap();
    let mut line = vec![];
    let mut b = [0];
    while std::io::stdin().read(&mut b).unwrap_or(0) > 0 {
        if b[0] == b'\r' || b[0] == b'\n' {
            if line.is_empty() {
                continue;
            }
            let input = String::from_utf8_lossy(&line);
            log(&format!("input {id} {input}"));
            if input == "/usage" {
                print!("\r\n\x1b[32mUSAGE_FIXTURE\x1b[0m\r\n> ")
            } else {
                print!("\r\nECHO {input}\r\n> ")
            }
            std::io::stdout().flush().unwrap();
            line.clear();
        } else {
            line.push(b[0]);
            print!("{}", b[0] as char);
            std::io::stdout().flush().unwrap();
        }
    }
}
