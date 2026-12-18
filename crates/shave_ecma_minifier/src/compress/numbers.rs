//! The shortest spelling of a number literal: `0.50` to `.5`, `1000000` to
//! `1e6`, `0xff` to `255`. It moves digits and the decimal point in the text
//! and never goes through a double, so the value can't change.

use super::*;

/// 2^53. Up to it every integer is exact in a double, so its decimal spelling
/// is plainly the same number; a hex or binary literal above it is left alone.
const EXACT_MAX: u128 = 1 << 53;

/// Beyond this many zeros a plain spelling is never the shorter one.
const ZEROS_MAX: i64 = 400;

impl Compressor<'_> {
    pub(super) fn numbers(&mut self) {
        for index in 0..self.ast.exprs.len() {
            if let Expr::Num(span) = self.ast.exprs[index]
                && let Some(short) = shortest(span.text(self.text))
            {
                let span = self.synth(&short);
                self.ast.exprs[index] = Expr::Num(span);
            }
        }
    }
}

/// A shorter spelling of the literal `text`, if it has one.
pub(super) fn shortest(text: &str) -> Option<String> {
    let digits: String = text.chars().filter(|&c| c != '_').collect();
    let bytes = digits.as_bytes();
    let spelled = match bytes {
        [b'0', kind, ..] if kind.is_ascii_alphabetic() => {
            let radix = match kind {
                b'x' | b'X' => 16,
                b'o' | b'O' => 8,
                b'b' | b'B' => 2,
                _ => return None,
            };
            let value = u128::from_str_radix(&digits[2..], radix).ok()?;
            if value > EXACT_MAX {
                return None;
            }
            decimal(&value.to_string(), "", 0)?
        }
        // `017` is octal in sloppy scripts and `019` decimal: left alone.
        [b'0', next, ..] if next.is_ascii_digit() => return None,
        _ => {
            let (mantissa, exponent) = match digits.find(['e', 'E']) {
                Some(at) => (&digits[..at], digits[at + 1..].parse::<i64>().ok()?),
                None => (digits.as_str(), 0),
            };
            let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
            decimal(whole, fraction, exponent)?
        }
    };
    (spelled.len() < text.len()).then_some(spelled)
}

/// The shortest of the plain and exponent spellings of `whole.fraction` times
/// 10^`exponent`.
fn decimal(whole: &str, fraction: &str, exponent: i64) -> Option<String> {
    let all = format!("{whole}{fraction}");
    if !all.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // The value is 0.`significant` times 10^`point`.
    let lead = all.bytes().take_while(|&b| b == b'0').count();
    let significant = all[lead..].trim_end_matches('0');
    if significant.is_empty() {
        return Some("0".to_owned());
    }
    let point = whole.len() as i64 + exponent - lead as i64;
    let length = significant.len() as i64;
    let plain = if point >= length {
        (point - length <= ZEROS_MAX).then(|| format!("{significant}{}", "0".repeat((point - length) as usize)))
    } else if point > 0 {
        let (head, tail) = significant.split_at(point as usize);
        Some(format!("{head}.{tail}"))
    } else {
        (-point <= ZEROS_MAX).then(|| format!(".{}{significant}", "0".repeat((-point) as usize)))
    };
    let scaled = point - length;
    let scientific = (scaled != 0).then(|| format!("{significant}e{scaled}"));
    match (plain, scientific) {
        (Some(p), Some(s)) if s.len() < p.len() => Some(s),
        (Some(p), _) => Some(p),
        (None, s) => s,
    }
}

#[cfg(test)]
mod tests {
    use super::shortest;

    #[test]
    fn spellings() {
        let cases = [
            ("0.5", Some(".5")),
            ("0.50", Some(".5")),
            ("2.360", Some("2.36")),
            ("5.", Some("5")),
            ("5.0", Some("5")),
            ("1000", Some("1e3")),
            ("100", None),
            ("1000000", Some("1e6")),
            ("1500000", Some("15e5")),
            ("0.001", Some(".001")),
            ("0.0001", Some("1e-4")),
            ("0.00015", Some("15e-5")),
            ("1e3", None),
            ("1E3", None),
            ("10e2", Some("1e3")),
            ("1.5e3", Some("1500")),
            ("1.5e-3", Some(".0015")),
            ("1e+21", Some("1e21")),
            ("0xff", Some("255")),
            ("0xFFFF", Some("65535")),
            ("0b101", Some("5")),
            ("0o17", Some("15")),
            ("0x20000000000001", None),
            ("1_000_000", Some("1e6")),
            ("017", None),
            ("019", None),
            ("0", None),
            ("0.0", Some("0")),
            ("00", None),
            (".5", None),
            ("123", None),
        ];
        for (text, want) in cases {
            assert_eq!(shortest(text).as_deref(), want, "{text}");
        }
    }
}
