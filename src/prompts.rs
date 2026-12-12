//! Vade's saved prompts on the rack's Sparks (its prompt cache on their disks, Vade 0.4.2's
//! `vade cache`), as the head asks every Spark at once: how much each holds, and a clear of them
//! all. Removing them changes no answer: a long prompt is read in full again the next time.

use crate::engine::{on_head, safe};
use crate::prep::output;
use crate::rack::Device;
use crate::run::Reach;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Default)]
pub struct Saved {
    /// Each Spark that answered: its address, its name as shown, and the bytes it holds.
    pub sparks: Vec<(String, String, u64)>,
    pub asking: bool,
    pub clearing: bool,
    /// What went wrong at the last ask or clear.
    pub said: Option<String>,
}

impl Saved {
    pub fn total(&self) -> u64 {
        self.sparks.iter().map(|s| s.2).sum()
    }
}

pub type Shared = Arc<Mutex<Saved>>;

/// The Sparks as the head names them for ssh, all plain enough to be typed there.
fn names(sparks: &[Reach]) -> Option<String> {
    (!sparks.is_empty() && sparks.iter().all(|r| safe(&r.name))).then(|| sparks.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(","))
}

/// Vade's answer (`vade.cache.v1`), each machine by the name it was asked as.
fn read(text: &str, sparks: &[Reach]) -> Result<Vec<(String, String, u64)>, String> {
    let v: serde_json::Value = serde_json::from_str(text.lines().find(|l| l.starts_with('{')).unwrap_or("")).map_err(|_| text.trim().lines().last().unwrap_or("Vade did not answer.").to_string())?;
    let machines = v["machines"].as_array().cloned().unwrap_or_default();
    let mut out = vec![];
    for r in sparks {
        if let Some(m) = machines.iter().find(|m| m["name"].as_str() == Some(r.name.as_str())).filter(|m| m["error"].is_null()) {
            let shown = if r.device.name.is_empty() { r.device.address.clone() } else { r.device.name.clone() };
            out.push((r.device.address.clone(), shown, m["total_bytes"].as_u64().unwrap_or(0)));
        }
    }
    Ok(out)
}

/// Asks the head how much each Spark holds, in the background.
pub fn ask(shared: &Shared, head: &Device, sparks: &[Reach]) {
    let Some(list) = names(sparks) else { return };
    if std::mem::replace(&mut shared.lock().unwrap().asking, true) {
        return;
    }
    let (shared, head, sparks) = (shared.clone(), head.clone(), sparks.to_vec());
    std::thread::spawn(move || {
        let said = output(&mut on_head(&head, &format!("timeout 90 vade cache status --sparks {list} --json 2>&1")), None).and_then(|t| read(&t, &sparks));
        let mut s = shared.lock().unwrap();
        s.asking = false;
        match said {
            Ok(found) => {
                s.sparks = found;
                s.said = None;
            }
            Err(e) => s.said = Some(e),
        }
    });
}

/// Clears every Spark's saved prompts (`vade cache clear --yes`), then asks again.
pub fn clear(shared: &Shared, head: &Device, sparks: &[Reach]) {
    let Some(list) = names(sparks) else { return };
    {
        let mut s = shared.lock().unwrap();
        if s.clearing {
            return;
        }
        s.clearing = true;
        s.said = None;
    }
    let (shared, head, sparks) = (shared.clone(), head.clone(), sparks.to_vec());
    std::thread::spawn(move || {
        let done = output(&mut on_head(&head, &format!("timeout 300 vade cache clear --yes --sparks {list} --json 2>&1")), None).and_then(|t| read(&t, &sparks));
        let said = output(&mut on_head(&head, &format!("timeout 90 vade cache status --sparks {list} --json 2>&1")), None).and_then(|t| read(&t, &sparks));
        let mut s = shared.lock().unwrap();
        s.clearing = false;
        if let Err(e) = done {
            s.said = Some(format!("Vade could not clear the saved prompts: {e}"));
        }
        if let Ok(found) = said {
            s.sparks = found;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reach(name: &str, shown: &str, ip: &str) -> Reach {
        Reach { device: Device { name: shown.into(), address: ip.into(), mac: String::new(), kind: "spark".into(), this: false, user: "u".into(), ssh: String::new(), models: String::new(), own: String::new(), drawing: String::new() }, name: name.into() }
    }

    #[test]
    fn each_spark_is_read_by_the_name_the_head_asked_it_as() {
        let sparks = [reach("s0nny@10.0.0.1", "spark-a", "10.0.0.1"), reach("spark-b", "spark-b", "10.0.0.2"), reach("spark-c", "", "10.0.0.3")];
        let said = r#"{"schema":"vade.cache.v1","action":"status","machines":[{"name":"s0nny@10.0.0.1","total_bytes":38415122461,"error":null},{"name":"spark-b","total_bytes":0,"error":null},{"name":"spark-c","total_bytes":5,"error":"ssh: connect to host"}]}"#;
        let found = read(said, &sparks).unwrap();
        assert_eq!(found, [("10.0.0.1".to_string(), "spark-a".to_string(), 38415122461), ("10.0.0.2".to_string(), "spark-b".to_string(), 0)]);
        assert!(read("error: unknown command cache", &sparks).unwrap_err().contains("unknown command"));
        assert_eq!(names(&sparks).as_deref(), Some("s0nny@10.0.0.1,spark-b,spark-c"));
        assert_eq!(names(&[reach("a b", "", "1")]), None);
    }
}
