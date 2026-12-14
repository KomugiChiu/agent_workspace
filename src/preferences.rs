use serde_json::{Value, json};
use std::{fs, io, path::PathBuf};
#[derive(Clone, Debug)]
pub struct Preferences {
    pub ui_font: String,
    pub ui_size: i32,
    pub terminal_font: String,
    pub terminal_size: i32,
    pub compose: bool,
    pub dark: bool,
    pub sidebar_width: f32,
    pub notify_done: bool,
    pub notify_permission: bool,
    pub notify_background: bool,
}
fn valid_font(value: &Value, default: &str) -> String {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
        .unwrap_or(default)
        .to_owned()
}
impl Preferences {
    pub fn defaults(ui: &str, terminal: &str) -> Self {
        Self {
            ui_font: ui.into(),
            ui_size: 15,
            terminal_font: terminal.into(),
            terminal_size: 14,
            compose: true,
            dark: false,
            sidebar_width: 253.,
            notify_done: true,
            notify_permission: true,
            notify_background: true,
        }
    }
    fn path() -> PathBuf {
        crate::claude::data().join("settings.json")
    }
    pub fn load(default: Self) -> io::Result<Self> {
        let bytes = match fs::read(Self::path()) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(default),
            Err(e) => return Err(e),
        };
        let value: Value = serde_json::from_slice(&bytes)?;
        Ok(Self::from_value(&value, &default))
    }
    fn from_value(v: &Value, default: &Self) -> Self {
        Self {
            ui_font: valid_font(&v["ui_font"], &default.ui_font),
            terminal_font: valid_font(&v["terminal_font"], &default.terminal_font),
            ui_size: v["ui_size"]
                .as_i64()
                .unwrap_or(default.ui_size as i64)
                .clamp(10, 24) as i32,
            terminal_size: v["terminal_size"]
                .as_i64()
                .unwrap_or(default.terminal_size as i64)
                .clamp(10, 32) as i32,
            compose: v["compose"].as_bool().unwrap_or(default.compose),
            dark: v["dark"].as_bool().unwrap_or(default.dark),
            notify_done: v["notify_done"].as_bool().unwrap_or(default.notify_done),
            notify_permission: v["notify_permission"]
                .as_bool()
                .unwrap_or(default.notify_permission),
            notify_background: v["notify_background"]
                .as_bool()
                .unwrap_or(default.notify_background),
            sidebar_width: v["sidebar_width"]
                .as_f64()
                .unwrap_or(default.sidebar_width as f64)
                .clamp(205., 420.) as f32,
        }
    }
    pub fn normalized(&self) -> Self {
        Self::from_value(
            &json!({"ui_font":self.ui_font,"terminal_font":self.terminal_font,"ui_size":self.ui_size,"terminal_size":self.terminal_size,"compose":self.compose,"dark":self.dark,"sidebar_width":self.sidebar_width,"notify_done":self.notify_done,"notify_permission":self.notify_permission,"notify_background":self.notify_background}),
            &Self::defaults("Segoe UI", "Consolas"),
        )
    }
    pub fn save(&self) -> io::Result<()> {
        let prefs = self.normalized();
        fs::create_dir_all(crate::claude::data())?;
        let temp = Self::path().with_extension(format!("{}.tmp", std::process::id()));
        fs::write(
            &temp,
            serde_json::to_vec_pretty(&json!({
                "ui_font":prefs.ui_font,"ui_size":prefs.ui_size,
                "terminal_font":prefs.terminal_font,"terminal_size":prefs.terminal_size,
                "compose":prefs.compose,"dark":prefs.dark,"sidebar_width":prefs.sidebar_width,"notify_done":prefs.notify_done,"notify_permission":prefs.notify_permission,"notify_background":prefs.notify_background
            }))?,
        )?;
        fs::rename(temp, Self::path())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalizes_persisted_input() {
        let d = Preferences::defaults("ui", "mono");
        let p = Preferences::from_value(
            &json!({"ui_font":" Custom ","terminal_font":"\0","ui_size":999,"terminal_size":-20}),
            &d,
        );
        assert_eq!(p.ui_font, "Custom");
        assert_eq!(p.terminal_font, "mono");
        assert_eq!((p.ui_size, p.terminal_size), (24, 10));
        assert!(p.compose);
        assert!(p.notify_done && p.notify_permission && p.notify_background);
        let p = Preferences::from_value(
            &json!({"compose":false,"dark":true,"sidebar_width":999,"notify_done":false}),
            &d,
        );
        assert!(!p.compose);
        assert!(p.dark);
        assert_eq!(p.sidebar_width, 420.);
        assert!(!p.notify_done && p.notify_permission);
    }
}
