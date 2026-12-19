//! SVG path data with the fewest characters, drawing the same shape.
//!
//! Each segment is read into absolute coordinates and written in its shortest
//! spelling: absolute or relative, H or V where one coordinate stays, S or T
//! where the control point is the reflected one. The arithmetic is exact
//! decimal, never floating point, so every coordinate keeps its value: `0.50`
//! becomes `.5`, `-0` becomes `0`. A command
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
    let segments = parse(data)?;
    Ok(shorten(&segments).unwrap_or_else(|| as_written(&segments)))
}

/// One segment as written, with the implicit command spelled out and each
/// number already respelled: `(b'l', ["2", "-.5"])`.
type Segment = (u8, Vec<String>);

fn parse(data: &str) -> Result<Vec<Segment>, String> {
    let bytes = data.as_bytes();
    let mut segments = Vec::new();
    let mut i = skip_separators(bytes, 0, false);
    // The command a bare number group continues as: `L` after `M`, the
    // command itself otherwise, nothing after `Z` or at the start.
    let mut implicit: Option<u8> = None;
    while i < bytes.len() {
        let command = match bytes[i] {
            b if arity(b).is_some() => {
                i += 1;
                b
            }
            _ => implicit.ok_or_else(|| format!("path data: number without a command at byte {i}"))?,
        };
        implicit = match command {
            b'M' => Some(b'L'),
            b'm' => Some(b'l'),
            b'Z' | b'z' => None,
            other => Some(other),
        };
        let count = arity(command).expect("command letters have an arity");
        let mut numbers = Vec::with_capacity(count);
        for argument in 0..count {
            i = skip_separators(bytes, i, argument > 0);
            let flag = command.eq_ignore_ascii_case(&b'a') && (argument == 3 || argument == 4);
            let (number, end) = if flag { read_flag(bytes, i)? } else { read_number(data, i)? };
            i = end;
            numbers.push(number);
        }
        // A comma may separate two segments, but never come before a letter or the end.
        let next = skip_separators(bytes, i, true);
        if bytes[i..next].contains(&b',') && bytes.get(next).is_none_or(|&b| arity(b).is_some()) {
            return Err(format!("path data: stray comma at byte {i}"));
        }
        i = next;
        segments.push((command, numbers));
    }
    Ok(segments)
}

/// Writes segments with the fewest letters and separators the grammar allows.
#[derive(Default)]
struct Writer {
    out: String,
    // The command a bare number group would continue as, as in `parse`.
    implicit: Option<u8>,
    // The last number written, if the last thing written was a number.
    last_number: Option<String>,
}

impl Writer {
    fn needs_letter(&self, command: u8) -> bool {
        Some(command) != self.implicit || command.eq_ignore_ascii_case(&b'z')
    }

    fn needs_separator(previous: Option<&str>, number: &str) -> bool {
        match previous {
            None => false,
            Some(previous) => !(number.starts_with('-') || (number.starts_with('.') && previous.contains('.'))),
        }
    }

    /// The characters `write` would add, without writing them.
    fn cost(&self, command: u8, numbers: &[String]) -> usize {
        let letter = self.needs_letter(command);
        let mut previous = if letter { None } else { self.last_number.as_deref() };
        let mut cost = usize::from(letter);
        for number in numbers {
            cost += usize::from(Self::needs_separator(previous, number)) + number.len();
            previous = Some(number);
        }
        cost
    }

    fn write(&mut self, command: u8, numbers: &[String]) {
        if self.needs_letter(command) {
            self.out.push(command as char);
            self.last_number = None;
        }
        self.implicit = match command {
            b'M' => Some(b'L'),
            b'm' => Some(b'l'),
            b'Z' | b'z' => None,
            other => Some(other),
        };
        for number in numbers {
            if Self::needs_separator(self.last_number.as_deref(), number) {
                self.out.push(' ');
            }
            self.out.push_str(number);
            self.last_number = Some(number.clone());
        }
    }
}

fn as_written(segments: &[Segment]) -> String {
    let mut writer = Writer::default();
    for (command, numbers) in segments {
        writer.write(*command, numbers);
    }
    writer.out
}

/// An exact decimal, `digits` times ten to the minus `scale`. Path numbers
/// never pass through floating point, so a coordinate made relative and back
/// lands on the digits it started with.
#[derive(Clone, Copy)]
struct Decimal {
    digits: i128,
    scale: u32,
}

/// Pen positions and control points have more digits than a path ever
/// writes long before i128 runs out; past this, `shorten` gives up and the
/// path keeps its own spelling.
const SCALE_MAX: u32 = 18;

impl Decimal {
    const ZERO: Decimal = Decimal { digits: 0, scale: 0 };

    fn parse(text: &str) -> Option<Decimal> {
        let (negative, body) = match text.strip_prefix('-') {
            Some(body) => (true, body),
            None => (false, text),
        };
        let (integer, fraction) = body.split_once('.').unwrap_or((body, ""));
        let scale = u32::try_from(fraction.len()).ok().filter(|&s| s <= SCALE_MAX)?;
        let mut digits: i128 = 0;
        for b in integer.bytes().chain(fraction.bytes()) {
            assert!(b.is_ascii_digit(), "read_number respells to digits only");
            digits = digits.checked_mul(10)?.checked_add(i128::from(b - b'0'))?;
        }
        Some(Decimal { digits: if negative { -digits } else { digits }, scale })
    }

    fn aligned(self, other: Decimal) -> Option<(i128, i128, u32)> {
        let scale = self.scale.max(other.scale);
        let a = self.digits.checked_mul(10i128.checked_pow(scale - self.scale)?)?;
        let b = other.digits.checked_mul(10i128.checked_pow(scale - other.scale)?)?;
        Some((a, b, scale))
    }

    fn add(self, other: Decimal) -> Option<Decimal> {
        let (a, b, scale) = self.aligned(other)?;
        Some(Decimal { digits: a.checked_add(b)?, scale })
    }

    fn sub(self, other: Decimal) -> Option<Decimal> {
        let (a, b, scale) = self.aligned(other)?;
        Some(Decimal { digits: a.checked_sub(b)?, scale })
    }

    /// `self` mirrored through `center`: the control point S and T imply.
    fn mirror(self, center: Decimal) -> Option<Decimal> {
        center.add(center)?.sub(self)
    }

    fn equals(self, other: Decimal) -> Option<bool> {
        Some(self.sub(other)?.digits == 0)
    }

    /// The shortest spelling: no trailing zeros, no leading `0.`, no `-0`.
    fn spell(self) -> String {
        let Decimal { mut digits, mut scale } = self;
        while scale > 0 && digits % 10 == 0 {
            digits /= 10;
            scale -= 1;
        }
        let text = digits.unsigned_abs().to_string();
        let sign = if digits < 0 { "-" } else { "" };
        if scale == 0 {
            return format!("{sign}{text}");
        }
        let scale = scale as usize;
        let text = format!("{text:0>scale$}");
        let (integer, fraction) = text.split_at(text.len() - scale);
        format!("{sign}{integer}.{fraction}")
    }
}

type Point = (Decimal, Decimal);

/// What a segment draws, in absolute coordinates, so it can be spelled any
/// way the grammar allows.
enum Shape {
    Move(Point),
    Line(Point),
    Cubic(Point, Point, Point),
    Quadratic(Point, Point),
    // Radii and rotation, the 2 flags, and the end point.
    Arc([String; 5], Point),
    Close,
}

/// The pen and the control points the next S or T reflects.
struct Pen {
    at: Point,
    start: Point,
    cubic: Option<Point>,
    quadratic: Option<Point>,
}

impl Pen {
    fn new() -> Pen {
        Pen { at: (Decimal::ZERO, Decimal::ZERO), start: (Decimal::ZERO, Decimal::ZERO), cubic: None, quadratic: None }
    }

    fn reflected(&self, control: Option<Point>) -> Option<Point> {
        match control {
            Some((x, y)) => Some((x.mirror(self.at.0)?, y.mirror(self.at.1)?)),
            None => Some(self.at),
        }
    }

    fn relative(&self, (x, y): Point) -> Option<[String; 2]> {
        Some([x.sub(self.at.0)?.spell(), y.sub(self.at.1)?.spell()])
    }

    fn advance(&mut self, shape: &Shape) {
        (self.cubic, self.quadratic) = (None, None);
        match shape {
            Shape::Move(point) => (self.at, self.start) = (*point, *point),
            Shape::Line(point) | Shape::Arc(_, point) => self.at = *point,
            Shape::Cubic(_, second, point) => (self.cubic, self.at) = (Some(*second), *point),
            Shape::Quadratic(control, point) => (self.quadratic, self.at) = (Some(*control), *point),
            Shape::Close => self.at = self.start,
        }
    }
}

fn absolute(segments: &[Segment]) -> Option<Vec<(u8, Shape)>> {
    let mut pen = Pen::new();
    let mut shapes = Vec::with_capacity(segments.len());
    for (command, numbers) in segments {
        let n = numbers.iter().map(|text| Decimal::parse(text)).collect::<Option<Vec<_>>>();
        let relative = command.is_ascii_lowercase();
        let (x0, y0) = if relative { pen.at } else { (Decimal::ZERO, Decimal::ZERO) };
        let point = |x: Decimal, y: Decimal| Some((x0.add(x)?, y0.add(y)?));
        let shape = match command.to_ascii_lowercase() {
            b'z' => Shape::Close,
            b'm' => {
                let n = n?;
                Shape::Move(point(n[0], n[1])?)
            }
            b'l' => {
                let n = n?;
                Shape::Line(point(n[0], n[1])?)
            }
            b'h' => Shape::Line((x0.add(n?[0])?, pen.at.1)),
            b'v' => Shape::Line((pen.at.0, y0.add(n?[0])?)),
            b'c' => {
                let n = n?;
                Shape::Cubic(point(n[0], n[1])?, point(n[2], n[3])?, point(n[4], n[5])?)
            }
            b's' => {
                let n = n?;
                Shape::Cubic(pen.reflected(pen.cubic)?, point(n[0], n[1])?, point(n[2], n[3])?)
            }
            b'q' => {
                let n = n?;
                Shape::Quadratic(point(n[0], n[1])?, point(n[2], n[3])?)
            }
            b't' => {
                let n = n?;
                Shape::Quadratic(pen.reflected(pen.quadratic)?, point(n[0], n[1])?)
            }
            b'a' => {
                let end = point(Decimal::parse(&numbers[5])?, Decimal::parse(&numbers[6])?)?;
                let head = [0, 1, 2, 3, 4].map(|k| numbers[k].clone());
                Shape::Arc(head, end)
            }
            _ => unreachable!("parse accepts only command letters with an arity"),
        };
        pen.advance(&shape);
        shapes.push((*command, shape));
    }
    Some(shapes)
}

/// Every spelling of `shape` from `pen`, as (command, numbers).
fn spellings(pen: &Pen, shape: &Shape) -> Option<Vec<Segment>> {
    let abs = |(x, y): Point| [x.spell(), y.spell()];
    let mut out: Vec<Segment> = Vec::with_capacity(6);
    let mut both = |upper: u8, absolute: Vec<String>, relative: Vec<String>| {
        out.push((upper, absolute));
        out.push((upper.to_ascii_lowercase(), relative));
    };
    match shape {
        Shape::Close => return Some(vec![(b'Z', Vec::new()), (b'z', Vec::new())]),
        Shape::Move(p) => both(b'M', abs(*p).to_vec(), pen.relative(*p)?.to_vec()),
        Shape::Line(p) => {
            both(b'L', abs(*p).to_vec(), pen.relative(*p)?.to_vec());
            let [dx, dy] = pen.relative(*p)?;
            let [x, y] = abs(*p);
            if p.1.equals(pen.at.1)? {
                both(b'H', vec![x.clone()], vec![dx.clone()]);
            }
            if p.0.equals(pen.at.0)? {
                both(b'V', vec![y], vec![dy]);
            }
        }
        Shape::Cubic(first, second, p) => {
            let tail_abs = [abs(*second), abs(*p)].concat();
            let tail_rel = [pen.relative(*second)?, pen.relative(*p)?].concat();
            both(b'C', [abs(*first).to_vec(), tail_abs.clone()].concat(), [pen.relative(*first)?.to_vec(), tail_rel.clone()].concat());
            let (rx, ry) = pen.reflected(pen.cubic)?;
            if first.0.equals(rx)? && first.1.equals(ry)? {
                both(b'S', tail_abs, tail_rel);
            }
        }
        Shape::Quadratic(control, p) => {
            both(b'Q', [abs(*control), abs(*p)].concat(), [pen.relative(*control)?, pen.relative(*p)?].concat());
            let (rx, ry) = pen.reflected(pen.quadratic)?;
            if control.0.equals(rx)? && control.1.equals(ry)? {
                both(b'T', abs(*p).to_vec(), pen.relative(*p)?.to_vec());
            }
        }
        Shape::Arc(head, p) => both(b'A', [head.to_vec(), abs(*p).to_vec()].concat(), [head.to_vec(), pen.relative(*p)?.to_vec()].concat()),
    }
    Some(out)
}

/// The shortest spelling of each segment in turn. Ties keep the command as
/// written. None when a coordinate outgrows `Decimal`.
fn shorten(segments: &[Segment]) -> Option<String> {
    let mut writer = Writer::default();
    let mut pen = Pen::new();
    for (written, shape) in absolute(segments)? {
        let options = spellings(&pen, &shape)?;
        let best = options
            .iter()
            .min_by_key(|(command, numbers)| (writer.cost(*command, numbers), *command != written))
            .expect("every shape has a spelling");
        writer.write(best.0, &best.1);
        pen.advance(&shape);
    }
    Some(writer.out)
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
        assert_eq!(minify("M 240 96 L 150 356 L 330 356 Z").unwrap(), "M240 96 150 356H330Z");
        assert_eq!(minify("m1 1 l2 2 l3 3").unwrap(), "m1 1 2 2 3 3");
        // A second moveto is not implicit after M.
        assert_eq!(minify("M1 1M2 2").unwrap(), "M1 1M2 2");
        // Upper and lower case are different commands.
        assert_eq!(minify("M1 1l2 2").unwrap(), "M1 1l2 2");
        assert_eq!(minify("M8.5 13.5q2 -2.4 4 0t4 0t4 0").unwrap(), "M8.5 13.5q2-2.4 4 0t4 0 4 0");
        assert_eq!(minify("M0 0ZM1 1z").unwrap(), "M0 0ZM1 1z");
    }

    #[test]
    fn shortest_spelling() {
        // The section icons' frame: relative where shorter, as written on a tie.
        assert_eq!(minify("M3 9Q3 3 9 3H23Q29 3 29 9").unwrap(), "M3 9Q3 3 9 3H23q6 0 6 6");
        // H and V where one coordinate stays, either case.
        assert_eq!(minify("M10 10L20 10L20 25").unwrap(), "M10 10H20V25");
        // S and T where the control is the reflected one, and only then.
        assert_eq!(minify("M0 0C1 1 2 1 3 0C4 -1 5 -1 6 0").unwrap(), "M0 0C1 1 2 1 3 0S5-1 6 0");
        assert_eq!(minify("M0 0C1 1 2 1 3 0C4 -2 5 -1 6 0").unwrap(), "M0 0C1 1 2 1 3 0 4-2 5-1 6 0");
        assert_eq!(minify("M0 0Q1 1 2 0Q3 -1 4 0").unwrap(), "M0 0Q1 1 2 0T4 0");
        // Exact decimal sums: .1 then .2 more is .3, never .30000000000000004.
        assert_eq!(minify("M.1 .1L.3 .3").unwrap(), "M.1.1.3.3");
        assert_eq!(minify("M.1 .1l.2 .2L.3 .3").unwrap(), "M.1.1.3.3h0");
        // A zero-length segment and a closing L stay as they draw.
        assert_eq!(minify("M0 0L0 0L1 1").unwrap(), "M0 0H0L1 1");
        assert_eq!(minify("M5 5L9 5L5 5").unwrap(), "M5 5H9 5");
    }

    #[test]
    fn keeps_spelling_past_decimal_range() {
        // 19 fraction digits is past SCALE_MAX, so the path keeps its own spelling.
        let long = "M0 0L.1234567890123456789 1L2 2";
        assert_eq!(minify(long).unwrap(), "M0 0 .1234567890123456789 1 2 2");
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
