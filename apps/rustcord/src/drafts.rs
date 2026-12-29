//! What you were writing when you closed Crepuscolo: each chat's message box,
//! kept in the account's own folder (`drafts.json`) until you send it.

use discord::model::Id;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// The drafts kept in `path`. A missing or damaged file has none.
pub fn load(path: &Path) -> HashMap<Id, String> {
    let file: BTreeMap<String, String> = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    file.into_iter().filter_map(|(channel, text)| Some((Id(channel.parse().ok()?), text))).collect()
}

/// Write the drafts worth keeping to `path`; with none, there's no file.
pub fn save(path: &Path, drafts: &HashMap<Id, String>) {
    let file: BTreeMap<String, &String> = kept(drafts).map(|(c, t)| (c.to_string(), t)).collect();
    if file.is_empty() {
        let _ = std::fs::remove_file(path);
    } else if let Ok(bytes) = serde_json::to_vec(&file) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        crate::cache::write_atomically(path, &bytes);
    }
}

/// The drafts worth keeping: an empty box is none.
pub fn kept(drafts: &HashMap<Id, String>) -> impl Iterator<Item = (&Id, &String)> {
    drafts.iter().filter(|(_, text)| !text.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drafts_come_back_until_they_are_sent() {
        let dir = std::env::temp_dir().join(format!("crepuscolo-drafts-{}", std::process::id()));
        let path = dir.join("1").join("drafts.json");
        let drafts = |list: &[(u64, &str)]| list.iter().map(|(c, t)| (Id(*c), t.to_string())).collect::<HashMap<_, _>>();
        assert!(load(&path).is_empty());
        save(&path, &drafts(&[(10, "ciao"), (11, "  ")]));
        // (An empty box is no draft.)
        assert_eq!(load(&path), drafts(&[(10, "ciao")]));
        // Sent: nothing is left of it.
        save(&path, &drafts(&[]));
        assert!(!path.exists());
        // A damaged file is no drafts, not an error.
        std::fs::write(&path, b"{oops").unwrap();
        assert!(load(&path).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
