//! The deny-list: what must never enter an art package.
//!
//! Vehicles are excluded entirely (by folder and by the inventory hints), and
//! so is anything whose path or name carries a maker or model word (the same
//! word list as `crates/sim-assets/tests/catalogue.rs`, checked against that
//! file by a test) or a word that stands for a logo, a licence plate or an
//! advertisement. The list errs on the side of excluding too much.

/// Maker and model words; must equal `BRANDS` in `crates/sim-assets/tests/catalogue.rs`.
pub const BRANDS: &[&str] = &[
    "audi",
    "bmw",
    "bh",
    "carlamotors",
    "carlacola",
    "chevrolet",
    "citroen",
    "diamondback",
    "dodge",
    "ford",
    "gazelle",
    "harley",
    "jeep",
    "kawasaki",
    "lincoln",
    "mercedes",
    "micro",
    "microlino",
    "mini",
    "mitsubishi",
    "nissan",
    "seat",
    "tesla",
    "toyota",
    "vespa",
    "volkswagen",
    "yamaha",
    "a2",
    "tt",
    "etron",
    "crossbike",
    "century",
    "omafiets",
    "charger",
    "crown",
    "impala",
    "mustang",
    "cybertruck",
    "model3",
    "mkz",
    "sprinter",
    "patrol",
    "micra",
    "leon",
    "prius",
    "wrangler",
    "rubicon",
    "ninja",
    "yzf",
    "zx125",
    "c3",
    "t2",
    "cooper",
    "grandtourer",
    "firetruck",
];

/// Words that mark logos, plates and advertising; excluded like brands.
pub const SIGNAGE_WORDS: &[&str] = &[
    "logo",
    "logos",
    "brand",
    "brands",
    "plate",
    "plates",
    "numberplate",
    "billboard",
    "poster",
    "posters",
    "advert",
    "advertisement",
    "banner",
    "sticker",
    "signage",
    "shopsign",
];

/// Folders (first path components, below `Static/` or at the top) that hold
/// vehicles, riders or pedestrians: never read for content.
const VEHICLE_FOLDERS: &[&str] = &[
    "car",
    "truck",
    "bus",
    "motorcycle",
    "bicycle",
    "vehicles",
    "vehicle",
    "pedestrian",
];

/// Why a path is kept out of the package; `None` if it is allowed.
pub fn deny_reason(path: &str) -> Option<&'static str> {
    let lower = path.to_ascii_lowercase();
    let parts: Vec<&str> = lower.split('/').collect();
    let folders = &parts[..parts.len().saturating_sub(1)];
    if folders.iter().any(|part| VEHICLE_FOLDERS.contains(part)) {
        return Some("vehicle");
    }
    if !carla_inventory::hints_of(path).is_empty() {
        return Some("inventory_hint");
    }
    denied_word(path)
}

/// A brand, model, logo or plate word in any text, or `None`. Words are split at
/// non-alphanumerics and at lower-to-upper camel-case boundaries; the longer
/// brand words (six letters or more) are also searched as substrings.
pub fn denied_word(text: &str) -> Option<&'static str> {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for c in text.chars() {
        if !c.is_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            previous_lower = false;
            continue;
        }
        if c.is_uppercase() && previous_lower && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        previous_lower = c.is_lowercase() || c.is_ascii_digit();
        current.extend(c.to_lowercase());
    }
    if !current.is_empty() {
        words.push(current);
    }
    let squashed: String = text
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    for word in BRANDS.iter().chain(SIGNAGE_WORDS) {
        if words.iter().any(|w| w == word) {
            return Some(word);
        }
        if word.len() >= 6 && squashed.contains(word) {
            return Some(word);
        }
    }
    None
}
