// Watch only the project index and its immediate children. Never recurse into
// workspaces, tool outputs, or subagent logs.
use crate::{claude, ui::App};
use notify::{EventKind, RecursiveMode::NonRecursive, Watcher};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};

fn folders(root: &Path) -> HashSet<PathBuf> {
    let mut dirs = HashSet::new();
    if let Some(parent) = root.ancestors().skip(1).find(|p| p.is_dir()) {
        dirs.insert(parent.to_path_buf());
    }
    if root.is_dir() {
        dirs.insert(root.to_owned());
        if let Ok(items) = fs::read_dir(root) {
            for item in items.flatten() {
                if item.file_type().is_ok_and(|t| t.is_dir()) {
                    dirs.insert(item.path());
                }
            }
        }
    }
    dirs
}

pub fn start(app: slint::Weak<App>) -> notify::Result<()> {
    let root = claude::root();
    let (tx, rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if !matches!(&event,Ok(e) if matches!(e.kind,EventKind::Access(_))) {
            let _ = tx.send(event);
        }
    })?;
    let mut dirs = folders(&root);
    for dir in &dirs {
        watcher.watch(dir, NonRecursive)?;
    }
    thread::spawn(move || {
        while let Ok(event) = rx.recv() {
            thread::sleep(Duration::from_millis(110));
            let mut paths = HashSet::new();
            let mut recheck = false;
            for res in std::iter::once(event).chain(rx.try_iter()) {
                let Ok(ev) = res else {
                    recheck = true;
                    continue;
                };
                if ev.need_rescan() {
                    recheck = true;
                }
                for path in ev.paths {
                    if root.starts_with(&path) || path.parent() == Some(&root) {
                        recheck = true;
                    } else if path.parent().and_then(Path::parent) == Some(&root)
                        && path.extension().is_some_and(|e| e == "jsonl")
                    {
                        paths.insert(path);
                    }
                }
            }
            if recheck {
                let next = folders(&root);
                for dir in dirs.difference(&next) {
                    let _ = watcher.unwatch(dir);
                }
                for dir in next.difference(&dirs) {
                    if watcher.watch(dir, NonRecursive).is_err() {
                        let _ = app.upgrade_in_event_loop(|a| {
                            a.set_watching(false);
                            a.set_notice("無法監聽對話，請手動重整".into());
                        });
                        return;
                    }
                }
                dirs = next;
            }
            if paths.is_empty() && !recheck {
                continue;
            }
            if app
                .upgrade_in_event_loop(move |a| {
                    if recheck {
                        a.invoke_changed("".into())
                    } else {
                        for path in paths {
                            a.invoke_changed(path.to_string_lossy().as_ref().into())
                        }
                    }
                })
                .is_err()
            {
                return;
            }
        }
    });
    Ok(())
}
