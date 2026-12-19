//! Minify every file a corpus manifest lists and write the results.
//!
//! ```sh
//! cargo run --release -p shave --example site -- <manifest.json> <out-dir> [staged.json shell.json]
//! ```
//!
//! Writes each output to `<out-dir>/<rel>` and a `report.json` beside them.
//! With a staged tree and shell list (tasks/names/dump-preload.ts writes both),
//! the run adds the names phase; an input with no `staged` path is taken to be
//! served from `public/<rel>`, which is where the site stages every corpus kind.
//! Set `RAYON_NUM_THREADS=1` for a serial run to compare against.

use std::{fs, path::PathBuf, process::ExitCode, time::Instant};

fn read_json<T: serde::de::DeserializeOwned>(path: &PathBuf) -> Result<T, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn main() -> ExitCode {
    let mut raw_args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let mut run_opts = shave::RunOptions::default();
    if let Some(first) = raw_args.first().and_then(|s| s.to_str()) {
        match first {
            "--sota" => {
                run_opts = shave::RunOptions::sota();
                raw_args.remove(0);
            }
            "--sota-structural" => {
                run_opts = shave::RunOptions::sota_structural();
                raw_args.remove(0);
            }
            _ => {}
        }
    }
    let (manifest, out_dir, staged) = match raw_args.as_slice() {
        [manifest, out_dir] => (manifest, out_dir, None),
        [manifest, out_dir, staged, shell] => (manifest, out_dir, Some((staged, shell))),
        _ => {
            eprintln!("usage: site [--sota|--sota-structural] <manifest.json> <out-dir> [staged.json shell.json]");
            return ExitCode::FAILURE;
        }
    };
    let mut inputs: Vec<shave::Input> = match read_json(manifest) {
        Ok(inputs) => inputs,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let staged = match staged {
        None => None,
        Some((staged, shell)) => {
            let files: Vec<(String, String)> = match read_json(staged) {
                Ok(files) => files,
                Err(error) => {
                    eprintln!("{error}");
                    return ExitCode::FAILURE;
                }
            };
            let shell: Vec<String> = match read_json(shell) {
                Ok(shell) => shell,
                Err(error) => {
                    eprintln!("{error}");
                    return ExitCode::FAILURE;
                }
            };
            // Only CSS takes part, because only its corpus source predates the
            // rename: the build writes the `.src.html` twins after step 5c, so
            // they already hold short names, and placing them would hand the
            // planner hundreds of literal `--b`s to skip (measured 2026-12-07:
            // luna.css's `--hue-luna` went from `--b` to `--b5`). JS joins when
            // its minifier exists.
            for input in inputs.iter_mut().filter(|input| input.kind == shave::Kind::Css) {
                input.staged.get_or_insert_with(|| format!("public/{}", input.rel));
            }
            Some(shave::Staged {
                files: files.into_iter().map(|(rel, text)| shave_names::File { rel, text }).collect(),
                shell: shell.into_iter().collect(),
                floor: 80,
            })
        }
    };

    let started = Instant::now();
    let (outputs, program, names, timings) = shave::run_with_options(inputs, staged, &run_opts);
    let wall_us = started.elapsed().as_micros();

    let mut failed = 0;
    for output in &outputs {
        match &output.code {
            Some(code) => {
                let path = out_dir.join(&output.rel);
                fs::create_dir_all(path.parent().expect("rel has a parent")).expect("create out dir");
                fs::write(&path, code).expect("write output");
            }
            None => {
                failed += 1;
                eprintln!("{}: {}", output.rel, output.errors.join("; "));
            }
        }
    }
    for error in &names.errors {
        eprintln!("names: {error}");
    }
    let report = serde_json::json!({
        "wall_us": wall_us,
        "timings": timings,
        "cross_file_globals": program.cross_file_globals,
        "names": names,
        "files": outputs,
    });
    fs::write(out_dir.join("report.json"), serde_json::to_string_pretty(&report).expect("serialize")).expect("write report");
    let bytes_in: usize = outputs.iter().map(|o| o.bytes_in).sum();
    let bytes_out: usize = outputs.iter().map(|o| o.bytes_out).sum();
    println!(
        "{} files, {failed} failed, {bytes_in} -> {bytes_out} B raw, {wall_us} us wall on {} threads; names: {} renamed, {} dropped, {} outputs placed in {} staged files",
        outputs.len(),
        timings.threads,
        names.renamed,
        names.dropped,
        names.outputs_placed,
        names.staged_files
    );
    if failed == 0 && names.errors.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
