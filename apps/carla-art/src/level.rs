//! Reads what a level (`.umap`) and a Blueprint package say about where static
//! meshes are placed: the actors, their components with the properties that
//! matter (mesh, relative transform, attachment, material overrides) and the
//! per-instance matrices of instanced components. Nothing is resolved here
//! (that is `placement.rs`); nothing panics on damaged input.

use std::collections::BTreeMap;

use crate::uasset::{Export, Package, PackageError, Properties, PropertyReader, Value};
use crate::xform::{V3, Xf};

/// Instanced components with more instances than this are a typed error.
pub const MAX_INSTANCES: usize = 1 << 20;
/// Total instances read from one level.
pub const MAX_LEVEL_INSTANCES: usize = 4 << 20;
/// Size of one instance record: an `FMatrix` of 16 `f32`.
const INSTANCE_BYTES: usize = 64;
/// Bytes between the end of the tagged properties of an instanced component
/// and its element size field (observed in every sample).
const INSTANCE_PREFIX: usize = 12;

/// The mesh a component names.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum MeshRef {
    /// The component does not set the property (a template may).
    #[default]
    Absent,
    /// Set to nothing.
    Null,
    /// A package under `/Game/`.
    Game(String),
    /// An engine or otherwise unusable reference.
    Other,
}

/// The properties of a component that place it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CompProps {
    /// Package index of the parent component (positive: an export).
    pub attach_parent: Option<i32>,
    pub location: Option<V3>,
    pub rotation: Option<V3>,
    pub scale: Option<V3>,
    pub mesh: MeshRef,
    /// One entry per slot; `None` for an empty slot or a material outside `/Game/`.
    pub override_materials: Option<Vec<Option<String>>>,
}

/// Per-instance matrices of an instanced component.
#[derive(Debug, Clone, PartialEq)]
pub enum Instances {
    /// Not an instanced component.
    None,
    Matrices(Vec<Xf>),
    /// The bulk data is not in the layout that was observed; a typed reason.
    Unreadable(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    pub export: usize,
    pub class: String,
    pub name: String,
    /// Export index of the owner (the actor), 0 if none.
    pub outer: usize,
    pub props: CompProps,
    pub instances: Instances,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Actor {
    pub export: usize,
    pub class: String,
    /// The package of the Blueprint class when the actor is a Blueprint actor.
    pub blueprint: Option<String>,
    /// Export index of the root component.
    pub root: Option<usize>,
}

/// What one level contains.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Level {
    pub actors: BTreeMap<usize, Actor>,
    pub components: BTreeMap<usize, Component>,
    /// Components of classes the reader does not look at, by class.
    pub other_components: BTreeMap<String, u64>,
    /// Exports whose properties could not be read.
    pub unreadable: u64,
    /// Streaming levels with an explicit transform (not applied; counted).
    pub level_transforms: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum LevelError {
    #[error("{0}")]
    Package(#[from] PackageError),
    #[error("a level holds more than {0} instances")]
    TooManyInstances(usize),
}

/// A class that carries a `StaticMesh` and may carry instance data.
pub fn is_mesh_class(class: &str) -> bool {
    matches!(
        class,
        "StaticMeshComponent"
            | "InstancedStaticMeshComponent"
            | "HierarchicalInstancedStaticMeshComponent"
            | "FoliageInstancedStaticMeshComponent"
            | "SplineMeshComponent"
    )
}

pub fn is_instanced_class(class: &str) -> bool {
    matches!(
        class,
        "InstancedStaticMeshComponent"
            | "HierarchicalInstancedStaticMeshComponent"
            | "FoliageInstancedStaticMeshComponent"
    )
}

fn object_package(package: &Package, index: i32) -> Option<String> {
    if index >= 0 {
        return None;
    }
    package
        .import_package(index)
        .filter(|p| p.starts_with("/Game/"))
        .map(str::to_string)
}

/// The placing properties of one export, from its tagged properties.
pub fn comp_props(package: &Package, props: &Properties) -> CompProps {
    let mesh = match props.get("StaticMesh") {
        None => MeshRef::Absent,
        Some(Value::Object(0)) => MeshRef::Null,
        Some(Value::Object(index)) => {
            object_package(package, *index).map_or(MeshRef::Other, MeshRef::Game)
        }
        Some(_) => MeshRef::Other,
    };
    let override_materials = match props.get("OverrideMaterials") {
        Some(Value::Array(items)) => Some(
            items
                .iter()
                .map(|item| match item {
                    Value::Object(index) => object_package(package, *index),
                    _ => None,
                })
                .collect(),
        ),
        _ => None,
    };
    CompProps {
        attach_parent: props.object("AttachParent").filter(|&i| i != 0),
        location: props.vector("RelativeLocation"),
        rotation: props.rotator("RelativeRotation"),
        scale: props.vector("RelativeScale3D"),
        mesh,
        override_materials,
    }
}

/// Fills what `dst` does not set from `src` (a template's defaults); the
/// attachment is not merged because its index is relative to another package.
pub fn comp_props_merge(dst: &mut CompProps, src: &CompProps) {
    dst.location = dst.location.or(src.location);
    dst.rotation = dst.rotation.or(src.rotation);
    dst.scale = dst.scale.or(src.scale);
    if dst.mesh == MeshRef::Absent {
        dst.mesh = src.mesh.clone();
    }
    if dst.override_materials.is_none() {
        dst.override_materials.clone_from(&src.override_materials);
    }
}

/// Reads the per-instance matrices that follow the tagged properties of an
/// instanced component: a fixed prefix, the element size (64), the count and
/// the matrices.
pub fn read_instances(data: &[u8], after: usize, end: usize) -> Instances {
    let f32_at = |offset: usize| -> f32 {
        let b = &data[offset..offset + 4];
        f32::from_le_bytes([b[0], b[1], b[2], b[3]])
    };
    let i32_at = |offset: usize| -> i32 {
        let b = &data[offset..offset + 4];
        i32::from_le_bytes([b[0], b[1], b[2], b[3]])
    };
    let end = end.min(data.len());
    let head = after + INSTANCE_PREFIX;
    if head + 8 > end {
        return Instances::Unreadable("instance_layout");
    }
    if i32_at(head) != INSTANCE_BYTES as i32 {
        return Instances::Unreadable("instance_layout");
    }
    let Ok(count) = usize::try_from(i32_at(head + 4)) else {
        return Instances::Unreadable("instance_layout");
    };
    if count > MAX_INSTANCES {
        return Instances::Unreadable("instance_limit");
    }
    let Some(bulk_end) = count
        .checked_mul(INSTANCE_BYTES)
        .and_then(|n| n.checked_add(head + 8))
    else {
        return Instances::Unreadable("instance_truncated");
    };
    if bulk_end > end {
        return Instances::Unreadable("instance_truncated");
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = head + 8 + i * INSTANCE_BYTES;
        let mut rows = [0f32; 16];
        for (k, value) in rows.iter_mut().enumerate() {
            *value = f32_at(base + 4 * k);
        }
        match Xf::from_matrix(&rows) {
            Ok(xf) => out.push(xf),
            Err(_) => return Instances::Unreadable("instance_matrix"),
        }
    }
    Instances::Matrices(out)
}

fn export_props(
    package: &Package,
    data: &[u8],
    export: &Export,
) -> Result<(Properties, usize), PackageError> {
    let end = export
        .serial_offset
        .checked_add(export.serial_size)
        .ok_or(PackageError::Table("export"))?;
    if end > data.len() {
        return Err(PackageError::Truncated);
    }
    PropertyReader::new(package, data).read(export.serial_offset, end)
}

/// Reads the actors and components of a level.
pub fn read_level(package: &Package, data: &[u8]) -> Result<Level, LevelError> {
    let mut level = Level::default();
    let Some(level_index) = package
        .exports
        .iter()
        .position(|e| package.export_class(e) == Some("Level"))
        .map(|i| i + 1)
    else {
        return Ok(level);
    };
    let mut total_instances = 0usize;
    for (slot, export) in package.exports.iter().enumerate() {
        let index = slot + 1;
        let Some(class) = package.export_class(export) else {
            continue;
        };
        if class.starts_with("LevelStreaming") {
            if let Ok((props, _)) = export_props(package, data, export) {
                level.level_transforms += u64::from(props.get("LevelTransform").is_some());
            }
            continue;
        }
        if export.outer == level_index as i32 && class != "Level" {
            // An actor of the level.
            let blueprint = package
                .import(export.class_index)
                .filter(|i| i.class_name == "BlueprintGeneratedClass")
                .and_then(|_| package.import_package(export.class_index))
                .map(str::to_string);
            match export_props(package, data, export) {
                Ok((props, _)) => {
                    let root = props
                        .object("RootComponent")
                        .and_then(|i| usize::try_from(i).ok())
                        .filter(|&i| i > 0);
                    level.actors.insert(
                        index,
                        Actor {
                            export: index,
                            class: class.to_string(),
                            blueprint,
                            root,
                        },
                    );
                }
                Err(_) => level.unreadable += 1,
            }
            continue;
        }
        if !class.ends_with("Component") {
            continue;
        }
        let wanted = !class.starts_with("Landscape");
        if !wanted {
            *level.other_components.entry(class.to_string()).or_default() += 1;
            continue;
        }
        let (props, after) = match export_props(package, data, export) {
            Ok(found) => found,
            Err(_) => {
                level.unreadable += 1;
                continue;
            }
        };
        let instances = if is_instanced_class(class) {
            let found = read_instances(data, after, export.serial_offset + export.serial_size);
            if let Instances::Matrices(m) = &found {
                total_instances += m.len();
                if total_instances > MAX_LEVEL_INSTANCES {
                    return Err(LevelError::TooManyInstances(MAX_LEVEL_INSTANCES));
                }
            }
            found
        } else {
            Instances::None
        };
        level.components.insert(
            index,
            Component {
                export: index,
                class: class.to_string(),
                name: export.name.clone(),
                outer: usize::try_from(export.outer).unwrap_or(0),
                props: comp_props(package, &props),
                instances,
            },
        );
    }
    Ok(level)
}
