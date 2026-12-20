//! Stable spellings for the site's CSS dialect. Work on tokens so that
//! embedded SVG, strings and comments cannot be rewritten as declarations.
use crate::fold::{Printed, words};
use crate::parser::{Declaration, Kind, tokenizer::tokenize};
use crate::value::{hex, join, parse_hex, piece};

pub fn custom(d: &Declaration, out: &mut String) {
    let typed = crate::value::is_typed(&d.value);
    let pieces: Vec<_> = d
        .value
        .iter()
        .map(|t| {
            let mut p = piece(t);
            match t.kind {
                Kind::Hash if d.name.starts_with("--grad-") => {
                    if let Some(c) = parse_hex(t.text) {
                        p.text = hex(c).into();
                    }
                }
                Kind::Percentage
                    if !typed
                        && t.text.parse::<f32>().is_ok_and(|n| (n / 100.) * 100. == n)
                        && t.text.contains('.')
                        && !p.text.contains('.') =>
                {
                    p.text = p.text.replace('%', ".0%").into();
                }
                Kind::Dimension if t.unit == "ms" && d.name.starts_with("--xp-transition-") => {
                    if let Ok(ms) = t.text.parse::<u16>()
                        && ms >= 100
                    {
                        p.text =
                            format!("{}s", crate::value::number(&format!("{}.{:03}", ms / 1000, ms % 1000))).into();
                    }
                }
                _ => {}
            }
            p
        })
        .collect();
    join(&pieces, out, |p| typed && p.is_delim('/'));
}

fn borders(block: &mut Vec<Printed>) {
    let mut i = 0;
    while i + 1 < block.len() {
        let a = &block[i];
        let b = &block[i + 1];
        if a.name == "border" && a.typed && b.typed && a.important == b.important {
            if b.name == "border-color" && a.value.ends_with(" solid") {
                let colors = words(&b.value);
                if let [top, right, bottom, left] = colors.as_slice()
                    && top == left
                    && right == bottom
                    && right.starts_with("oklch(")
                {
                    let value = format!("{} {}", a.value, right);
                    block[i].value = value;
                }
            } else if b.name == "border-right-color"
                && b.value == "#0000"
                && block.get(i + 2).is_some_and(|c| {
                    c.name == "border-bottom-color" && c.value == b.value && c.important == a.important
                })
            {
                let parts = words(&a.value);
                if let [width, "solid", color] = parts.as_slice()
                    && color.starts_with("oklch(")
                {
                    let value = format!("{width} solid #0000");
                    let colors = format!("{color} #0000 #0000 {color}");
                    block[i].value = value;
                    block[i + 1].name = "border-color";
                    block[i + 1].value = colors;
                    block.remove(i + 2);
                }
            }
        }
        i += 1;
    }
}

pub fn layout(block: &mut Vec<Printed>) {
    borders(block);
    for d in block.iter_mut() {
        if d.name.starts_with("--") {
            continue;
        }
        let v = &mut d.value;
        match (d.name, v.as_str()) {
            ("stroke-width", "1") => *v = "1px".into(),
            ("background-position", "center") => *v = "50%".into(),
            ("color-scheme", "only light") => *v = "light only".into(),
            ("filter", s) if s.starts_with("drop-shadow(") && s.ends_with(')') => {
                let args = words(&s[12..s.len() - 1]);
                if let [x, y, "0", color] = args.as_slice()
                    && color.starts_with('#')
                {
                    *v = format!("drop-shadow({x} {y} {color})");
                }
            }
            ("background", s) if s.ends_with(" center center/cover no-repeat") => {
                v.truncate(s.len() - " center center/cover no-repeat".len());
                v.push_str(" 50%/cover no-repeat");
                continue;
            }
            (name, s) if name.starts_with("border") && s.ends_with(" CanvasText") => {
                v.replace_range(s.len() - "CanvasText".len().., "canvastext")
            }
            _ => {}
        }
        if !v.contains(") ") && !v.contains("% ") && !v.contains("*var(") {
            continue;
        }
        let Ok(tokens) = tokenize(v) else { continue };
        let mut text = String::with_capacity(v.len());
        for (i, t) in tokens.iter().enumerate() {
            if t.kind == Kind::Whitespace
                && i > 0
                && i + 1 < tokens.len()
                && matches!(tokens[i - 1].kind, Kind::RightParen | Kind::Percentage)
                && matches!(
                    tokens[i + 1].kind,
                    Kind::Function | Kind::Number | Kind::Dimension | Kind::Percentage | Kind::Ident | Kind::Hash
                )
                && !tokens[i + 1].text.starts_with('-')
            {
                continue;
            }
            if t.is_delim('*')
                && tokens
                    .get(i + 1)
                    .is_some_and(|n| n.kind == Kind::Function && n.text == "var")
            {
                text.push_str(" * ");
            } else {
                text.push_str(&v[t.start as usize..t.end as usize]);
            }
        }
        *v = text;
    }
}
