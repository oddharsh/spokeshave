//! Shorten every CSS custom property name the site defines, across the whole
//! staged tree at once.
//!
//! A port of the site's `tools/lib/mangle-custom-properties.ts` and the step
//! 5c sequence in `tools/build.ts` that calls it: refuse runtime-built names,
//! prune definitions nothing reads, plan short names in two tiers, rewrite,
//! and prove the set of dangling references only got renamed. The site's file
//! has the reasoning for each rule; tasks/names/diff.ts holds this port to it
//! byte for byte.
//!
//! Each file is scanned once into byte ranges, and a scan is redone only for a
//! file whose text changed, so the whole step reads the tree about twice. The
//! scans run per file on rayon's pool; planning is one sequential step over
//! them, so the result never depends on the order files arrive in.

use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::{Diagnostic, File, scan};

/// Names a DOM call passes as a literal, so the rename may not touch them.
pub const RESERVED: [&str; 5] = ["--x", "--y", "--lx", "--ly", "--tail"];

const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
const TWO_CHAR_FIRST: usize = ALPHABET.len();
const TWO_CHAR_COUNT: usize = ALPHABET.len() * ALPHABET.len();

/// The i-th short name: `--a` .. `--9`, then `--aa` .. `--99`, then three characters.
pub fn short(i: usize) -> String {
    let mut chars = Vec::new();
    let mut n = i;
    loop {
        chars.push(ALPHABET[n % ALPHABET.len()]);
        if n < ALPHABET.len() {
            break;
        }
        n = n / ALPHABET.len() - 1;
    }
    chars.reverse();
    let mut out = String::from("--");
    out.push_str(std::str::from_utf8(&chars).expect("alphabet is ASCII"));
    out
}

/// FNV-1a, 32-bit, over UTF-16 code units, as the TS computes it with
/// `charCodeAt` and `Math.imul`.
pub fn fnv1a(text: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for unit in text.encode_utf16() {
        h = (h ^ u32::from(unit)).wrapping_mul(0x0100_0193);
    }
    h
}

/// One file's matches, as byte ranges into its current text.
#[derive(Clone, Debug, Default)]
struct Scan {
    tokens: Vec<(usize, usize)>,
    definitions: Vec<(usize, usize)>,
    references: Vec<(usize, usize)>,
}

fn scan_file(text: &str) -> Scan {
    Scan { tokens: scan::tokens(text), definitions: scan::definitions(text), references: scan::references(text) }
}

fn slice(text: &str, range: (usize, usize)) -> &str {
    &text[range.0..range.1]
}

/// Refuse any file that hands a property-name API something other than a
/// literal, or finishes a name with a template literal.
pub fn check_dynamic(files: &[File]) -> Result<(), Vec<Diagnostic>> {
    let offenders: Vec<Diagnostic> = files
        .par_iter()
        .flat_map_iter(|file| {
            let calls = scan::dynamic_property_calls(&file.text).into_iter();
            let templates = scan::template_names(&file.text).into_iter();
            calls.chain(templates).map(|at| {
                let end = file.text.ceil_char_boundary(at + 60);
                let excerpt = file.text[at..end].split_whitespace().collect::<Vec<_>>().join(" ");
                let at32 = u32::try_from(at).unwrap_or(u32::MAX);
                Diagnostic::new(format!("{}: a custom property name is built at runtime: {excerpt}", file.rel), at32, at32)
            })
        })
        .collect();
    if offenders.is_empty() { Ok(()) } else { Err(offenders) }
}

/// Referenced somewhere and defined nowhere.
fn dangling(files: &[File], scans: &[Scan]) -> FxHashSet<String> {
    let mut defined: FxHashSet<&str> = FxHashSet::default();
    for (file, scan) in files.iter().zip(scans) {
        defined.extend(scan.definitions.iter().map(|&r| slice(&file.text, r)));
    }
    let mut dangling = FxHashSet::default();
    for (file, scan) in files.iter().zip(scans) {
        for &r in &scan.references {
            let name = slice(&file.text, r);
            if !defined.contains(name) {
                dangling.insert(name.to_owned());
            }
        }
    }
    dangling
}

/// Drop the custom-property definitions nothing reads, from the stylesheets
/// only, to a fixed point. Rescans each file it edits. Returns the dropped
/// names, sorted.
fn prune_unread(files: &mut [File], scans: &mut [Scan], is_stylesheet: impl Fn(&str) -> bool + Sync) -> Vec<String> {
    let reserved: FxHashSet<&str> = RESERVED.into_iter().collect();
    let mut dropped = Vec::new();
    loop {
        let mut tokens: FxHashMap<&str, usize> = FxHashMap::default();
        let mut definitions: FxHashMap<&str, usize> = FxHashMap::default();
        let mut in_stylesheet: FxHashSet<&str> = FxHashSet::default();
        for (file, scan) in files.iter().zip(scans.iter()) {
            for &r in &scan.tokens {
                *tokens.entry(slice(&file.text, r)).or_insert(0) += 1;
            }
            let stylesheet = is_stylesheet(&file.rel);
            for &r in &scan.definitions {
                let name = slice(&file.text, r);
                *definitions.entry(name).or_insert(0) += 1;
                if stylesheet {
                    in_stylesheet.insert(name);
                }
            }
        }
        let unread: FxHashSet<String> = in_stylesheet
            .into_iter()
            .filter(|name| !reserved.contains(name))
            .filter(|name| tokens.get(name).copied().unwrap_or(0) <= definitions.get(name).copied().unwrap_or(0))
            .map(str::to_owned)
            .collect();
        if unread.is_empty() {
            break;
        }

        let removed: Vec<Vec<String>> = files
            .par_iter_mut()
            .zip(scans.par_iter_mut())
            .map(|(file, scan)| {
                let mut removed = Vec::new();
                if !is_stylesheet(&file.rel) {
                    return removed;
                }
                let mut next = String::with_capacity(file.text.len());
                let mut copied = 0;
                for (decl, name) in scan::declarations(&file.text) {
                    let name = slice(&file.text, name);
                    if unread.contains(name) {
                        next.push_str(&file.text[copied..decl.0]);
                        copied = decl.1;
                        removed.push(name.to_owned());
                    }
                }
                next.push_str(&file.text[copied..]);
                // The TS chains `.replace(/;}/g, "}")` onto every stylesheet's
                // text, whether or not a declaration went.
                let next = next.replace(";}", "}");
                if next != file.text {
                    file.text = next;
                    *scan = scan_file(&file.text);
                }
                removed
            })
            .collect();
        let removed: FxHashSet<String> = removed.into_iter().flatten().collect();
        if removed.is_empty() {
            break;
        }
        dropped.extend(removed);
    }
    dropped.sort();
    dropped
}

/// Short names in the site's two tiers: names a shell file defines, ranked by
/// their uses in shell files; everything else placed by a hash of its name.
/// Returns the map in the TS's insertion order (tier 1, then tier 2).
fn plan(files: &[File], scans: &[Scan], shell: &FxHashSet<String>) -> Vec<(String, String)> {
    let mut defined: FxHashSet<&str> = FxHashSet::default();
    let mut shell_defined: FxHashSet<&str> = FxHashSet::default();
    let mut shell_uses: FxHashMap<&str, usize> = FxHashMap::default();
    // Every custom-property-shaped token already in the tree, so a short name
    // never collides with a literal one something references.
    let mut present: FxHashSet<&str> = RESERVED.into_iter().collect();
    for (file, scan) in files.iter().zip(scans) {
        let in_shell = shell.contains(&file.rel);
        for &r in &scan.definitions {
            let name = slice(&file.text, r);
            defined.insert(name);
            if in_shell {
                shell_defined.insert(name);
            }
        }
        if in_shell {
            for &r in &scan.references {
                *shell_uses.entry(slice(&file.text, r)).or_insert(0) += 1;
            }
        }
        present.extend(scan.tokens.iter().map(|&r| slice(&file.text, r)));
    }
    for name in RESERVED {
        defined.remove(name);
    }

    let mut claimed: FxHashSet<String> = FxHashSet::default();
    let taken = |claimed: &FxHashSet<String>, c: &str| present.contains(c) || claimed.contains(c);
    let mut map = Vec::new();
    let mut claim = |claimed: &mut FxHashSet<String>, name: &str, candidate: String| {
        let shorter = candidate.len() < name.len();
        claimed.insert(candidate.clone());
        if shorter {
            map.push((name.to_owned(), candidate));
        }
    };

    let mut tier1: Vec<&str> = defined.iter().copied().filter(|n| shell_defined.contains(n)).collect();
    tier1.sort_by(|a, b| {
        let uses = |n: &str| shell_uses.get(n).copied().unwrap_or(0);
        uses(b).cmp(&uses(a)).then_with(|| a.cmp(b))
    });
    let mut i = 0;
    for name in tier1 {
        let mut candidate = short(i);
        i += 1;
        while taken(&claimed, &candidate) {
            candidate = short(i);
            i += 1;
        }
        claim(&mut claimed, name, candidate);
    }

    let mut tier2: Vec<&str> = defined.iter().copied().filter(|n| !shell_defined.contains(n)).collect();
    tier2.sort();
    let mut overflow = TWO_CHAR_FIRST + TWO_CHAR_COUNT;
    for name in tier2 {
        let home = fnv1a(name) as usize % TWO_CHAR_COUNT;
        let mut candidate = (0..TWO_CHAR_COUNT).map(|k| short(TWO_CHAR_FIRST + (home + k) % TWO_CHAR_COUNT)).find(|c| !taken(&claimed, c));
        // All 1,296 two-character names taken: carry on into three characters.
        while candidate.as_ref().is_none_or(|c| taken(&claimed, c)) {
            candidate = Some(short(overflow));
            overflow += 1;
        }
        claim(&mut claimed, name, candidate.expect("loop exits with a candidate"));
    }
    map
}

/// Rewrite one file from its token ranges: every whole token the map names.
/// None when no token in the file is renamed.
fn apply(text: &str, tokens: &[(usize, usize)], map: &FxHashMap<&str, &str>) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut renamed = false;
    for &range in tokens {
        if let Some(short) = map.get(slice(text, range)) {
            out.push_str(&text[copied..range.0]);
            out.push_str(short);
            copied = range.1;
            renamed = true;
        }
    }
    if !renamed {
        return None;
    }
    out.push_str(&text[copied..]);
    Some(out)
}

/// What one run of step 5c did.
#[derive(Clone, Debug)]
pub struct Renamed {
    /// Every input file, rewritten, in input order.
    pub files: Vec<File>,
    /// Long name to short name, tier 1 then tier 2.
    pub map: Vec<(String, String)>,
    /// Definitions pruned because nothing reads them, sorted.
    pub dropped: Vec<String>,
}

/// The whole step: refuse dynamic names, prune, plan, rewrite, prove.
/// `floor` is the fewest renamed names that counts as a working scan.
pub fn rename(mut files: Vec<File>, shell: &FxHashSet<String>, floor: usize) -> Result<Renamed, Vec<Diagnostic>> {
    check_dynamic(&files)?;
    let mut scans: Vec<Scan> = files.par_iter().map(|f| scan_file(&f.text)).collect();
    let dangling_staged = dangling(&files, &scans);
    let dropped = prune_unread(&mut files, &mut scans, |rel| rel.ends_with(".css"));
    let before = dangling(&files, &scans);
    if dangling_staged != before {
        return Err(vec![Diagnostic::new("pruning unread definitions changed the dangling var() set", 0, 0)]);
    }

    let map = plan(&files, &scans, shell);
    if map.len() < floor {
        return Err(vec![Diagnostic::new(format!("only {} custom properties renamed, expected at least {floor}", map.len()), 0, 0)]);
    }
    let lookup: FxHashMap<&str, &str> = map.iter().map(|(long, short)| (long.as_str(), short.as_str())).collect();
    let expected: FxHashSet<String> = before.iter().map(|n| lookup.get(n.as_str()).map_or_else(|| n.clone(), |s| (*s).to_owned())).collect();

    // Rewrite, rescanning only the files the rename touched, for the proof:
    // the dangling set after is the one before, renamed.
    let rewritten: Vec<(File, Scan)> = files
        .into_par_iter()
        .zip(scans.into_par_iter())
        .map(|(file, scan)| match apply(&file.text, &scan.tokens, &lookup) {
            Some(text) => {
                let scan = scan_file(&text);
                (File { rel: file.rel, text }, scan)
            }
            None => (file, scan),
        })
        .collect();
    let (after, after_scans): (Vec<File>, Vec<Scan>) = rewritten.into_iter().unzip();
    let actual = dangling(&after, &after_scans);
    if expected != actual {
        let mut appeared: Vec<&String> = actual.iter().filter(|n| !expected.contains(*n)).collect();
        let mut vanished: Vec<&String> = expected.iter().filter(|n| !actual.contains(*n)).collect();
        appeared.sort();
        vanished.sort();
        return Err(vec![Diagnostic::new(
            format!("the dangling var() set changed: newly dangling {appeared:?}, no longer dangling {vanished:?}"),
            0,
            0,
        )]);
    }
    Ok(Renamed { files: after, map, dropped })
}
