//! Rename every local symbol to a short name, reusing names wherever two
//! symbols are never visible in the same place.
//!
//! The model is oxc's (`oxc_mangler/src/lib.rs:620-898`), written fresh:
//!
//! 1. Liveness. A symbol is live in its declaring scope and in every scope
//!    between it and each place it's used. Two symbols may share a name when
//!    their live sets are disjoint: then no use of one can sit where the other
//!    is in scope, so neither can capture the other.
//! 2. Slots. Walking symbols in scope pre-order, each takes the lowest slot
//!    whose symbols' live sets miss its own (a bitset per slot over scopes).
//! 3. Names. Slot k gets the kth name, so the first symbol of every scope
//!    gets the same name, the second the next, and so on (terser's order).
//!    Functions with the same shape then print the same text, which brotli
//!    matches. Naming the busiest slot first saved 67 B less brotli on the
//!    25 compressed corpus files (88,556 vs 88,489 B, 2026-12-07), though it
//!    won on uncompressed output. Names come from an alphabet ordered by how
//!    often each character appears in the rest of the output, so brotli sees
//!    the same letters it already models.
//!
//! What can't be renamed: pinned symbols (a script's top-level names, a
//! module's exported declarations). What can't be a new name: a keyword, any
//! name the file reads as a global, and any pinned name. Both sets are
//! file-wide, which is coarse and can't capture.

use rustc_hash::{FxHashMap, FxHashSet};
use shave_ecma_ast::Span;
use shave_ecma_scope::{NO_SCOPE, Scopes};

/// The new text for each renamed identifier, keyed by its byte offset.
pub type Renames = FxHashMap<u32, String>;

/// Reserved words, and names a binding can't take in strict code or a module.
const KEYWORDS: &[&str] = &[
    "arguments", "await", "break", "case", "catch", "class", "const", "continue", "debugger", "default", "delete", "do", "else", "enum", "eval",
    "export", "extends", "false", "finally", "for", "function", "if", "implements", "import", "in", "instanceof", "interface", "let", "new",
    "null", "package", "private", "protected", "public", "return", "static", "super", "switch", "this", "throw", "true", "try", "typeof", "var",
    "void", "while", "with", "yield",
];

/// `sample` is the file printed without renames; it sets the alphabet.
pub fn mangle(scopes: &Scopes, source: &str, sample: &str) -> Renames {
    mangle_seeded(scopes, source, sample, 0)
}

/// Seed zero keeps the frequency order. Other seeds permute only allocated
/// one-byte names, after reservation, so slot interference cannot change.
pub fn mangle_seeded(scopes: &Scopes, source: &str, sample: &str, mut seed: u32) -> Renames {
    let symbol_count = scopes.symbol_scope.len();
    let words = scopes.parent.len().div_ceil(64);
    let live = live_scopes(scopes);

    // 2. Slots, in scope pre-order (scope ids are pre-order) then declaration order.
    let mut order: Vec<u32> = (0..symbol_count as u32).filter(|&s| !scopes.symbol_pinned[s as usize]).collect();
    order.sort_by_key(|&s| (scopes.symbol_scope[s as usize], s));
    let mut slot_live: Vec<Vec<u64>> = Vec::new();
    let mut slot_of = vec![u32::MAX; symbol_count];
    for &symbol in &order {
        let scopes_live = &live[symbol as usize];
        let free = |bits: &Vec<u64>| scopes_live.iter().all(|&s| bits[s as usize / 64] & (1 << (s % 64)) == 0);
        let slot = match slot_live.iter().position(free) {
            Some(slot) => slot,
            None => {
                slot_live.push(vec![0; words]);
                slot_live.len() - 1
            }
        };
        for &s in scopes_live {
            slot_live[slot][s as usize / 64] |= 1 << (s % 64);
        }
        slot_of[symbol as usize] = slot as u32;
    }

    // 3. Names for slots, in slot order.
    let reserved = reserved(scopes, source);
    let renamed_text = scopes.occurrences.iter().filter(|o| !scopes.symbol_pinned[o.symbol as usize]).map(|o| o.span);
    let (first, rest) = alphabet(sample, source, renamed_text);
    let mut slot_name = vec![String::new(); slot_live.len()];
    let mut next = 0usize;
    for slot in 0..slot_live.len() {
        let name = loop {
            let candidate = nth_name(next, &first, &rest);
            next += 1;
            if !reserved.contains(candidate.as_str()) {
                break candidate;
            }
        };
        slot_name[slot] = name;
    }

    if seed != 0 {
        let count = slot_name.iter().take_while(|name| name.len() == 1).count();
        for i in (1..count).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            slot_name.swap(i, seed as usize % (i + 1));
        }
    }

    let mut renames = Renames::default();
    for o in &scopes.occurrences {
        let slot = slot_of[o.symbol as usize];
        if slot == u32::MAX {
            continue;
        }
        let name = &slot_name[slot as usize];
        if name != o.span.text(source) {
            renames.insert(o.span.start, name.clone());
        }
    }
    renames
}

fn live_scopes(scopes: &Scopes) -> Vec<Vec<u32>> {
    let symbol_count = scopes.symbol_scope.len();
    let scope_count = scopes.parent.len();

    // 1. Each symbol's live scopes.
    let mut live: Vec<Vec<u32>> = vec![Vec::new(); symbol_count];
    let mut seen = vec![u32::MAX; scope_count];
    for o in &scopes.occurrences {
        let symbol = o.symbol as usize;
        let home = scopes.symbol_scope[symbol];
        let mut scope = o.scope;
        loop {
            assert_ne!(scope, NO_SCOPE, "an occurrence sits inside its symbol's scope");
            if seen[scope as usize] == o.symbol {
                break;
            }
            seen[scope as usize] = o.symbol;
            live[symbol].push(scope);
            if scope == home {
                break;
            }
            scope = scopes.parent[scope as usize];
        }
    }

    live
}

fn reserved<'a>(scopes: &Scopes, source: &'a str) -> FxHashSet<&'a str> {
    let mut reserved: FxHashSet<&str> = KEYWORDS.iter().copied().collect();
    reserved.extend(scopes.unresolved.iter().map(|u| u.span.text(source)));
    for symbol in 0..scopes.symbol_scope.len() {
        if scopes.symbol_pinned[symbol] {
            reserved.insert(scopes.symbol_decl[symbol].text(source));
        }
    }
    reserved
}

/// Validate a stored coloring against today's scopes. A name cannot claim
/// the same live scope twice, or hide a global or a pinned declaration.
pub fn replay(scopes: &Scopes, source: &str, names: &[String]) -> Result<Renames, &'static str> {
    if names.len() != scopes.symbol_scope.len() {
        return Err("binding count changed");
    }
    let reserved = reserved(scopes, source);
    let mut used = FxHashMap::default();
    used.reserve(scopes.occurrences.len());
    for (symbol, name) in names.iter().enumerate() {
        if scopes.symbol_pinned[symbol] {
            if !name.is_empty() {
                return Err("cannot rename a pinned binding");
            }
            continue;
        }
        if name.is_empty()
            || !name.bytes().enumerate().all(|(i, b)| b.is_ascii_alphabetic() || matches!(b, b'_' | b'$') || i > 0 && b.is_ascii_digit())
            || reserved.contains(name.as_str())
        {
            return Err("invalid or reserved name");
        }
    }
    let mut renames = Renames::default();
    renames.reserve(scopes.occurrences.len());
    for o in &scopes.occurrences {
        let symbol = o.symbol as usize;
        let name = &names[symbol];
        if name.is_empty() {
            continue;
        }
        // Replay already knows the color. Claim each live scope directly
        // and stop at the first path we already checked for this symbol.
        let mut scope = o.scope;
        loop {
            if let Some(previous) = used.insert((scope, name.as_str()), symbol) {
                if previous != symbol {
                    return Err("overlapping live scopes");
                }
                break;
            }
            if scope == scopes.symbol_scope[symbol] {
                break;
            }
            scope = scopes.parent[scope as usize];
        }
        if name != o.span.text(source) {
            renames.insert(o.span.start, name.clone());
        }
    }
    Ok(renames)
}

/// Identifier characters by frequency in `sample`, minus the names about to
/// be replaced: one list for a name's first character, one for the rest.
fn alphabet(sample: &str, source: &str, renamed: impl Iterator<Item = Span>) -> (Vec<u8>, Vec<u8>) {
    let mut count = [0i64; 128];
    for b in sample.bytes().filter(u8::is_ascii) {
        count[b as usize] += 1;
    }
    for span in renamed {
        for b in span.text(source).bytes().filter(u8::is_ascii) {
            count[b as usize] -= 1;
        }
    }
    let mut chars: Vec<u8> = (b'a'..=b'z').chain(b'A'..=b'Z').chain(*b"$_").chain(b'0'..=b'9').collect();
    // A stable sort, so ties keep this order and the alphabet is deterministic.
    chars.sort_by_key(|&b| std::cmp::Reverse(count[b as usize]));
    let first = chars.iter().copied().filter(|b| !b.is_ascii_digit()).collect();
    (first, chars)
}

/// The `n`th name: every 1-character name, then every 2-character one, and on.
fn nth_name(mut n: usize, first: &[u8], rest: &[u8]) -> String {
    let mut name = vec![first[n % first.len()]];
    n /= first.len();
    while n > 0 {
        n -= 1;
        name.push(rest[n % rest.len()]);
        n /= rest.len();
    }
    String::from_utf8(name).expect("the alphabet is ASCII")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_run_through_each_length_in_order() {
        let first = b"ab".to_vec();
        let rest = b"ab1".to_vec();
        let names: Vec<String> = (0..10).map(|n| nth_name(n, &first, &rest)).collect();
        assert_eq!(names, ["a", "b", "aa", "ba", "ab", "bb", "a1", "b1", "aaa", "baa"]);
    }
}

/// Offline allocation constraints. Replay still independently verifies the
/// complete allocation against the parsed program before use.
pub fn constraints(scopes: &Scopes, source: &str) -> (Vec<Vec<u32>>, Vec<String>) {
    let mut blocked: Vec<_> = reserved(scopes, source).into_iter().map(str::to_owned).collect();
    blocked.sort_unstable();
    (live_scopes(scopes), blocked)
}
