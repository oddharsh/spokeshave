//! Time the whole custom-property step on a dumped tree: min and median of N runs.
//!   RAYON_NUM_THREADS=1 cargo run --release -p shave_names --example profile -- staged.json shell.json 20
use std::time::Instant;

use rustc_hash::FxHashSet;
use shave_names::File;
use shave_names::custom_properties::rename;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let staged: Vec<(String, String)> = serde_json::from_str(&std::fs::read_to_string(&args[1]).expect("read")).expect("parse");
    let shell: FxHashSet<String> = serde_json::from_str::<Vec<String>>(&std::fs::read_to_string(&args[2]).expect("read")).expect("parse").into_iter().collect();
    let runs: usize = args.get(3).map_or(20, |n| n.parse().expect("run count"));
    let files: Vec<File> = staged.into_iter().map(|(rel, text)| File { rel, text }).collect();
    let mut micros: Vec<u128> = (0..runs)
        .map(|_| {
            let input = files.clone();
            let t = Instant::now();
            let renamed = rename(input, &shell, 80).expect("rename");
            let elapsed = t.elapsed().as_micros();
            assert_eq!(renamed.map.len(), 192);
            elapsed
        })
        .collect();
    micros.sort_unstable();
    println!("min {:.1} ms, median {:.1} ms over {runs} runs", micros[0] as f64 / 1000.0, micros[runs / 2] as f64 / 1000.0);
}
