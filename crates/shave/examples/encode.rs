//! Independent offline encoder candidate. The picker verifies every
//! compressed stream with the site's decoder before accepting it.
use brotli::{BrotliCompress, enc::BrotliEncoderParams};
use std::io::{self, Read, Write};

fn main() -> io::Result<()> {
    let mut input = Vec::new();
    io::stdin().read_to_end(&mut input)?;
    let mut params = BrotliEncoderParams {
        quality: 11,
        lgwin: if input.len() <= 65520 { 16 } else { 22 },
        size_hint: input.len(),
        ..Default::default()
    };
    if std::env::args().nth(1).as_deref() == Some("--short-distances") {
        params.dist.num_direct_distance_codes = 2;
    }
    let mut out = Vec::new();
    BrotliCompress(&mut input.as_slice(), &mut out, &params)?;
    // For small inputs the estimated distance code cost can disagree with
    // the final Huffman headers. Try the actual streams when requested.
    if std::env::args().nth(1).as_deref() == Some("--direct") {
        for disable in [0, 1] {
            for direct in 0..=15 {
                let mut trial = params.clone();
                trial.disable_literal_context_modeling = disable;
                trial.avoid_distance_prefix_search = true;
                trial.dist.num_direct_distance_codes = direct;
                let mut candidate = Vec::new();
                BrotliCompress(&mut input.as_slice(), &mut candidate, &trial)?;
                if candidate.len() < out.len() {
                    out = candidate;
                }
            }
        }
    }
    io::stdout().write_all(&out)
}
