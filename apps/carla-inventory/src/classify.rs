//! Path-based classification and third-party hints. Pure functions of the path.

/// Domain of a file, derived from its directory (never from its content).
pub fn category_of(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    let mut parts = lower.split('/');
    let top = parts.next().unwrap_or("");
    let second = parts.next().unwrap_or("");
    if lower.ends_with(".xodr") || matches!(top, "road_xodr" | "maps" | "hdmaps") {
        return "maps";
    }
    match top {
        "blueprints" => match second {
            "vehicles" => "vehicles",
            "walkers" => "pedestrians",
            _ => "blueprints",
        },
        "houdiniengine" => "buildings",
        "config" | "hooks" => "config",
        "static" => match second {
            "car" | "truck" | "bus" | "motorcycle" | "bicycle" => "vehicles",
            "pedestrian" | "hair" | "testhair" => "pedestrians",
            "vegetation" => "vegetation",
            "building" | "wall" | "bridge" | "testwindowsparts" => "buildings",
            "road" | "roadline" | "sidewalk" | "railtrack" => "roads",
            "terrain" | "ground" | "water" => "terrain",
            "pole" | "trafficsign" | "trafficlight" | "streetlight" | "guardrail" | "fence" => {
                "street_furniture"
            }
            "static" | "dynamic" | "other" | "imported" => "props",
            "genericmaterials" => "materials",
            "decals" => "decals",
            "niagara" | "particles" | "volumetricclouds" | "sky" | "hdri" | "cubemaps" | "luts" => {
                "effects"
            }
            _ => "other",
        },
        _ => "other",
    }
}

/// Asset class guessed from the Unreal naming convention (`SM_`, `T_`, `MI_`, ...)
/// and the extension. A naming convention is a hint: the real class is only known
/// after parsing the package.
pub fn kind_of(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or("");
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    match ext {
        "umap" => return "level",
        "xodr" => return "opendrive",
        "fbx" | "obj" => return "source_mesh",
        "png" | "tga" | "jpg" | "jpeg" | "bmp" => return "image",
        "wav" | "ogg" | "mp3" | "flac" => return "audio",
        "ttf" | "otf" => return "font",
        "uasset" => {}
        _ => return "data",
    }
    let prefix = name.split('_').next().unwrap_or("");
    match prefix {
        "sm" | "smf" => "static_mesh",
        "sk" => "skeletal_mesh",
        "t" => "texture",
        "m" => "material",
        "mi" => "material_instance",
        "mf" => "material_function",
        "bp" => "blueprint",
        "di" => "decal",
        "as" => "animation",
        "ns" => "niagara",
        _ if lower.contains("/textures/") || lower.contains("/texturas/") => "texture",
        _ if name.contains("node") => "static_mesh",
        _ => "uasset",
    }
}

/// Third-party signals taken from names and paths. Hints for a reviewer, never a
/// legal finding: a missing hint proves nothing and a present one proves nothing.
pub fn hints_of(path: &str) -> Vec<&'static str> {
    let lower = path.to_ascii_lowercase();
    let squashed: String = lower.chars().filter(char::is_ascii_alphanumeric).collect();
    let tokens = tokens_of(path);
    let has = |word: &str| tokens.iter().any(|token| token == word);
    let mut hints = Vec::new();
    if squashed.contains("marketplace") {
        hints.push("marketplace");
    }
    if squashed.contains("megascans") {
        hints.push("megascans");
    }
    if squashed.contains("quixel") {
        hints.push("quixel");
    }
    if squashed.contains("synty") {
        hints.push("synty");
    }
    if squashed.contains("ueonly") || squashed.contains("ue4only") {
        hints.push("ue_only");
    }
    if squashed.contains("thirdparty")
        || ["vendor", "startercontent", "epic"].iter().any(|w| has(w))
    {
        hints.push("vendor_name");
    }
    if [
        "speedtree",
        "mixamo",
        "sketchfab",
        "turbosquid",
        "cgtrader",
        "polyhaven",
        "ambientcg",
    ]
    .iter()
    .any(|word| squashed.contains(word))
    {
        hints.push("stock_or_middleware");
    }
    let vehicle_area = lower.starts_with("static/car/")
        || lower.starts_with("static/truck/")
        || lower.starts_with("static/bus/")
        || lower.starts_with("static/motorcycle/")
        || lower.starts_with("static/bicycle/")
        || lower.starts_with("blueprints/vehicles/");
    if vehicle_area && VEHICLE_BRANDS.iter().any(|brand| has(brand)) {
        hints.push("vehicle_brand");
    }
    if lower.ends_with(".ttf") || lower.ends_with(".otf") || has("fonts") {
        hints.push("font");
    }
    if [".wav", ".ogg", ".mp3", ".flac"]
        .iter()
        .any(|ext| lower.ends_with(ext))
        || ["audio", "sound", "sounds", "sfx", "music"]
            .iter()
            .any(|word| has(word))
    {
        hints.push("audio");
    }
    hints.sort_unstable();
    hints.dedup();
    hints
}

/// Lower-case words of a path, split on non-alphanumerics and camel-case humps.
fn tokens_of(path: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for character in path.chars() {
        if !character.is_ascii_alphanumeric() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            previous_lower = false;
            continue;
        }
        if character.is_ascii_uppercase() && previous_lower && !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
        previous_lower = character.is_ascii_lowercase();
        current.push(character.to_ascii_lowercase());
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Makers and a few model names that appear in vehicle folders. Used only to raise
/// a hint; the names never go into the committed summary.
const VEHICLE_BRANDS: &[&str] = &[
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
    "mini",
    "mustang",
    "nissan",
    "seat",
    "tesla",
    "toyota",
    "volkswagen",
    "vespa",
    "yamaha",
    "cybertruck",
    "prius",
    "patrol",
    "sprinter",
    "charger",
    "impala",
];
