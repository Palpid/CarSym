//! What the converter reads from a material package: its kind, its parent and
//! its parameters. The expression graph is not evaluated: CARLA materials are
//! mostly `MaterialInstanceConstant`s of a few master materials, whose texture,
//! scalar and vector parameters are enough to describe the look. Parameter
//! names are mapped to a fixed set of slots; the original names do not leave
//! this module.

use crate::uasset::{Package, PackageError, Properties, PropertyReader, Value};

/// A texture binding slot of the neutral material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    BaseColor,
    Normal,
    /// Ambient occlusion, roughness, metallic and emissive packed in one texture.
    Orm,
    Emissive,
    Opacity,
    Other,
}

impl Slot {
    pub fn key(self) -> &'static str {
        match self {
            Slot::BaseColor => "base_color",
            Slot::Normal => "normal",
            Slot::Orm => "orm",
            Slot::Emissive => "emissive",
            Slot::Opacity => "opacity",
            Slot::Other => "other",
        }
    }
}

/// The slot a parameter or texture name stands for, from its words.
pub fn slot_of(name: &str) -> Slot {
    let lower = name.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if has(&["normal"]) || lower.ends_with("_n") {
        Slot::Normal
    } else if has(&["orm", "roughness", "metallic", "ao /", "orme", "rma"])
        || lower.ends_with("_orme")
    {
        Slot::Orm
    } else if has(&["emissive"]) || lower.ends_with("_e") {
        Slot::Emissive
    } else if has(&["opacity", "alpha", "mask"]) {
        Slot::Opacity
    } else if has(&[
        "basecolor",
        "base color",
        "base_color",
        "albedo",
        "diffuse",
        "color",
        "colour",
    ]) || lower.ends_with("_d")
        || lower.ends_with("_c")
    {
        Slot::BaseColor
    } else {
        Slot::Other
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialClass {
    Material,
    Instance,
}

/// A material or instance as read from its package; texture references are
/// package paths (`/Game/...`), not yet resolved.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MaterialRecord {
    pub is_instance: bool,
    /// Package path of the parent material or instance.
    pub parent: Option<String>,
    /// `(slot, texture package)`; later entries of one slot do not replace earlier ones
    /// inside one record (the first parameter of a slot wins).
    pub textures: Vec<(Slot, String)>,
    pub roughness: Option<f64>,
    pub metallic: Option<f64>,
    pub base_color: Option<[f64; 4]>,
    pub two_sided: Option<bool>,
    pub blend_mode: Option<String>,
    /// Parameters that were present but have no slot.
    pub ignored_parameters: u32,
}

fn package_of_object(package: &Package, index: i32) -> Option<String> {
    package.import_package(index).map(str::to_string)
}

/// A parameter name is a scalar name for roughness or metallic, or `None`.
fn scalar_slot(name: &str) -> Option<&'static str> {
    // Corrections, contrast and intensity values are not the factor itself.
    let compact: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    match compact.as_str() {
        "roughness" | "roughnessvalue" | "roughnessfactor" => Some("roughness"),
        "metallic" | "metalness" | "metallicvalue" | "metallicfactor" => Some("metallic"),
        _ => None,
    }
}

fn is_base_colour_vector(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !lower.contains("emissive")
        && (lower.contains("color")
            || lower.contains("colour")
            || lower.contains("tint")
            || lower.contains("diffuse"))
}

fn parameter_name(info: &Properties) -> Option<&str> {
    info.structure("ParameterInfo")
        .and_then(|i| i.name("Name"))
        .or_else(|| info.name("ParameterName"))
}

impl MaterialRecord {
    fn add_texture(&mut self, slot: Slot, texture: String) {
        if !self
            .textures
            .iter()
            .any(|(s, _)| *s == slot && slot != Slot::Other)
        {
            self.textures.push((slot, texture));
        }
    }

    fn add_scalar(&mut self, name: &str, value: f64) {
        match scalar_slot(name) {
            Some("roughness") => {
                self.roughness.get_or_insert(value);
            }
            Some(_) => {
                self.metallic.get_or_insert(value);
            }
            None => self.ignored_parameters += 1,
        }
    }

    fn add_vector(&mut self, name: &str, value: [f64; 4]) {
        if is_base_colour_vector(name) {
            self.base_color.get_or_insert(value);
        } else {
            self.ignored_parameters += 1;
        }
    }
}

fn color_of(value: &Value) -> Option<[f64; 4]> {
    match value {
        Value::Color(c) => Some(c.map(f64::from)),
        _ => None,
    }
}

/// Reads one material or material instance export. `data` is the whole file.
pub fn read_material(
    package: &Package,
    data: &[u8],
    class: MaterialClass,
) -> Result<MaterialRecord, PackageError> {
    let mut record = MaterialRecord {
        is_instance: class == MaterialClass::Instance,
        ..MaterialRecord::default()
    };
    let wanted = match class {
        MaterialClass::Material => "Material",
        MaterialClass::Instance => "MaterialInstanceConstant",
    };
    // Samples without a parameter name: used only when no texture parameter exists.
    let mut unnamed: Vec<(Slot, String)> = Vec::new();
    for export in &package.exports {
        let Some(name) = package.export_class(export) else {
            continue;
        };
        let end = export
            .serial_offset
            .checked_add(export.serial_size)
            .filter(|&e| e <= data.len())
            .ok_or(PackageError::Table("export range"))?;
        if name == wanted {
            let (props, _) = PropertyReader::new(package, data).read(export.serial_offset, end)?;
            record.two_sided = props.boolean("TwoSided");
            record.blend_mode = props.name("BlendMode").map(str::to_string);
            record.parent = props
                .object("Parent")
                .and_then(|i| package_of_object(package, i));
            for item in props.array("TextureParameterValues") {
                let Value::Struct(p) = item else { continue };
                let (Some(name), Some(index)) = (parameter_name(p), p.object("ParameterValue"))
                else {
                    continue;
                };
                match package_of_object(package, index) {
                    Some(texture) => record.add_texture(slot_of(name), texture),
                    None => record.ignored_parameters += 1,
                }
            }
            for item in props.array("ScalarParameterValues") {
                let Value::Struct(p) = item else { continue };
                if let (Some(name), Some(value)) = (parameter_name(p), p.float("ParameterValue")) {
                    record.add_scalar(name, value);
                }
            }
            for item in props.array("VectorParameterValues") {
                let Value::Struct(p) = item else { continue };
                if let (Some(name), Some(value)) = (
                    parameter_name(p),
                    p.get("ParameterValue").and_then(color_of),
                ) {
                    record.add_vector(name, value);
                }
            }
        } else if class == MaterialClass::Material && name.starts_with("MaterialExpression") {
            let (props, _) = PropertyReader::new(package, data).read(export.serial_offset, end)?;
            let named = props.name("ParameterName");
            if name.starts_with("MaterialExpressionTextureSample") {
                let texture = props
                    .object("Texture")
                    .and_then(|i| package_of_object(package, i));
                if let Some(texture) = texture {
                    match named {
                        Some(parameter) => record.add_texture(slot_of(parameter), texture),
                        None => {
                            let hint = texture.rsplit('/').next().unwrap_or("");
                            unnamed.push((slot_of(hint), texture));
                        }
                    }
                }
            } else if name == "MaterialExpressionScalarParameter" {
                if let (Some(n), Some(v)) = (named, props.float("DefaultValue")) {
                    record.add_scalar(n, v);
                }
            } else if name == "MaterialExpressionVectorParameter"
                && let (Some(n), Some(v)) = (named, props.get("DefaultValue").and_then(color_of))
            {
                record.add_vector(n, v);
            }
        }
    }
    if record.textures.is_empty() {
        for (slot, texture) in unnamed {
            record.add_texture(slot, texture);
        }
    }
    Ok(record)
}
