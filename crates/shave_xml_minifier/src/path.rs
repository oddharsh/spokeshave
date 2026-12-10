//! SVG path data with the fewest characters and the same numbers.
//!
//! Numbers are respelled as text, never through floating point, so each keeps
//! its exact decimal value: `0.50` becomes `.5`, `-0` becomes `0`. A command
//! letter is dropped where the grammar repeats it implicitly (after `M`, pairs
//! continue as `L`). A separator is dropped before a `-`, and before a `.` when
//! the previous number already has one. Arc flags print as separated `0`/`1`,
//! since some renderers misread packed flags.

/// The numbers each command takes, per segment.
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

pub(crate) fn minify(data: &str) -> Result<String, String> {
    let bytes = data.as_bytes();
    let mut out = String::with_capacity(data.len());
    let mut i = skip_separators(bytes, 0, false);
    // The command a bare number group continues as: `L` after `M`, the
    // command itself otherwise, nothing after `Z` or at the start.
    let mut implicit: Option<u8> = None;
    // The last number written, if the last thing written was a number.
    let mut last_number: Option<String> = None;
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
            last_number = None;
        }
        implicit = if command.eq_ignore_ascii_case(&b'z') { None } else { Some(continues_as) };
        let count = arity(command).expect("command letters have an arity");
        for argument in 0..count {
            i = skip_separators(bytes, i, argument > 0);
            let flag = command.eq_ignore_ascii_case(&b'a') && (argument == 3 || argument == 4);
            let (number, end) = if flag { read_flag(bytes, i)? } else { read_number(data, i)? };
            i = end;
            let needs_separator = match &last_number {
                None => false,
                Some(previous) => !(number.starts_with('-') || (number.starts_with('.') && previous.contains('.'))),
            };
            if needs_separator {
                out.push(' ');
            }
            out.push_str(&number);
            last_number = Some(number);
        }
        // A comma may separate two segments, but never come before a letter or the end.
        let next = skip_separators(bytes, i, true);
        if bytes[i..next].contains(&b',') && bytes.get(next).is_none_or(|&b| arity(b).is_some()) {
            return Err(format!("path data: stray comma at byte {i}"));
        }
        i = next;
    }
    Ok(out)
}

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

fn read_flag(bytes: &[u8], i: usize) -> Result<(String, usize), String> {
    match bytes.get(i) {
        Some(&b @ (b'0' | b'1')) => Ok(((b as char).to_string(), i + 1)),
        _ => Err(format!("path data: expected an arc flag at byte {i}")),
    }
}

/// Reads `[+-]digits[.digits]` and returns its shortest spelling. Exponents
/// are refused: the site's paths have none, and respelling one would need care
/// this crate has no test for.
fn read_number(data: &str, start: usize) -> Result<(String, usize), String> {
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
        return Ok(("0".into(), i));
    }
    let mut number = String::with_capacity(integer.len() + fraction.len() + 2);
    if negative {
        number.push('-');
    }
    number.push_str(integer);
    if !fraction.is_empty() {
        number.push('.');
        number.push_str(fraction);
    }
    Ok((number, i))
}

#[cfg(test)]
mod tests {
    use super::minify;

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
}
