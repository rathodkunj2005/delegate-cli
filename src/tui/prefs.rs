//! How this terminal looks and behaves. Task settings live in the background service.
use crate::util::{write_atomic, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const STATUS: [(&str, &str); 6] = [("agent", "Agent"), ("model", "Model"), ("effort", "Effort"), ("access", "What the agent may write to"), ("folder", "Folder or branch"), ("hints", "Key hints")];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: String, pub accent: Option<String>, pub vim: bool, pub motion: bool, pub bell: bool, pub title: bool, pub cat: bool, pub details: bool, pub intro: bool, /** The project list, on windows wide enough for it. */ pub sidebar: bool, pub changes: bool,
    pub status: Vec<String>, pub history: Vec<String>,
    /// What the terminal last said about its background, so the first frame already has the right colors.
    pub dark: Option<bool>,
}

impl Default for Preferences {
    fn default() -> Self {
        Preferences { theme: "auto".into(), accent: None, vim: false, motion: true, bell: false, title: true, cat: false, details: false, intro: true, sidebar: true, changes: false, status: ["agent", "model", "effort", "access", "hints"].map(Into::into).into(), history: vec![], dark: None }
    }
}

impl Preferences {
    /// A missing or unknown value keeps its default, so files from other versions still load.
    pub fn load(path: &Path) -> Preferences {
        let saved = std::fs::read(path).ok().and_then(|d| serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(&d).ok()).unwrap_or_default();
        let mut whole = serde_json::to_value(Preferences::default()).unwrap_or_default();
        for (key, value) in saved {
            let Some(old) = whole.get(&key).cloned() else { continue };
            whole[&key] = value;
            if serde_json::from_value::<Preferences>(whole.clone()).is_err() { whole[&key] = old; }
        }
        serde_json::from_value(whole).unwrap_or_default()
    }

    /// What was typed may be private. The folder is open only to its owner.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(folder) = path.parent() { crate::platform::private_dir(folder).map_err(|e| e.to_string())?; }
        write_atomic(path, &serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }

    pub fn remember(&mut self, text: &str) {
        if text.is_empty() || text.len() > 4_096 { return; }
        self.history.retain(|h| h != text);
        self.history.push(text.into());
        if self.history.len() > 300 { self.history.remove(0); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strange_value_does_not_lose_the_others() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("p.json");
        std::fs::write(&path, r#"{"theme":"forest","vim":"maybe","new":1,"history":["a"]}"#).unwrap();
        let loaded = Preferences::load(&path);
        assert!(loaded.theme == "forest" && !loaded.vim && loaded.history == ["a"]);
        loaded.save(&path).unwrap();
        assert_eq!(Preferences::load(&path), loaded);
    }
}
