//! What each Spark is doing right now: memory in use, its graphics card's load, temperature
//! and power. Read every few seconds over the app's SSH while the rack is on the stage.
//! It reads only.

use crate::engine::on_head;
use crate::prep::output;
use crate::rack::Device;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    /// Memory in use and in all, in GiB.
    pub used: f32,
    pub total: f32,
    /// The graphics card: load in percent, degrees Celsius, watts.
    pub load: f32,
    pub heat: f32,
    pub watts: f32,
}

pub type Shared = Arc<Mutex<BTreeMap<String, Reading>>>;

const ASK: &str = r#"awk '/MemTotal/{t=$2}/MemAvailable/{a=$2}END{printf "mem=%.1f %.1f\n", (t-a)/1048576, t/1048576}' /proc/meminfo
nvidia-smi --query-gpu=utilization.gpu,temperature.gpu,power.draw --format=csv,noheader,nounits 2>/dev/null | head -1 | sed 's/^/gpu=/'"#;

fn parse(text: &str) -> Option<Reading> {
    let line = |k: &str| text.lines().find_map(|l| l.strip_prefix(k));
    let mem: Vec<f32> = line("mem=")?.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    let gpu: Vec<f32> = line("gpu=").unwrap_or("").split(',').map(|n| n.trim().parse().unwrap_or(0.0)).collect();
    let at = |i: usize| gpu.get(i).copied().unwrap_or(0.0);
    Some(Reading { used: *mem.first()?, total: *mem.get(1)?, load: at(0), heat: at(1), watts: at(2) })
}

/// Keeps reading the Sparks until `alive` is put out. A Spark that does not answer loses its reading.
pub fn watch(sparks: Vec<Device>, alive: Arc<AtomicBool>) -> Shared {
    let shared: Shared = Arc::new(Mutex::new(BTreeMap::new()));
    for d in sparks.into_iter().filter(|d| !d.user.is_empty() || d.this) {
        let (out, alive) = (shared.clone(), alive.clone());
        std::thread::spawn(move || {
            while alive.load(Ordering::Relaxed) {
                // Ten seconds at most: a graphics card that is stuck must not hold the reading for ever.
                match output(&mut on_head(&d, &format!("timeout 10 sh -c '{}'", ASK.replace('\'', r"'\''"))), None).ok().and_then(|t| parse(&t)) {
                    Some(r) => out.lock().unwrap().insert(d.address.clone(), r),
                    None => out.lock().unwrap().remove(&d.address),
                };
                std::thread::sleep(Duration::from_secs(4));
            }
        });
    }
    shared
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sparks_answer_is_read() {
        let r = parse("mem=5.1 123.2\ngpu=0, 39, 3.89\n").unwrap();
        assert_eq!(r, Reading { used: 5.1, total: 123.2, load: 0.0, heat: 39.0, watts: 3.89 });
        assert_eq!(parse("mem=5.1 123.2\n").map(|r| r.watts), Some(0.0));
        assert!(parse("gpu=1, 2, 3").is_none());
        assert!(std::process::Command::new("sh").args(["-n", "-c", ASK]).status().unwrap().success());
    }
}
