//! The model folders on one Spark: what is under `~/models` (Vade's models, others, and work
//! folders left behind), how big each is, how much room is free, and taking one away when the
//! owner asks. Reading is free; a folder is removed only on the owner's second click.

use crate::engine::on_head;
use crate::prep::output;
use crate::rack::Device;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Default)]
pub struct Disk {
    pub looking: bool,
    /// Bytes free where the models are.
    pub free: u64,
    /// Each folder under `~/models` as `publisher/model` (or a hidden work folder `.name`), and its size.
    pub folders: Vec<(String, u64)>,
    pub doing: Option<String>,
    pub said: Option<String>,
}

pub type Shared = Arc<Mutex<Disk>>;

const LOOK: &str = r#"m="$HOME/models"; [ -d "$m" ] || { echo "free=$(df -B1 --output=avail "$HOME" | tail -1 | tr -d ' ')"; exit 0; }
cd "$m"; echo "free=$(df -B1 --output=avail . | tail -1 | tr -d ' ')"
for d in */*/ .[!.]*/; do d=${d%/}; [ -d "$d" ] || continue; echo "dir|$d|$(du -sb "$d" 2>/dev/null | cut -f1)"; done; true"#;

fn parse(text: &str) -> (u64, Vec<(String, u64)>) {
    let free = text.lines().find_map(|l| l.strip_prefix("free=")).and_then(|n| n.trim().parse().ok()).unwrap_or(0);
    let mut folders: Vec<(String, u64)> = text
        .lines()
        .filter_map(|l| l.strip_prefix("dir|"))
        .filter_map(|l| l.rsplit_once('|').map(|(d, n)| (d.to_string(), n.trim().parse().unwrap_or(0))))
        .collect();
    folders.sort_by(|a, b| b.1.cmp(&a.1));
    (free, folders)
}

/// A folder name that can be removed safely: `publisher/model` or `.work`, plain characters only.
pub fn removable(name: &str) -> bool {
    let parts: Vec<&str> = name.split('/').collect();
    !name.is_empty()
        && parts.len() <= 2
        && parts.iter().all(|p| !p.is_empty() && *p != "." && *p != ".." && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)))
        && (parts.len() == 2 || name.starts_with('.'))
}

fn read(shared: &Shared, d: &Device) {
    let said = output(&mut on_head(d, LOOK), None);
    let mut v = shared.lock().unwrap();
    match said {
        Ok(text) => (v.free, v.folders) = parse(&text),
        Err(e) => v.said = Some(format!("The Spark did not answer: {e}")),
    }
    v.looking = false;
}

/// Starts reading a Spark's model folders. Reads only.
pub fn look(d: &Device) -> Shared {
    let shared: Shared = Arc::new(Mutex::new(Disk { looking: true, ..Disk::default() }));
    let (out, d) = (shared.clone(), d.clone());
    std::thread::spawn(move || read(&out, &d));
    shared
}

/// Removes one folder under `~/models` (and Vade's `.sha256` note beside it), then reads again.
pub fn remove(shared: &Shared, d: &Device, name: &str) {
    if !removable(name) {
        return;
    }
    shared.lock().unwrap().doing = Some(format!("Removing {name}"));
    let (out, d, name) = (shared.clone(), d.clone(), name.to_string());
    std::thread::spawn(move || {
        let said = output(&mut on_head(&d, &format!("cd \"$HOME/models\" && rm -rf -- '{name}' '{name}.sha256' && rmdir --ignore-fail-on-non-empty -- \"$(dirname '{name}')\" 2>/dev/null; true")), None);
        {
            let mut v = out.lock().unwrap();
            v.doing = None;
            v.said = Some(match said {
                Ok(_) => format!("{name} is removed."),
                Err(e) => format!("{name} could not be removed: {e}"),
            });
        }
        read(&out, &d);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_read_and_only_plain_ones_removed() {
        let (free, f) = parse("free=2000\ndir|nvidia/GLM-5.3-Flash-FP4-Local|177519533403\ndir|.dsv41|900\ndir|Qwen/Qwen3.8-Flash-Next-FP8|188581867084\n");
        assert_eq!(free, 2000);
        assert_eq!(f[0].0, "Qwen/Qwen3.8-Flash-Next-FP8");
        assert!(removable("nvidia/GLM-5.3-Flash-FP4-Local") && removable(".dsv41"));
        for bad in ["", "..", "a/../b", "/etc", "a/b/c", "nvidia", "a;rm -rf x/b", "a/b c", ".", "a/."] {
            assert!(!removable(bad), "{bad}");
        }
        assert!(std::process::Command::new("bash").args(["-n", "-c", LOOK]).status().unwrap().success());
    }
}
