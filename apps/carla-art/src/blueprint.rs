//! Reads the component templates of a Blueprint package: the defaults a level
//! actor of that class inherits for every component it does not override
//! (mesh, relative transform, material overrides, attachment), the hierarchy of
//! the construction-script-free components (`SCS_Node`) and the parent class.

use std::collections::BTreeMap;

use crate::level::{CompProps, comp_props};
use crate::uasset::{Package, PackageError, PropertyReader, Value};

const TEMPLATE_SUFFIX: &str = "_GEN_VARIABLE";

/// The defaults of one component of a Blueprint.
#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    pub class: String,
    pub props: CompProps,
    /// Name (without the template suffix) of the template it is attached to.
    pub attach_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Blueprint {
    /// The class name, `BP_Name_C`.
    pub class_name: String,
    /// Package of the parent class when it is itself a Blueprint under `/Game/`.
    pub parent: Option<String>,
    /// Component templates by variable name.
    pub templates: BTreeMap<String, Template>,
    /// Child variable to parent variable, from the simple construction script.
    pub scs_parent: BTreeMap<String, String>,
    /// Components the construction script adds when the actor is spawned; they
    /// are not in the package as data.
    pub construction_components: usize,
}

/// Whether a package defines a Blueprint class (has a `BlueprintGeneratedClass`).
pub fn is_blueprint(package: &Package) -> bool {
    package
        .exports
        .iter()
        .any(|e| package.export_class(e) == Some("BlueprintGeneratedClass"))
}

fn stem(name: &str) -> Option<&str> {
    name.strip_suffix(TEMPLATE_SUFFIX)
}

/// Reads the templates and hierarchy of a Blueprint package.
pub fn read_blueprint(package: &Package, data: &[u8]) -> Result<Blueprint, PackageError> {
    let mut bp = Blueprint::default();
    let props_of = |export: &crate::uasset::Export| {
        let end = export
            .serial_offset
            .checked_add(export.serial_size)
            .ok_or(PackageError::Table("export"))?;
        if end > data.len() {
            return Err(PackageError::Truncated);
        }
        PropertyReader::new(package, data)
            .read(export.serial_offset, end)
            .map(|(props, _)| props)
    };
    let mut node_variable: BTreeMap<usize, String> = BTreeMap::new();
    for (slot, export) in package.exports.iter().enumerate() {
        let index = slot + 1;
        match package.export_class(export) {
            Some("BlueprintGeneratedClass") => {
                bp.class_name.clone_from(&export.name);
                bp.parent = package
                    .import(export.super_index)
                    .filter(|i| i.class_name == "BlueprintGeneratedClass")
                    .and_then(|_| package.import_package(export.super_index))
                    .filter(|p| p.starts_with("/Game/"))
                    .map(str::to_string);
            }
            Some("SCS_Node") => {
                if let Ok(props) = props_of(export)
                    && let Some(name) = props.name("InternalVariableName")
                {
                    node_variable.insert(index, name.to_string());
                }
            }
            Some("K2Node_AddComponent") => bp.construction_components += 1,
            Some(class) if class.ends_with("Component") => {
                let Some(variable) = stem(&export.name) else {
                    continue;
                };
                let props = props_of(export)?;
                let comp = comp_props(package, &props);
                let attach_name = comp
                    .attach_parent
                    .and_then(|i| package.export(i))
                    .and_then(|e| stem(&e.name))
                    .map(str::to_string);
                bp.templates.insert(
                    variable.to_string(),
                    Template {
                        class: class.to_string(),
                        props: comp,
                        attach_name,
                    },
                );
            }
            _ => {}
        }
    }
    // Hierarchy: `ChildNodes` of every node, and an explicit parent name.
    for (slot, export) in package.exports.iter().enumerate() {
        if package.export_class(export) != Some("SCS_Node") {
            continue;
        }
        let Some(parent) = node_variable.get(&(slot + 1)) else {
            continue;
        };
        let Ok(props) = props_of(export) else {
            continue;
        };
        for child in props.array("ChildNodes") {
            if let Value::Object(i) = child
                && let Some(name) = usize::try_from(*i).ok().and_then(|i| node_variable.get(&i))
            {
                bp.scs_parent.insert(name.clone(), parent.clone());
            }
        }
        if let (Some(name), Some(parent)) = (
            props.name("InternalVariableName"),
            props.name("ParentComponentOrVariableName"),
        ) {
            bp.scs_parent
                .entry(name.to_string())
                .or_insert_with(|| parent.to_string());
        }
    }
    Ok(bp)
}
