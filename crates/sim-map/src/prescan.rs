//! A linear pass over the raw text that bounds attributes before the XML parser
//! sees them: it checks each attribute and namespace against all those before it,
//! which is quadratic.

use crate::MapError;

const MAX_ATTRIBUTES_PER_ELEMENT: usize = 64;
/// Every element carries the declarations it inherits, so the total is bounded.
const MAX_NAMESPACES: usize = 64;

/// Matches the parser on well-formed documents. On a malformed one it only has
/// to agree up to the first fault, where the parser stops.
pub(crate) fn bound_attributes(xml: &str, max_total: usize) -> Result<(), MapError> {
    let too_large = |what, limit| Err(MapError::TooLarge { what, limit });
    let bytes = xml.as_bytes();
    let (mut total, mut namespaces) = (0, 0);
    let mut at = 0;
    while let Some(found) = xml[at..].find('<') {
        at += found;
        let rest = &xml[at..];
        // Comments, CDATA sections and processing instructions hold no markup.
        let opaque = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")]
            .into_iter()
            .find(|(open, _)| rest.starts_with(open));
        if let Some((open, close)) = opaque {
            let Some(end) = rest[open.len()..].find(close) else {
                break;
            };
            at += open.len() + end + close.len();
            continue;
        }
        if rest.starts_with("<!") {
            return Err(MapError::Xml(
                "document type declarations are not allowed".to_string(),
            ));
        }
        // A tag: it ends at the first `>` outside quotes, and every `=` outside
        // quotes belongs to one attribute.
        let mut quote = None;
        let mut name = at + 1;
        let mut after_space = false;
        let mut here = 0;
        at += 1;
        while let Some(&byte) = bytes.get(at) {
            match quote {
                Some(open) if byte == open => quote = None,
                Some(_) => {}
                None => match byte {
                    b'>' | b'<' => break,
                    b'"' | b'\'' => quote = Some(byte),
                    b'=' => {
                        here += 1;
                        total += 1;
                        let declared = bytes[name..at].strip_prefix(b"xmlns");
                        if declared.is_some_and(|rest| {
                            rest.first()
                                .is_none_or(|&b| b == b':' || b.is_ascii_whitespace())
                        }) {
                            namespaces += 1;
                        }
                        if here > MAX_ATTRIBUTES_PER_ELEMENT {
                            return too_large("attributes per element", MAX_ATTRIBUTES_PER_ELEMENT);
                        }
                        if total > max_total {
                            return too_large("attribute", max_total);
                        }
                        if namespaces > MAX_NAMESPACES {
                            return too_large("namespace declaration", MAX_NAMESPACES);
                        }
                    }
                    _ if byte.is_ascii_whitespace() => after_space = true,
                    _ if after_space => {
                        name = at;
                        after_space = false;
                    }
                    _ => {}
                },
            }
            at += 1;
        }
    }
    Ok(())
}
