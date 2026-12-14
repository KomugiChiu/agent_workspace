use serde_json::{Value, json};
use std::{
    io::{self, Read},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
#[derive(Clone, Debug)]
pub struct Remote {
    pub host: String,
    pub path: String,
    pub cli: String,
    pub source: Option<PathBuf>,
}
impl Remote {
    pub fn from_value(v: &Value) -> Option<Self> {
        let host = parse_host(v["host"].as_str()?).ok()?;
        Some(Self {
            host,
            path: v["path"].as_str()?.into(),
            cli: v["cli"].as_str().unwrap_or("").into(),
            source: v["source"].as_str().map(PathBuf::from),
        })
    }
    pub fn value(&self) -> Value {
        json!({"host":self.host,"path":self.path,"cli":self.cli,"source":self.source})
    }
}
pub fn parse_host(input: &str) -> io::Result<String> {
    let raw = input.trim();
    let host = raw.strip_prefix("ssh ").map(str::trim).unwrap_or(raw);
    if host.is_empty()
        || host.len() > 255
        || host.starts_with('-')
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-_@[]:".contains(c))
    {
        return Err(io::Error::other(
            "請輸入 SSH Host 別名或 ssh user@hostname，連接埠請放在 SSH config",
        ));
    }
    Ok(host.into())
}
pub fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}
pub fn executable() -> io::Result<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(windir) = std::env::var_os("WINDIR") {
            let exe = PathBuf::from(windir).join("System32/OpenSSH/ssh.exe");
            if exe.is_file() {
                return Ok(exe);
            }
        }
    }
    let name = if cfg!(windows) { "ssh.exe" } else { "ssh" };
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path).filter(|p| p.is_absolute()) {
            let exe = dir.join(name);
            if exe.is_file() {
                return Ok(exe);
            }
        }
    }
    Err(io::Error::other(
        "找不到 OpenSSH，請安裝 Windows OpenSSH Client 並重啟 App",
    ))
}
pub fn options(batch: bool) -> Vec<String> {
    let mut args = vec![];
    if let Some(config) = std::env::var_os("KOMUGI_SSH_CONFIG") {
        args.extend(["-F".into(), config.to_string_lossy().into_owned()]);
    }
    args.extend([
        "-o".into(),
        "ConnectTimeout=10".into(),
        "-o".into(),
        "ServerAliveInterval=15".into(),
        "-o".into(),
        "ServerAliveCountMax=3".into(),
    ]);
    if batch {
        args.extend([
            "-T".into(),
            "-o".into(),
            "BatchMode=yes".into(),
            "-o".into(),
            "StrictHostKeyChecking=yes".into(),
        ])
    } else {
        args.push("-tt".into())
    }
    args
}
pub fn request(host: &str, action: &str, path: &str) -> io::Result<Value> {
    let host = parse_host(host)?;
    let payload = json!({"action":action,"path":path}).to_string();
    let code = include_str!("ssh_helper.py");
    let remote = format!(
        "sh -lc {}",
        quote(&format!(
            "exec python3 -c {} {}",
            quote(code),
            quote(&payload)
        ))
    );
    let mut cmd = Command::new(executable()?);
    cmd.args(options(true))
        .arg("--")
        .arg(host)
        .arg(remote)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd.spawn()?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let out = thread::spawn(move || {
        let mut b = Vec::new();
        stdout
            .take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut b)
            .map(|_| b)
    });
    let errors = thread::spawn(move || {
        let mut b = Vec::new();
        stderr.take(16384).read_to_end(&mut b).map(|_| b)
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() > Duration::from_secs(25) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, "SSH 查詢逾時"));
        }
        thread::sleep(Duration::from_millis(40));
    };
    let bytes = out
        .join()
        .map_err(|_| io::Error::other("讀取 SSH 回應失敗"))??;
    let errors = errors
        .join()
        .map_err(|_| io::Error::other("讀取 SSH 錯誤失敗"))??;
    if !status.success() {
        return Err(io::Error::other(format!(
            "SSH 連線失敗：{}。請先在 Windows Terminal 確認 ssh 別名可登入、主機金鑰已信任，並有金鑰或 agent 驗證。",
            String::from_utf8_lossy(&errors).trim()
        )));
    }
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(io::Error::other("SSH 回應超過大小限制"));
    }
    let stdout = String::from_utf8_lossy(&bytes);
    let data = stdout
        .rsplit_once("KOMUGI_SSH_JSON_V1\n")
        .map(|(_, s)| s)
        .ok_or_else(|| io::Error::other("無法取得遠端資料，請確認 Linux 安裝 Python 3"))?;
    let result: Value = serde_json::from_str(data.trim())?;
    if result["ok"] != true {
        return Err(io::Error::other(
            result["error"].as_str().unwrap_or("遠端查詢失敗"),
        ));
    }
    Ok(result["data"].clone())
}
pub fn dispatch(
    app: slint::Weak<crate::ui::App>,
    host: String,
    action: &'static str,
    path: String,
    token: u64,
    target: Option<usize>,
    focus: bool,
) {
    thread::spawn(move || {
        let result = request(
            &host,
            if action == "browse" {
                "browse"
            } else {
                "project"
            },
            &path,
        );
        let mut event = json!({"host":host,"path":path,"action":action,"token":token,"target":target,"focus":focus});
        match result {
            Ok(data) => event["data"] = data,
            Err(e) => event["error"] = e.to_string().into(),
        }
        let _ =
            app.upgrade_in_event_loop(move |a| a.invoke_remote_result(event.to_string().into()));
    });
}
#[cfg(test)]
pub fn terminal_command(
    remote: &Remote,
    id: &str,
    resume: bool,
    shell: bool,
) -> io::Result<String> {
    terminal_command_with_settings(remote, id, resume, shell, None)
}
pub fn terminal_command_with_settings(
    remote: &Remote,
    id: &str,
    resume: bool,
    shell: bool,
    settings: Option<&str>,
) -> io::Result<String> {
    let extra = settings
        .map(|s| format!(" --settings {}", quote(s)))
        .unwrap_or_default();
    let path = if remote.path == "~" {
        "$HOME".to_owned()
    } else {
        quote(&remote.path)
    };
    let run = if shell {
        "exec \"$SHELL\" -l".into()
    } else {
        if remote.cli.is_empty() {
            return Err(io::Error::other(
                "遠端找不到 Claude CLI，請先在 Linux 安裝 claude",
            ));
        }
        if remote.cli == "claude" {
            return Ok(format!(
                "sh -lc {}",
                quote(&format!(
                    "cd {path} || exit; cli=$(command -v claude) || cli=\"$HOME/.local/bin/claude\"; exec \"$cli\" {} {}",
                    if resume { "--resume" } else { "--session-id" },
                    format!("{}{extra}", quote(id))
                ))
            ));
        }
        let parent = remote.cli.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
        format!(
            "export PATH={}:\"$PATH\"; exec {} {} {}",
            quote(parent),
            quote(&remote.cli),
            if resume { "--resume" } else { "--session-id" },
            format!("{}{extra}", quote(id))
        )
    };
    Ok(format!(
        "sh -lc {}",
        quote(&format!("cd {path} || exit; {run}"))
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aliases_and_quoted_remote_commands() {
        assert_eq!(parse_host("ssh oaalnx40").unwrap(), "oaalnx40");
        assert!(parse_host("ssh host;echo test").is_err());
        assert!(parse_host("ssh -p 22 host").is_err());
        assert_eq!(quote("a'b"), "'a'\\''b'");
        let mut r = Remote {
            host: "host".into(),
            path: "/tmp/a ' project".into(),
            cli: "/home/test/.local/bin/claude".into(),
            source: None,
        };
        let cmd = terminal_command(&r, "valid-id", true, false).unwrap();
        assert!(cmd.contains("--resume"));
        assert!(!cmd.contains("-p "));
        r.cli = "claude".into();
        r.source = Some(PathBuf::from("I:/claude/projects"));
        let cmd = terminal_command(&r, "valid-id", true, false).unwrap();
        assert!(cmd.contains("command -v claude"));
        assert!(!cmd.contains("I:/"));
        assert!(cmd.contains("--resume"));
    }
}
