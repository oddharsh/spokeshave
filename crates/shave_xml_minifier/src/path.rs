//! SVG path data with the fewest characters and the exact same geometry.
//!
//! Two modes:
//! - `minify` (strict/default): keeps each command letter as written, drops
//!   implicit repeats and unnecessary separators, and respells numbers with
//!   zero allocations per coordinate.
//! - `minify_geometric` (SOTA SVG): uses exact scaled-integer arithmetic
//!   (never floating point) and dynamic programming over the implicit-command
//!   state to pick the shortest exact sequence of absolute/relative commands
//!   (`L`/`l`/`H`/`h`/`V`/`v`, `C`/`c`/`S`/`s`, `Q`/`q`/`T`/`t`, `A`/`a`, `M`/`m`,
//!   `Z`/`z`).

use std::fmt::Write as _;

/// The numbers each command takes, per segment.
#[inline]
fn arity(command: u8) -> Option<usize> {
    Some(match command.to_ascii_lowercase() {
        b'z' => 0,
        b'h' | b'v' => 1,
        b'm' | b'l' | b't' => 2,
        b's' | b'q' => 4,
        b'c' => 6,
        b'a' => 7,
        _ => return None,
    })
}

/// Fast, zero-per-coordinate-allocation strict path minifier.
pub(crate) fn minify(data: &str) -> Result<String, String> {
    let bytes = data.as_bytes();
    let mut out = String::with_capacity(data.len());
    let mut i = skip_separators(bytes, 0, false);
    let mut implicit: Option<u8> = None;
    let mut has_last = false;
    let mut last_had_dot = false;
    let mut num_buf = String::with_capacity(32);

    while i < bytes.len() {
        let command = match bytes[i] {
            b if arity(b).is_some() => {
                i += 1;
                b
            }
            _ => implicit.ok_or_else(|| format!("path data: number without a command at byte {i}"))?,
        };
        let continues_as = match command {
            b'M' => b'L',
            b'm' => b'l',
            other => other,
        };
        if Some(command) != implicit || command.eq_ignore_ascii_case(&b'z') {
            out.push(command as char);
            has_last = false;
            last_had_dot = false;
        }
        implicit = if command.eq_ignore_ascii_case(&b'z') { None } else { Some(continues_as) };
        let count = arity(command).expect("command letters have an arity");
        for argument in 0..count {
            i = skip_separators(bytes, i, argument > 0);
            let flag = command.eq_ignore_ascii_case(&b'a') && (argument == 3 || argument == 4);
            num_buf.clear();
            let (has_dot, end) = if flag { read_flag_into(bytes, i, &mut num_buf)? } else { read_number_into(data, i, &mut num_buf)? };
            i = end;
            let starts_minus = num_buf.as_bytes()[0] == b'-';
            let starts_dot = num_buf.as_bytes()[0] == b'.';
            if has_last && !(starts_minus || (starts_dot && last_had_dot)) {
                out.push(' ');
            }
            out.push_str(&num_buf);
            has_last = true;
            last_had_dot = has_dot;
        }
        let next = skip_separators(bytes, i, true);
        if bytes[i..next].contains(&b',') && bytes.get(next).is_none_or(|&b| arity(b).is_some()) {
            return Err(format!("path data: stray comma at byte {i}"));
        }
        i = next;
    }
    Ok(out)
}

#[inline]
fn skip_separators(bytes: &[u8], mut i: usize, allow_comma: bool) -> usize {
    let mut comma = !allow_comma;
    while let Some(&b) = bytes.get(i) {
        match b {
            b' ' | b'\t' | b'\n' | b'\r' | b'\x0C' => i += 1,
            b',' if !comma => {
                comma = true;
                i += 1;
            }
            _ => break,
        }
    }
    i
}

#[inline]
fn read_flag_into(bytes: &[u8], i: usize, out: &mut String) -> Result<(bool, usize), String> {
    match bytes.get(i) {
        Some(&b @ (b'0' | b'1')) => {
            out.push(b as char);
            Ok((false, i + 1))
        }
        _ => Err(format!("path data: expected an arc flag at byte {i}")),
    }
}

/// Reads `[+-]digits[.digits]` and appends its shortest spelling into `out`.
/// Returns `(contains_dot, end_byte_offset)`.
#[inline]
fn read_number_into(data: &str, start: usize, out: &mut String) -> Result<(bool, usize), String> {
    let bytes = data.as_bytes();
    let mut i = start;
    let negative = match bytes.get(i) {
        Some(b'-') => {
            i += 1;
            true
        }
        Some(b'+') => {
            i += 1;
            false
        }
        _ => false,
    };
    let integer_start = i;
    while let Some(b'0'..=b'9') = bytes.get(i) {
        i += 1;
    }
    let integer = &data[integer_start..i];
    let mut fraction = "";
    if bytes.get(i) == Some(&b'.') {
        i += 1;
        let fraction_start = i;
        while let Some(b'0'..=b'9') = bytes.get(i) {
            i += 1;
        }
        fraction = &data[fraction_start..i];
    }
    if integer.is_empty() && fraction.is_empty() {
        return Err(format!("path data: expected a number at byte {start}"));
    }
    if let Some(b'e' | b'E') = bytes.get(i) {
        return Err(format!("path data: exponent at byte {i} (the site's paths have none)"));
    }
    let integer = integer.trim_start_matches('0');
    let fraction = fraction.trim_end_matches('0');
    if integer.is_empty() && fraction.is_empty() {
        out.push('0');
        return Ok((false, i));
    }
    if negative {
        out.push('-');
    }
    out.push_str(integer);
    let has_dot = !fraction.is_empty();
    if has_dot {
        out.push('.');
        out.push_str(fraction);
    }
    Ok((has_dot, i))
}

// ── Exact fixed-point geometric path optimizer (DP) ─────────────────────────

/// Exact decimal value: `mantissa * 10^(-scale)`, normalized so `scale == 0`
/// whenever `mantissa == 0`, or stripped of trailing decimal zeros.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Dec {
    mantissa: i64,
    scale: u8,
}

const POW10: [i64; 10] = [1, 10, 100, 1_000, 10_000, 100_000, 1_000_000, 10_000_000, 100_000_000, 1_000_000_000];

impl Dec {
    const ZERO: Self = Self { mantissa: 0, scale: 0 };

    fn parse(text: &str) -> Option<Self> {
        let (neg, rest) = match text.as_bytes().first() {
            Some(b'-') => (true, &text[1..]),
            Some(b'+') => (false, &text[1..]),
            _ => (false, text),
        };
        let (int_s, frac_s) = rest.split_once('.').unwrap_or((rest, ""));
        let frac_s = frac_s.trim_end_matches('0');
        let scale = u8::try_from(frac_s.len()).ok()?;
        if scale > 9 {
            return None;
        }
        let int_s = int_s.trim_start_matches('0');
        if int_s.is_empty() && frac_s.is_empty() {
            return Some(Self::ZERO);
        }
        let mut m: i64 = 0;
        for b in int_s.bytes().chain(frac_s.bytes()) {
            m = m.checked_mul(10)?.checked_add(i64::from(b - b'0'))?;
        }
        if neg {
            m = m.checked_neg()?;
        }
        Some(Self::norm(m, scale))
    }

    fn norm(mut mantissa: i64, mut scale: u8) -> Self {
        if mantissa == 0 {
            return Self::ZERO;
        }
        while scale > 0 && mantissa % 10 == 0 {
            mantissa /= 10;
            scale -= 1;
        }
        Self { mantissa, scale }
    }

    fn add(self, other: Self) -> Option<Self> {
        let s = self.scale.max(other.scale);
        let a = self.mantissa.checked_mul(POW10[(s - self.scale) as usize])?;
        let b = other.mantissa.checked_mul(POW10[(s - other.scale) as usize])?;
        Some(Self::norm(a.checked_add(b)?, s))
    }

    fn sub(self, other: Self) -> Option<Self> {
        let s = self.scale.max(other.scale);
        let a = self.mantissa.checked_mul(POW10[(s - self.scale) as usize])?;
        let b = other.mantissa.checked_mul(POW10[(s - other.scale) as usize])?;
        Some(Self::norm(a.checked_sub(b)?, s))
    }

    fn mul2(self) -> Option<Self> {
        Some(Self::norm(self.mantissa.checked_mul(2)?, self.scale))
    }

    fn format_into(self, out: &mut String) -> bool {
        if self.mantissa == 0 {
            out.push('0');
            return false;
        }
        let neg = self.mantissa < 0;
        let abs = self.mantissa.unsigned_abs();
        if neg {
            out.push('-');
        }
        if self.scale == 0 {
            let _ = write!(out, "{abs}");
            return false;
        }
        let p = POW10[self.scale as usize] as u64;
        let whole = abs / p;
        let frac = abs % p;
        if whole > 0 {
            let _ = write!(out, "{whole}");
        }
        out.push('.');
        let width = self.scale as usize;
        let _ = write!(out, "{frac:0width$}");
        true
    }
}

/// Canonical absolute segment decoded from a path.
#[derive(Clone, Copy, Debug)]
enum AbsSeg {
    Move { x: Dec, y: Dec, first: bool },
    Line { x: Dec, y: Dec },
    Cubic { x1: Dec, y1: Dec, x2: Dec, y2: Dec, x: Dec, y: Dec },
    Quad { x1: Dec, y1: Dec, x: Dec, y: Dec },
    Arc { rx: Dec, ry: Dec, rot: Dec, large: u8, sweep: u8, x: Dec, y: Dec },
    Close,
}

/// One candidate encoding of a segment (command letter + exact numeric args).
#[derive(Clone, Debug)]
struct Candidate {
    cmd: u8,
    continues_as: u8,
    args_str: String,
    first_starts_minus: bool,
    first_starts_dot: bool,
    last_had_dot: bool,
    has_args: bool,
}

impl Candidate {
    fn from_args(cmd: u8, args: &[Dec], arc_flags: Option<(u8, u8)>) -> Self {
        let continues_as = match cmd {
            b'M' => b'L',
            b'm' => b'l',
            b'Z' | b'z' => 0,
            other => other,
        };
        let mut s = String::with_capacity(24);
        let mut has_last = false;
        let mut last_had_dot = false;
        let mut first_starts_minus = false;
        let mut first_starts_dot = false;
        let mut buf = String::with_capacity(16);

        let mut push_item = |text: &str, had_dot: bool| {
            let starts_minus = text.as_bytes()[0] == b'-';
            let starts_dot = text.as_bytes()[0] == b'.';
            if !has_last {
                first_starts_minus = starts_minus;
                first_starts_dot = starts_dot;
            } else if !(starts_minus || (starts_dot && last_had_dot)) {
                s.push(' ');
            }
            s.push_str(text);
            has_last = true;
            last_had_dot = had_dot;
        };

        if let Some((large, sweep)) = arc_flags {
            // Arc: rx, ry, rot, large, sweep, x, y
            for &d in &args[..3] {
                buf.clear();
                let dot = d.format_into(&mut buf);
                push_item(&buf, dot);
            }
            push_item(if large == 1 { "1" } else { "0" }, false);
            push_item(if sweep == 1 { "1" } else { "0" }, false);
            for &d in &args[3..5] {
                buf.clear();
                let dot = d.format_into(&mut buf);
                push_item(&buf, dot);
            }
        } else {
            for &d in args {
                buf.clear();
                let dot = d.format_into(&mut buf);
                push_item(&buf, dot);
            }
        }
        Self {
            cmd,
            continues_as,
            args_str: s,
            first_starts_minus,
            first_starts_dot,
            last_had_dot,
            has_args: has_last,
        }
    }
}

/// Geometrically exact path minifier using scaled-integer DP.
/// Falls back to strict `minify` if any coordinate exceeds 9 decimal places or i64 range.
pub(crate) fn minify_geometric(data: &str) -> Result<String, String> {
    let strict = minify(data)?;
    let Some(opt) = try_geometric(data)? else {
        return Ok(strict);
    };
    Ok(if opt.len() <= strict.len() { opt } else { strict })
}

fn try_geometric(data: &str) -> Result<Option<String>, String> {
    let bytes = data.as_bytes();
    let mut i = skip_separators(bytes, 0, false);
    let mut implicit: Option<u8> = None;
    let mut num_buf = String::with_capacity(32);

    let mut cur_x = Dec::ZERO;
    let mut cur_y = Dec::ZERO;
    let mut start_x = Dec::ZERO;
    let mut start_y = Dec::ZERO;
    let mut prev_cubic: Option<(Dec, Dec)> = None;
    let mut prev_quad: Option<(Dec, Dec)> = None;
    let mut is_first = true;

    type SegEntry = (AbsSeg, Dec, Dec, Option<(Dec, Dec)>, Option<(Dec, Dec)>);
    let mut segs: Vec<SegEntry> = Vec::new();

    while i < bytes.len() {
        let command = match bytes[i] {
            b if arity(b).is_some() => {
                i += 1;
                b
            }
            _ => implicit.ok_or_else(|| format!("path data: number without a command at byte {i}"))?,
        };
        let continues_as = match command {
            b'M' => b'L',
            b'm' => b'l',
            other => other,
        };
        implicit = if command.eq_ignore_ascii_case(&b'z') { None } else { Some(continues_as) };
        let count = arity(command).expect("command letters have an arity");
        let mut vals = [Dec::ZERO; 7];
        let mut flags = (0u8, 0u8);
        for (argument, slot) in vals.iter_mut().enumerate().take(count) {
            i = skip_separators(bytes, i, argument > 0);
            let flag = command.eq_ignore_ascii_case(&b'a') && (argument == 3 || argument == 4);
            num_buf.clear();
            let (_, end) = if flag { read_flag_into(bytes, i, &mut num_buf)? } else { read_number_into(data, i, &mut num_buf)? };
            i = end;
            if flag {
                let v = u8::from(num_buf.as_bytes()[0] == b'1');
                if argument == 3 {
                    flags.0 = v;
                } else {
                    flags.1 = v;
                }
            } else {
                let Some(d) = Dec::parse(&num_buf) else { return Ok(None) };
                *slot = d;
            }
        }
        let next = skip_separators(bytes, i, true);
        if bytes[i..next].contains(&b',') && bytes.get(next).is_none_or(|&b| arity(b).is_some()) {
            return Err(format!("path data: stray comma at byte {i}"));
        }
        i = next;

        let rel = command.is_ascii_lowercase();
        let before_x = cur_x;
        let before_y = cur_y;
        let before_cubic = prev_cubic;
        let before_quad = prev_quad;

        let to_abs = |v: Dec, base: Dec| -> Option<Dec> { if rel { base.add(v) } else { Some(v) } };

        let seg = match command.to_ascii_lowercase() {
            b'm' => {
                // First `m` in a path is treated as absolute by SVG spec.
                let (x, y) = if rel && !is_first {
                    let (Some(x), Some(y)) = (cur_x.add(vals[0]), cur_y.add(vals[1])) else { return Ok(None) };
                    (x, y)
                } else {
                    (vals[0], vals[1])
                };
                cur_x = x;
                cur_y = y;
                start_x = x;
                start_y = y;
                prev_cubic = None;
                prev_quad = None;
                let s = AbsSeg::Move { x, y, first: is_first };
                is_first = false;
                s
            }
            b'l' => {
                let (Some(x), Some(y)) = (to_abs(vals[0], cur_x), to_abs(vals[1], cur_y)) else { return Ok(None) };
                cur_x = x;
                cur_y = y;
                prev_cubic = None;
                prev_quad = None;
                AbsSeg::Line { x, y }
            }
            b'h' => {
                let Some(x) = to_abs(vals[0], cur_x) else { return Ok(None) };
                cur_x = x;
                prev_cubic = None;
                prev_quad = None;
                AbsSeg::Line { x, y: cur_y }
            }
            b'v' => {
                let Some(y) = to_abs(vals[0], cur_y) else { return Ok(None) };
                cur_y = y;
                prev_cubic = None;
                prev_quad = None;
                AbsSeg::Line { x: cur_x, y }
            }
            b'c' => {
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                    to_abs(vals[0], cur_x),
                    to_abs(vals[1], cur_y),
                    to_abs(vals[2], cur_x),
                    to_abs(vals[3], cur_y),
                    to_abs(vals[4], cur_x),
                    to_abs(vals[5], cur_y),
                ) else {
                    return Ok(None);
                };
                cur_x = x;
                cur_y = y;
                prev_cubic = Some((x2, y2));
                prev_quad = None;
                AbsSeg::Cubic { x1, y1, x2, y2, x, y }
            }
            b's' => {
                let (x1, y1) = match prev_cubic {
                    Some((px, py)) => {
                        let (Some(rx), Some(ry)) = (cur_x.mul2().and_then(|v| v.sub(px)), cur_y.mul2().and_then(|v| v.sub(py))) else {
                            return Ok(None);
                        };
                        (rx, ry)
                    }
                    None => (cur_x, cur_y),
                };
                let (Some(x2), Some(y2), Some(x), Some(y)) =
                    (to_abs(vals[0], cur_x), to_abs(vals[1], cur_y), to_abs(vals[2], cur_x), to_abs(vals[3], cur_y))
                else {
                    return Ok(None);
                };
                cur_x = x;
                cur_y = y;
                prev_cubic = Some((x2, y2));
                prev_quad = None;
                AbsSeg::Cubic { x1, y1, x2, y2, x, y }
            }
            b'q' => {
                let (Some(x1), Some(y1), Some(x), Some(y)) =
                    (to_abs(vals[0], cur_x), to_abs(vals[1], cur_y), to_abs(vals[2], cur_x), to_abs(vals[3], cur_y))
                else {
                    return Ok(None);
                };
                cur_x = x;
                cur_y = y;
                prev_cubic = None;
                prev_quad = Some((x1, y1));
                AbsSeg::Quad { x1, y1, x, y }
            }
            b't' => {
                let (x1, y1) = match prev_quad {
                    Some((px, py)) => {
                        let (Some(rx), Some(ry)) = (cur_x.mul2().and_then(|v| v.sub(px)), cur_y.mul2().and_then(|v| v.sub(py))) else {
                            return Ok(None);
                        };
                        (rx, ry)
                    }
                    None => (cur_x, cur_y),
                };
                let (Some(x), Some(y)) = (to_abs(vals[0], cur_x), to_abs(vals[1], cur_y)) else { return Ok(None) };
                cur_x = x;
                cur_y = y;
                prev_cubic = None;
                prev_quad = Some((x1, y1));
                AbsSeg::Quad { x1, y1, x, y }
            }
            b'a' => {
                let (Some(x), Some(y)) = (to_abs(vals[5], cur_x), to_abs(vals[6], cur_y)) else { return Ok(None) };
                cur_x = x;
                cur_y = y;
                prev_cubic = None;
                prev_quad = None;
                AbsSeg::Arc { rx: vals[0], ry: vals[1], rot: vals[2], large: flags.0, sweep: flags.1, x, y }
            }
            b'z' => {
                cur_x = start_x;
                cur_y = start_y;
                prev_cubic = None;
                prev_quad = None;
                AbsSeg::Close
            }
            _ => unreachable!(),
        };
        segs.push((seg, before_x, before_y, before_cubic, before_quad));
    }

    if segs.is_empty() {
        return Ok(Some(String::new()));
    }

    // Build candidate encodings for each segment.
    let mut all_cands: Vec<Vec<Candidate>> = Vec::with_capacity(segs.len());
    for &(seg, bx, by, bcubic, bquad) in &segs {
        let mut cands = Vec::with_capacity(4);
        match seg {
            AbsSeg::Move { x, y, first } => {
                cands.push(Candidate::from_args(b'M', &[x, y], None));
                if !first {
                    let (Some(dx), Some(dy)) = (x.sub(bx), y.sub(by)) else { return Ok(None) };
                    cands.push(Candidate::from_args(b'm', &[dx, dy], None));
                }
            }
            AbsSeg::Line { x, y } => {
                let (Some(dx), Some(dy)) = (x.sub(bx), y.sub(by)) else { return Ok(None) };
                if y == by {
                    cands.push(Candidate::from_args(b'H', &[x], None));
                    cands.push(Candidate::from_args(b'h', &[dx], None));
                }
                if x == bx {
                    cands.push(Candidate::from_args(b'V', &[y], None));
                    cands.push(Candidate::from_args(b'v', &[dy], None));
                }
                cands.push(Candidate::from_args(b'L', &[x, y], None));
                cands.push(Candidate::from_args(b'l', &[dx, dy], None));
            }
            AbsSeg::Cubic { x1, y1, x2, y2, x, y } => {
                let (Some(dx1), Some(dy1), Some(dx2), Some(dy2), Some(dx), Some(dy)) =
                    (x1.sub(bx), y1.sub(by), x2.sub(bx), y2.sub(by), x.sub(bx), y.sub(by))
                else {
                    return Ok(None);
                };
                // Check if S/s smooth reflection matches (x1, y1) exactly.
                let ref_pt = match bcubic {
                    Some((px, py)) => bx.mul2().and_then(|v| v.sub(px)).zip(by.mul2().and_then(|v| v.sub(py))),
                    None => Some((bx, by)),
                };
                if ref_pt == Some((x1, y1)) {
                    cands.push(Candidate::from_args(b'S', &[x2, y2, x, y], None));
                    cands.push(Candidate::from_args(b's', &[dx2, dy2, dx, dy], None));
                }
                cands.push(Candidate::from_args(b'C', &[x1, y1, x2, y2, x, y], None));
                cands.push(Candidate::from_args(b'c', &[dx1, dy1, dx2, dy2, dx, dy], None));
            }
            AbsSeg::Quad { x1, y1, x, y } => {
                let (Some(dx1), Some(dy1), Some(dx), Some(dy)) = (x1.sub(bx), y1.sub(by), x.sub(bx), y.sub(by)) else {
                    return Ok(None);
                };
                let ref_pt = match bquad {
                    Some((px, py)) => bx.mul2().and_then(|v| v.sub(px)).zip(by.mul2().and_then(|v| v.sub(py))),
                    None => Some((bx, by)),
                };
                if ref_pt == Some((x1, y1)) {
                    cands.push(Candidate::from_args(b'T', &[x, y], None));
                    cands.push(Candidate::from_args(b't', &[dx, dy], None));
                }
                cands.push(Candidate::from_args(b'Q', &[x1, y1, x, y], None));
                cands.push(Candidate::from_args(b'q', &[dx1, dy1, dx, dy], None));
            }
            AbsSeg::Arc { rx, ry, rot, large, sweep, x, y } => {
                let (Some(dx), Some(dy)) = (x.sub(bx), y.sub(by)) else { return Ok(None) };
                cands.push(Candidate::from_args(b'A', &[rx, ry, rot, x, y], Some((large, sweep))));
                cands.push(Candidate::from_args(b'a', &[rx, ry, rot, dx, dy], Some((large, sweep))));
            }
            AbsSeg::Close => {
                cands.push(Candidate::from_args(b'Z', &[], None));
            }
        }
        all_cands.push(cands);
    }

    // Dynamic programming over candidate index at each segment to minimize exact byte length.
    // State at step k: choice index j in 0..all_cands[k].len().
    let n = all_cands.len();
    let mut dp: Vec<Vec<(usize, usize)>> = Vec::with_capacity(n); // (cost, prev_choice)
    let first_row: Vec<(usize, usize)> = all_cands[0].iter().map(|c| (1 + c.args_str.len(), 0)).collect();
    dp.push(first_row);

    for k in 1..n {
        let prev_cands = &all_cands[k - 1];
        let prev_dp = &dp[k - 1];
        let cur_cands = &all_cands[k];
        let mut row = Vec::with_capacity(cur_cands.len());
        for c in cur_cands {
            let mut best_cost = usize::MAX;
            let mut best_prev = 0usize;
            for (p_idx, p) in prev_cands.iter().enumerate() {
                let mut edge = c.args_str.len();
                if p.continues_as == c.cmd && c.has_args {
                    // Command letter omitted; check if space needed between p's last number and c's first.
                    let needs_sep = !(c.first_starts_minus || (c.first_starts_dot && p.last_had_dot));
                    if needs_sep {
                        edge += 1;
                    }
                } else {
                    // Explicit command letter (1 byte).
                    edge += 1;
                }
                let total = prev_dp[p_idx].0 + edge;
                if total < best_cost {
                    best_cost = total;
                    best_prev = p_idx;
                }
            }
            row.push((best_cost, best_prev));
        }
        dp.push(row);
    }

    // Backtrack optimal path.
    let mut chosen = vec![0usize; n];
    let mut best_last = 0usize;
    let mut best_cost = usize::MAX;
    for (j, &(cost, _)) in dp[n - 1].iter().enumerate() {
        if cost < best_cost {
            best_cost = cost;
            best_last = j;
        }
    }
    chosen[n - 1] = best_last;
    for k in (1..n).rev() {
        chosen[k - 1] = dp[k][chosen[k]].1;
    }

    // Emit chosen sequence.
    let mut out = String::with_capacity(best_cost);
    let mut prev_cont: u8 = 0;
    let mut prev_dot = false;
    for k in 0..n {
        let c = &all_cands[k][chosen[k]];
        if k > 0 && prev_cont == c.cmd && c.has_args {
            if !(c.first_starts_minus || (c.first_starts_dot && prev_dot)) {
                out.push(' ');
            }
        } else {
            out.push(c.cmd as char);
        }
        out.push_str(&c.args_str);
        prev_cont = c.continues_as;
        prev_dot = c.last_had_dot;
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::{minify, minify_geometric};

    #[test]
    fn numbers() {
        assert_eq!(minify("M0.50 -0.25L10.0 +3").unwrap(), "M.5-.25 10 3");
        assert_eq!(minify("M-0 0.0").unwrap(), "M0 0");
        assert_eq!(minify("M.5.5").unwrap(), "M.5.5");
        assert_eq!(minify("M1.5 .5").unwrap(), "M1.5.5");
        assert_eq!(minify("M1 .5").unwrap(), "M1 .5");
    }

    #[test]
    fn implicit_commands() {
        assert_eq!(minify("M 240 96 L 150 356 L 330 356 Z").unwrap(), "M240 96 150 356 330 356Z");
        assert_eq!(minify("m1 1 l2 2 l3 3").unwrap(), "m1 1 2 2 3 3");
        // A second moveto is not implicit after M.
        assert_eq!(minify("M1 1M2 2").unwrap(), "M1 1M2 2");
        // Upper and lower case are different commands.
        assert_eq!(minify("M1 1l2 2").unwrap(), "M1 1l2 2");
        assert_eq!(minify("M8.5 13.5q2 -2.4 4 0t4 0t4 0").unwrap(), "M8.5 13.5q2-2.4 4 0t4 0 4 0");
        assert_eq!(minify("M0 0ZM1 1z").unwrap(), "M0 0ZM1 1z");
    }

    #[test]
    fn arcs() {
        assert_eq!(minify("M6 9a2 2 0 0 1 2 2v9").unwrap(), "M6 9a2 2 0 0 1 2 2v9");
        assert_eq!(minify("M0 0a1,1 0 011,1").unwrap(), "M0 0a1 1 0 0 1 1 1");
    }

    #[test]
    fn refuses() {
        assert!(minify("M1e3 0").unwrap_err().contains("exponent"));
        assert!(minify("M1 1Z 2 2").unwrap_err().contains("without a command"));
        assert!(minify("M1 1,L2 2").unwrap_err().contains("stray comma"));
        assert_eq!(minify("M1 1,2 2").unwrap(), "M1 1 2 2");
        assert!(minify("1 1").unwrap_err().contains("without a command"));
        assert!(minify("M1").unwrap_err().contains("expected a number"));
        assert!(minify("M0 0a1 1 0 2 1 1 1").unwrap_err().contains("arc flag"));
    }

    #[test]
    fn geometric_dp_exact() {
        // Horizontal and vertical collapse + relative savings
        assert_eq!(minify_geometric("M16 9L16 25").unwrap(), "M16 9V25");
        assert_eq!(minify_geometric("M16 9L26 9").unwrap(), "M16 9H26");
        // Smooth cubic s (relative) when reflected control point matches exactly:
        // Start (0,0), C(1,2, 3,4, 5,6) -> reflected ctrl = (7,8); relative (9-5,10-6,11-5,12-6) = (4,4,6,6)
        assert_eq!(minify_geometric("M0 0C1 2 3 4 5 6C7 8 9 10 11 12").unwrap(), "M0 0C1 2 3 4 5 6s4 4 6 6");
        // Exact decimal relative subtraction: 18.4 - 15.3 = 3.1 (zero float drift!)
        assert_eq!(minify_geometric("M100 100L101.5 102.5").unwrap(), "M100 100l1.5 2.5");
    }
}
