//! Deterministic OpenDRIVE minifier: the same document always gives the same
//! bytes, and what the importer reads from it does not change (see
//! `tests/minify.rs`).
//!
//! It also drops authoring data that no reader of this project uses and that can
//! name game assets or third-party products: every `userData` element, and the
//! `name` and `text` of signals, objects and controllers. Roads, lanes, junctions, geometry
//! and the position, type and links of signals and objects stay.

use crate::ConvertError;

/// Attributes that hold names or references, never measurements: a value such as
/// `1.50` in them is text and must stay as written.
const TEXT_ATTRIBUTES: &[&str] = &[
    "id",
    "name",
    "road",
    "junction",
    "elementId",
    "connectingRoad",
    "incomingRoad",
    "linkedRoad",
    "from",
    "to",
    "type",
    "date",
    "vendor",
    "version",
];

/// Rewrites `xml` without whitespace between elements, comments or processing
/// instructions. With `digits`, every numeric attribute that is written as a
/// decimal or exponent number is rounded to that many significant digits and
/// printed in the shortest plain form; integers and text are untouched.
///
/// Significant digits, not decimals: the polynomial coefficients of the
/// elevation profile are tiny (1e-7 and less) and are multiplied by `s` cubed,
/// so a fixed number of decimals changes the road surface.
pub fn minify(xml: &str, digits: Option<u32>) -> Result<String, ConvertError> {
    let document = roxmltree::Document::parse(xml).map_err(|e| ConvertError::Xml(e.to_string()))?;
    let mut out = String::with_capacity(xml.len() / 2);
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    write_element(document.root_element(), digits, &mut out);
    Ok(out)
}

fn write_element(node: roxmltree::Node, digits: Option<u32>, out: &mut String) {
    let name = node.tag_name().name();
    out.push('<');
    out.push_str(name);
    let authored = matches!(name, "signal" | "object" | "controller");
    for attribute in node.attributes() {
        if authored && matches!(attribute.name(), "name" | "text") {
            continue;
        }
        out.push(' ');
        out.push_str(attribute.name());
        out.push_str("=\"");
        let rounded = digits
            .filter(|_| !TEXT_ATTRIBUTES.contains(&attribute.name()))
            .and_then(|d| round_number(attribute.value(), d));
        escape(rounded.as_deref().unwrap_or(attribute.value()), true, out);
        out.push('"');
    }
    let mut children = node
        .children()
        .filter(|c| {
            (c.is_element() && c.tag_name().name() != "userData")
                || (c.is_text() && !is_blank(c.text().unwrap_or("")))
        })
        .peekable();
    if children.peek().is_none() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for child in children {
        if child.is_element() {
            write_element(child, digits, out);
        } else {
            escape(child.text().unwrap_or(""), false, out);
        }
    }
    out.push_str("</");
    out.push_str(name);
    out.push('>');
}

fn is_blank(text: &str) -> bool {
    text.chars().all(char::is_whitespace)
}

fn escape(text: &str, attribute: bool, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

/// `value` rounded, when it is a plain decimal number (`-1.5`, `2.5e+1`,
/// `1e-3`) that does not already have an integer form. `None` leaves it alone.
fn round_number(value: &str, digits: u32) -> Option<String> {
    let body = value.strip_prefix(['-', '+']).unwrap_or(value);
    let mantissa_end = body.find(['e', 'E']).unwrap_or(body.len());
    let (mantissa, exponent) = body.split_at(mantissa_end);
    let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let exponent_ok = exponent.is_empty()
        || all_digits(
            exponent[1..]
                .strip_prefix(['-', '+'])
                .unwrap_or(&exponent[1..]),
        );
    let mantissa_ok = match mantissa.split_once('.') {
        Some((whole, fraction)) => all_digits(whole) && all_digits(fraction),
        None => all_digits(mantissa) && !exponent.is_empty(),
    };
    if !(exponent_ok && mantissa_ok) || !(value.contains('.') || !exponent.is_empty()) {
        return None;
    }
    let number: f64 = value.parse().ok().filter(|n: &f64| n.is_finite())?;
    // Round through the exponent form, which counts significant digits.
    let rounded: f64 = format!("{:.*e}", digits.saturating_sub(1) as usize, number)
        .parse()
        .ok()?;
    Some(if rounded == 0.0 {
        "0".to_string()
    } else {
        rounded.to_string()
    })
}
