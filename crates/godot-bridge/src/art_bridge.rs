//! The class Godot sees for the art package. It only translates between
//! Variants and [`art`](crate::art); every check is in that module.

use std::fs::File;

use godot::prelude::*;

use crate::art::blob::to_godot;
use crate::art::container::Limits;
use crate::art::error::ArtError;
use crate::art::package::{Package, Selection};

/// One open art package. Every method returns a Dictionary with `ok`, and
/// `error` when it is false, except the plain getters.
#[derive(GodotClass)]
#[class(base = RefCounted, init)]
struct ArtPackage {
    package: Option<Package<File>>,
    path: GString,
}

fn failure(error: &ArtError) -> VarDictionary {
    vdict! { "ok" => false, "error" => &GString::from(&error.to_string()) }
}

fn success(mut reply: VarDictionary) -> VarDictionary {
    reply.set("ok", true);
    reply
}

fn vector([x, y, z]: [f32; 3]) -> Vector3 {
    Vector3::new(x, y, z)
}

fn strings<'a>(items: impl Iterator<Item = Option<&'a str>>) -> PackedStringArray {
    items
        .map(|s| GString::from(s.unwrap_or_default()))
        .collect()
}

#[godot_api]
impl ArtPackage {
    /// Opens the package at `path` (reads its index and tables, no mesh or texture).
    #[func]
    fn open(&mut self, path: GString) -> VarDictionary {
        self.package = None;
        let opened = File::open(path.to_string())
            .map_err(ArtError::from)
            .and_then(|file| Package::open(file, Limits::default()));
        let mut package = match opened {
            Ok(package) => package,
            Err(error) => return failure(&error),
        };
        self.path = path;
        let attribution = package.attribution().unwrap_or_default();
        let bounds = package.bounds().map_or_else(
            || (Vector3::ZERO, Vector3::ZERO),
            |(lo, hi)| {
                let f = |v: [f64; 3]| vector(to_godot([v[0] as f32, v[1] as f32, v[2] as f32]));
                (f(lo), f(hi))
            },
        );
        let reply = vdict! {
            "kind" => &GString::from(package.kind().name()),
            "map" => &GString::from(package.map()),
            "vehicles" => package.vehicles.len() as i64,
            "licence" => &GString::from(package.licence()),
            "redistribution" => &GString::from(package.redistribution()),
            "attribution" => &GString::from(&attribution),
            "meshes" => package.meshes.len() as i64,
            "materials" => package.materials.len() as i64,
            "textures" => package.textures.len() as i64,
            "placements" => package.placements.len() as i64,
            "bounds_min" => bounds.0,
            "bounds_max" => bounds.1,
        };
        self.package = Some(package);
        success(reply)
    }

    #[func]
    fn is_open(&self) -> bool {
        self.package.is_some()
    }

    #[func]
    fn close(&mut self) {
        self.package = None;
    }

    /// The file this package was opened from, for threads that read PNGs themselves.
    #[func]
    fn path(&self) -> GString {
        self.path.clone()
    }

    /// Material id -> { blend_mode, two_sided, color, roughness, metallic, textures }.
    /// `roughness` and `metallic` are -1.0 when the material does not set them.
    #[func]
    fn materials(&self) -> VarDictionary {
        let mut out = VarDictionary::new();
        let Some(package) = &self.package else {
            return out;
        };
        for m in &package.materials {
            let [r, g, b, a] = m.base_color_factor.unwrap_or([1.0; 4]);
            let mut textures = VarDictionary::new();
            for (slot, id) in &m.textures {
                textures.set(&GString::from(slot), &GString::from(id));
            }
            let entry = vdict! {
                "blend_mode" => &GString::from(&m.blend_mode),
                "two_sided" => m.two_sided,
                "color" => Color::from_rgba(r, g, b, a),
                "roughness" => m.roughness.unwrap_or(-1.0),
                "metallic" => m.metallic.unwrap_or(-1.0),
                "textures" => &textures,
            };
            out.set(&GString::from(&m.id), &entry);
        }
        out
    }

    /// Texture id -> { offset, size, width, height }: where its PNG is in the file.
    #[func]
    fn textures(&self) -> VarDictionary {
        let mut out = VarDictionary::new();
        let Some(package) = &self.package else {
            return out;
        };
        for t in &package.textures {
            if let Ok(entry) = package.texture_entry(&t.id) {
                let info = vdict! {
                    "offset" => entry.offset as i64,
                    "size" => entry.size as i64,
                    "width" => i64::from(t.width),
                    "height" => i64::from(t.height),
                };
                out.set(&GString::from(&t.id), &info);
            }
        }
        out
    }

    /// The surfaces of one mesh, in Godot's frame: { slots, surfaces: [{ slot,
    /// vertices, normals, uvs, tangents, indices }] }. `mirrored` keeps the stored winding
    /// for instances whose transform mirrors.
    #[func]
    fn mesh_surfaces(&mut self, id: GString, mirrored: bool) -> VarDictionary {
        let Some(package) = &mut self.package else {
            return failure(&ArtError::Missing("an open package".into()));
        };
        let id = id.to_string();
        let slots = match package.mesh_info(&id) {
            Ok(info) => strings(info.slots.iter().map(Option::as_deref)),
            Err(error) => return failure(&error),
        };
        let blob = match package.mesh(&id) {
            Ok(blob) => blob,
            Err(error) => return failure(&error),
        };
        let surfaces: VarArray = blob
            .surfaces(mirrored)
            .into_iter()
            .map(|s| {
                let vertices: PackedVector3Array = s.positions.iter().map(|&v| vector(v)).collect();
                let normals: PackedVector3Array =
                    s.normals.iter().flatten().map(|&v| vector(v)).collect();
                let uvs: PackedVector2Array = s
                    .uvs
                    .iter()
                    .flatten()
                    .map(|&[u, v]| Vector2::new(u, v))
                    .collect();
                let tangents: PackedFloat32Array =
                    s.tangents.iter().flatten().flatten().copied().collect();
                let indices: PackedInt32Array = s.indices.iter().copied().collect();
                vdict! {
                    "slot" => i64::from(s.slot),
                    "vertices" => &vertices,
                    "normals" => &normals,
                    "uvs" => &uvs,
                    "tangents" => &tangents,
                    "indices" => &indices,
                }
                .to_variant()
            })
            .collect();
        success(vdict! { "slots" => &slots, "surfaces" => &surfaces })
    }

    /// The vehicles of a vehicle package, in Godot's frame (+X forward, +Y up, -Z left): [{ id,
    /// wheel_count, body, size, wheels: [{ role, mesh, position, radius, width, steered }] }].
    /// `size` is (length, height, width). Empty for a map package.
    #[func]
    fn vehicles(&self) -> VarArray {
        let Some(package) = &self.package else {
            return VarArray::new();
        };
        package
            .vehicles
            .iter()
            .map(|v| {
                let wheels: VarArray = v
                    .wheels
                    .iter()
                    .map(|w| {
                        vdict! {
                            "role" => &GString::from(&w.wheel),
                            "mesh" => &GString::from(&w.mesh),
                            "position" => vector(to_godot(w.position)),
                            "radius" => w.radius_m,
                            "width" => w.width_m,
                            "steered" => w.steered,
                        }
                        .to_variant()
                    })
                    .collect();
                vdict! {
                    "id" => &GString::from(&v.id),
                    "wheel_count" => i64::from(v.wheel_count),
                    "body" => &GString::from(&v.body),
                    "size" => Vector3::new(v.size_m[0], v.size_m[2], v.size_m[1]),
                    "wheels" => &wheels,
                }
                .to_variant()
            })
            .collect()
    }

    /// The placements within `radius` metres of (`x`, `y`) of the project frame
    /// (all of them when `radius` is negative), grouped by mesh, mirroring,
    /// material overrides and `cell`-metre cell, nearest first. Each group:
    /// { mesh, mirrored, overrides, count, transforms, distance }.
    #[func]
    fn groups(&self, x: f64, y: f64, radius: f64, cell: f64) -> VarArray {
        let Some(package) = &self.package else {
            return VarArray::new();
        };
        let selection = Selection {
            center: [x, y],
            radius: (radius >= 0.0).then_some(radius),
            cell,
        };
        package
            .groups(&selection)
            .into_iter()
            .map(|g| {
                let transforms: PackedFloat32Array = g.transforms.iter().copied().collect();
                let overrides = strings(g.overrides.iter().map(Option::as_deref));
                vdict! {
                    "mesh" => &GString::from(&g.mesh),
                    "mirrored" => g.mirrored,
                    "overrides" => &overrides,
                    "count" => g.count() as i64,
                    "transforms" => &transforms,
                    "distance" => g.distance,
                }
                .to_variant()
            })
            .collect()
    }
}
