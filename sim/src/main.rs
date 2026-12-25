//! Симулятор: настоящий движок программы работает с выдуманным рабочим столом. `cargo run` проверяет все сценарии разом,
//! это около минуты, `cargo run -- <имя>` - один, с журналом на экране.

#![allow(dead_code)]

#[path = "../../src/config.rs"]
mod config;
#[path = "../../src/ddc.rs"]
mod ddc;
mod desk;
#[path = "../../src/edid.rs"]
mod edid;
#[path = "../../src/engine.rs"]
mod engine;
#[path = "../../src/geom.rs"]
mod geom;
#[path = "../../src/history.rs"]
mod history;
mod journal;
#[path = "../../src/known.rs"]
mod known;
#[path = "../../src/lang.rs"]
mod lang;
#[path = "../../src/layout.rs"]
mod layout;
#[path = "../../src/monitors.rs"]
mod monitors;
mod registry;
#[path = "../../src/restore.rs"]
mod restore;
mod scenarios;
#[path = "../../src/signals.rs"]
mod signals;
#[path = "../../src/wins.rs"]
mod wins;

use scenarios::ALL;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

static FAULTS: AtomicU32 = AtomicU32::new(0);

fn say(text: &str) {
    println!("  [{:>6}] {text}", windows::world::ms());
}

fn fault(text: &str) {
    FAULTS.fetch_add(1, Ordering::Relaxed);
    println!("  WRONG: {text}");
}

/// Каждый сценарий идёт отдельным процессом: у движка общее состояние одно на процесс.
fn run_all() -> i32 {
    let exe = std::env::current_exe().expect("путь к симулятору");
    let start = |name: &str| Command::new(&exe).arg(name).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let running: Vec<_> = ALL.iter().map(|(name, _)| (name, start(name).expect("запуск"))).collect();
    let mut failed = 0;
    for (name, child) in running {
        let out = child.wait_with_output().expect("вывод");
        if out.status.success() {
            println!("ok      {name}");
        } else {
            failed += 1;
            println!("FAILED  {name}\n{}", String::from_utf8_lossy(&[out.stdout, out.stderr].concat()));
        }
    }
    println!("{} scenarios, {failed} failed", ALL.len());
    failed
}

fn main() {
    let Some(name) = std::env::args().nth(1) else { std::process::exit(run_all()) };
    let Some((_, scenario)) = ALL.iter().find(|(n, _)| *n == name) else {
        println!("no scenario {name}, there are: {}", ALL.map(|(n, _)| n).join(" "));
        std::process::exit(1);
    };
    scenario();
    std::process::exit(FAULTS.load(Ordering::Relaxed) as i32);
}
