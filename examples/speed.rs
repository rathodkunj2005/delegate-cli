//! Times whole runs of a built `delegate`: cargo run --release --example speed -- target/release/delegate
use std::process::{Command, Stdio};
use std::time::Instant;

fn main() {
    let program = std::env::args().nth(1).expect("the path of delegate");
    let home = std::env::temp_dir().join(format!("delegate-speed-{}", std::process::id()));
    let run = |args: &[&str]| { Command::new(&program).args(args).env("DELEGATE_HOME", &home).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().expect("run") };
    run(&["ls"]);
    for args in [&["version"][..], &["help"], &["ls", "--all", "--json"]] {
        let mut times: Vec<f64> = (0..30).map(|_| { let start = Instant::now(); run(args); start.elapsed().as_secs_f64() * 1_000.0 }).collect();
        times.sort_by(f64::total_cmp);
        println!("delegate {:<16} median {:.1} ms, slowest {:.1} ms", args.join(" "), times[15], times[29]);
    }
    run(&["shutdown"]);
    let _ = std::fs::remove_dir_all(home);
}
