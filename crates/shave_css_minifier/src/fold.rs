//! Fold longhands in one declaration block into their shorthand.
//!
//! Inside one block, declarations of different longhands never interact, so
//! a family of longhands can collapse into one shorthand at any position,
//! provided nothing else in the block touches that family (a logical
//! property, another shorthand), every member has the same `!important`, and
//! every value is typed (no var(), which only resolves at computed time).

pub(crate) struct Printed<'a> {
    pub name: &'a str,
    pub value: String,
    pub important: bool,
    pub typed: bool,
}

/// Split a printed value on its top-level spaces.
pub(crate) fn words(value: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    for (i, b) in value.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth -= 1,
            b' ' if depth == 0 => {
                out.push(&value[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&value[start..]);
    out
}

/// The 1-4 value box shorthand for top, right, bottom, left.
fn sides(box_: [&str; 4]) -> String {
    let [t, r, b, l] = box_;
    let used = if l != r {
        4
    } else if b != t {
        3
    } else if r != t {
        2
    } else {
        1
    };
    box_[..used].join(" ")
}

/// Expand a box shorthand's 1-4 words to top, right, bottom, left.
fn expand(value: &str) -> Option<[String; 4]> {
    let w = words(value);
    let [t, r, b, l] = match w[..] {
        [a] => [a, a, a, a],
        [a, b] => [a, b, a, b],
        [a, b, c] => [a, b, c, b],
        [a, b, c, d] => [a, b, c, d],
        _ => return None,
    };
    Some([t.to_owned(), r.to_owned(), b.to_owned(), l.to_owned()])
}

struct Family {
    shorthand: &'static str,
    /// top, right, bottom, left
    longhands: [&'static str; 4],
    /// Does a declaration of this name set any member's longhands?
    touches: fn(&str) -> bool,
}

const BOXES: &[Family] = &[
    Family {
        shorthand: "margin",
        longhands: ["margin-top", "margin-right", "margin-bottom", "margin-left"],
        touches: |n| n.starts_with("margin"),
    },
    Family {
        shorthand: "padding",
        longhands: [
            "padding-top",
            "padding-right",
            "padding-bottom",
            "padding-left",
        ],
        touches: |n| n.starts_with("padding"),
    },
    Family {
        shorthand: "inset",
        longhands: ["top", "right", "bottom", "left"],
        touches: |n| matches!(n, "top" | "right" | "bottom" | "left") || n.starts_with("inset"),
    },
    Family {
        shorthand: "border-color",
        longhands: [
            "border-top-color",
            "border-right-color",
            "border-bottom-color",
            "border-left-color",
        ],
        touches: |n| {
            n.starts_with("border")
                && !n.contains("radius")
                && !n.contains("image")
                && !n.ends_with("-width")
                && !n.ends_with("-style")
        },
    },
];

/// Indices of the declarations that touch a family, if folding them is safe:
/// all in `members`, one importance, all typed.
fn members(
    block: &[Printed],
    touches: impl Fn(&str) -> bool,
    allowed: &[&str],
) -> Option<Vec<usize>> {
    let found: Vec<usize> = (0..block.len())
        .filter(|&i| touches(block[i].name))
        .collect();
    let first = block[*found.first()?].important;
    let ok = found.iter().all(|&i| {
        allowed.contains(&block[i].name) && block[i].typed && block[i].important == first
    });
    ok.then_some(found)
}

/// Replace the declarations at `found` with one, at the last one's place.
fn replace(block: &mut Vec<Printed>, found: &[usize], name: &'static str, value: String) {
    let at = found[found.len() - 1];
    let important = block[at].important;
    block[at] = Printed {
        name,
        value,
        important,
        typed: true,
    };
    for &i in found[..found.len() - 1].iter().rev() {
        block.remove(i);
    }
}

fn fold_box(block: &mut Vec<Printed>, family: &Family) {
    let mut allowed = family.longhands.to_vec();
    allowed.push(family.shorthand);
    let Some(found) = members(block, family.touches, &allowed) else {
        return;
    };
    if found.len() < 2 {
        return;
    }
    let mut box_: [Option<String>; 4] = Default::default();
    for &i in &found {
        let d = &block[i];
        if d.name == family.shorthand {
            let Some(all) = expand(&d.value) else { return };
            box_ = all.map(Some);
        } else if let Some(side) = family.longhands.iter().position(|l| *l == d.name) {
            if words(&d.value).len() != 1 {
                return;
            }
            box_[side] = Some(d.value.clone());
        }
    }
    let [Some(t), Some(r), Some(b), Some(l)] = &box_ else {
        return;
    };
    let value = sides([t, r, b, l]);
    replace(block, &found, family.shorthand, value);
}

/// `overflow-x` + `overflow-y` and `row-gap` + `column-gap` are two-value
/// shorthands (`overflow: x y`, `gap: row column`).
fn fold_pair(
    block: &mut Vec<Printed>,
    shorthand: &'static str,
    first: &str,
    second: &str,
    touches: fn(&str) -> bool,
) {
    let Some(found) = members(block, touches, &[first, second]) else {
        return;
    };
    let [a, b] = found[..] else { return };
    let (one, two) = if block[a].name == first {
        (a, b)
    } else {
        (b, a)
    };
    if block[one].name != first
        || block[two].name != second
        || words(&block[one].value).len() != 1
        || words(&block[two].value).len() != 1
    {
        return;
    }
    let value = if block[one].value == block[two].value {
        block[one].value.clone()
    } else {
        format!("{} {}", block[one].value, block[two].value)
    };
    replace(block, &found, shorthand, value);
}

/// `grid-row` + `grid-column` with line numbers only become `grid-area`:
/// row-start / column-start / row-end / column-end, trailing `auto`s left
/// off (an omitted end is `auto` when its start is a number).
fn fold_grid_area(block: &mut Vec<Printed>) {
    let Some(found) = members(
        block,
        |n| n.starts_with("grid-row") || n.starts_with("grid-column") || n == "grid-area",
        &["grid-row", "grid-column"],
    ) else {
        return;
    };
    let [a, b] = found[..] else { return };
    let (row, column) = if block[a].name == "grid-row" {
        (a, b)
    } else {
        (b, a)
    };
    if block[row].name != "grid-row" || block[column].name != "grid-column" {
        return;
    }
    let line = |s: &str| {
        s == "auto"
            || s.strip_prefix('-')
                .unwrap_or(s)
                .bytes()
                .all(|b| b.is_ascii_digit())
                && !s.is_empty()
    };
    let split = |v: &str| -> Option<(String, String)> {
        let (start, end) = v.split_once('/').unwrap_or((v, "auto"));
        (line(start) && line(end) && !end.contains('/')).then(|| (start.to_owned(), end.to_owned()))
    };
    let (Some((rs, re)), Some((cs, ce))) = (split(&block[row].value), split(&block[column].value))
    else {
        return;
    };
    let mut parts = vec![rs, cs, re, ce];
    while parts.len() > 1 && parts.last().is_some_and(|p| p == "auto") {
        parts.pop();
    }
    replace(block, &found, "grid-area", parts.join("/"));
}

pub(crate) fn fold(block: &mut Vec<Printed>) {
    for family in BOXES {
        fold_box(block, family);
    }
    fold_pair(block, "overflow", "overflow-x", "overflow-y", |n| {
        n.starts_with("overflow")
            && n != "overflow-wrap"
            && n != "overflow-anchor"
            && n != "overflow-clip-margin"
    });
    fold_pair(block, "gap", "row-gap", "column-gap", |n| {
        matches!(
            n,
            "gap" | "row-gap" | "column-gap" | "grid-gap" | "grid-row-gap" | "grid-column-gap"
        )
    });
    fold_grid_area(block);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(decls: &[(&'static str, &str)]) -> String {
        let mut block: Vec<Printed> = decls
            .iter()
            .map(|(n, v)| Printed {
                name: n,
                value: (*v).to_owned(),
                important: false,
                typed: !v.contains("var("),
            })
            .collect();
        fold(&mut block);
        block
            .iter()
            .map(|d| format!("{}:{}", d.name, d.value))
            .collect::<Vec<_>>()
            .join(";")
    }

    #[test]
    fn boxes() {
        assert_eq!(
            run(&[
                ("top", "0"),
                ("color", "red"),
                ("left", "0"),
                ("right", "1px"),
                ("bottom", "2px")
            ]),
            "color:red;inset:0 1px 2px 0"
        );
        assert_eq!(
            run(&[("margin", "0"), ("margin-top", "2px")]),
            "margin:2px 0 0"
        );
        assert_eq!(run(&[("margin-top", "2px"), ("margin", "0")]), "margin:0");
        // three sides are not a box
        assert_eq!(
            run(&[("left", "0"), ("right", "0"), ("bottom", "0")]),
            "left:0;right:0;bottom:0"
        );
        // a logical property in the family blocks the fold
        assert_eq!(
            run(&[
                ("margin", "0"),
                ("margin-inline-start", "1px"),
                ("margin-top", "2px")
            ]),
            "margin:0;margin-inline-start:1px;margin-top:2px"
        );
        // var() blocks it too
        assert_eq!(
            run(&[("padding", "0"), ("padding-left", "var(--x)")]),
            "padding:0;padding-left:var(--x)"
        );
        assert_eq!(
            run(&[("border-color", "red"), ("border-bottom-color", "blue")]),
            "border-color:red red blue"
        );
        assert_eq!(
            run(&[("border", "1px solid"), ("border-bottom-color", "blue")]),
            "border:1px solid;border-bottom-color:blue"
        );
    }

    #[test]
    fn pairs_and_grid() {
        assert_eq!(
            run(&[("overflow-x", "hidden"), ("overflow-y", "auto")]),
            "overflow:hidden auto"
        );
        assert_eq!(
            run(&[("column-gap", "8px"), ("row-gap", "1px")]),
            "gap:1px 8px"
        );
        assert_eq!(
            run(&[("grid-column", "1"), ("grid-row", "3")]),
            "grid-area:3/1"
        );
        assert_eq!(
            run(&[("grid-column", "1/-1"), ("grid-row", "4")]),
            "grid-area:4/1/auto/-1"
        );
        assert_eq!(
            run(&[("grid-column", "a"), ("grid-row", "4")]),
            "grid-column:a;grid-row:4"
        );
    }
}
