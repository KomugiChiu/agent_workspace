use std::{
    io,
    path::{Path, PathBuf},
};

#[cfg(windows)]
pub fn canonical(path: &Path) -> io::Result<PathBuf> {
    // Avoid passing a verbatim \\?\ prefix to Claude's working directory encoder.
    dunce::canonicalize(path)
}
#[cfg(not(windows))]
pub fn canonical(path: &Path) -> io::Result<PathBuf> {
    path.canonicalize()
}

#[cfg(windows)]
pub fn file_identity(info: &std::fs::Metadata) -> u64 {
    use std::os::windows::fs::MetadataExt;
    info.creation_time()
}
#[cfg(unix)]
pub fn file_identity(info: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    info.ino()
}
#[cfg(windows)]
pub fn pick() -> io::Result<Option<PathBuf>> {
    Ok(rfd::FileDialog::new()
        .set_title("選擇信任的 Claude 專案資料夾")
        .pick_folder())
}
#[cfg(not(windows))]
pub fn pick() -> io::Result<Option<PathBuf>> {
    let out = std::process::Command::new("zenity")
        .args([
            "--file-selection",
            "--directory",
            "--title=選擇信任的 Claude 專案資料夾",
        ])
        .output()?;
    match out.status.code() {
        Some(0) => Ok(Some(PathBuf::from(
            String::from_utf8_lossy(&out.stdout).trim_end_matches('\n'),
        ))),
        Some(1) => Ok(None),
        _ => Err(io::Error::other("Zenity 無法開啟")),
    }
}

#[cfg(windows)]
pub fn cli() -> io::Result<std::process::Command> {
    use std::{env, os::windows::process::CommandExt, process::Command};
    fn hidden(exe: &Path) -> Command {
        let mut cmd = Command::new(exe);
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        cmd
    }
    if let Some(exe) = env::var_os("KOMUGI_CLAUDE_EXE").map(PathBuf::from) {
        if !exe.is_absolute()
            || !exe.is_file()
            || !exe
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return Err(io::Error::other(
                "KOMUGI_CLAUDE_EXE 必須指向 claude.exe 的完整路徑",
            ));
        }
        return Ok(hidden(&exe));
    }
    let mut bins = vec![crate::claude::home().join(".local/bin")];
    if let Some(paths) = env::var_os("PATH") {
        bins.extend(env::split_paths(&paths).filter(|p| p.is_absolute()));
    }
    if let Some(roaming) = env::var_os("APPDATA") {
        bins.push(PathBuf::from(roaming).join("npm"))
    }
    // Avoid shell shims and never search the selected project for an executable.
    let node = bins
        .iter()
        .map(|p| p.join("node.exe"))
        .find(|p| p.is_file());
    for bin in bins {
        let npm = bin.join("node_modules/@anthropic-ai/claude-code");
        for exe in [bin.join("claude.exe"), npm.join("bin/claude.exe")] {
            if exe.is_file() {
                return Ok(hidden(&exe));
            }
        }
        let js = npm.join("cli.js");
        if js.is_file()
            && let Some(node) = &node
        {
            let mut cmd = hidden(node);
            cmd.arg(js);
            return Ok(cmd);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "找不到 Windows Claude CLI。請設定 KOMUGI_CLAUDE_EXE 或檢查 PATH，然後重啟 App。",
    ))
}

// Closing a workspace terminal must also stop tool processes launched by Claude.
#[cfg(windows)]
pub fn terminal_job(
    child: &dyn portable_pty::Child,
) -> io::Result<std::os::windows::io::OwnedHandle> {
    use std::{
        mem::{size_of, zeroed},
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the non-null handle was created above and ownership is unique.
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let process = child
        .as_raw_handle()
        .ok_or_else(|| io::Error::other("Missing CLI process handle"))?;
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), process) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}
