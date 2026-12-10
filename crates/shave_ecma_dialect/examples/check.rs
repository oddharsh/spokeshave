//! `check <path>[:module]...` prints each file's facts or its refusal, retrying
//! a failed script parse as a module (the corpus oracle's rule).
use shave_ecma_dialect::{SourceKind, check};

fn main() {
    for arg in std::env::args().skip(1) {
        let (path, module) = arg.strip_suffix(":module").map_or((arg.as_str(), false), |p| (p, true));
        let source = std::fs::read_to_string(path).expect("read");
        let name = path.rsplit('/').next().unwrap_or(path);
        let mut result = check(&source, if module { SourceKind::Module } else { SourceKind::Script });
        let mut kind = if module { "module" } else { "script" };
        if result.as_ref().is_err_and(|e| !e[0].message.starts_with(shave_ecma_parser::OUTSIDE)) && !module {
            result = check(&source, SourceKind::Module);
            kind = "module*";
        }
        match result {
            Ok(f) => println!("ok      {name} [{kind}] writes={:?} reads={:?} dynamic={}", f.global_writes, f.global_reads, f.dynamic_global_read),
            Err(e) => {
                let line = source[..e[0].start as usize].matches('\n').count() + 1;
                println!("REFUSED {name}:{line} [{kind}] {}", e[0].message);
            }
        }
    }
}
