//! Static mesh sources: the chunked blocks after the exports and the material
//! slots. Every byte is synthetic.

mod common;

use carla_art::mesh::{self, MeshError};
use carla_art::uasset::Package;
use common::mesh_source::{tetra, tetra_sparse};
use common::*;

fn chunked(raw: &[u8]) -> Vec<u8> {
    let compressed = zlib_stored(raw);
    let mut t = TAG.to_le_bytes().to_vec();
    t.extend_from_slice(&0u32.to_le_bytes());
    t.extend_from_slice(&131_072i64.to_le_bytes());
    t.extend_from_slice(&(compressed.len() as i64).to_le_bytes());
    t.extend_from_slice(&(raw.len() as i64).to_le_bytes());
    t.extend_from_slice(&(compressed.len() as i64).to_le_bytes());
    t.extend_from_slice(&(raw.len() as i64).to_le_bytes());
    t.extend(compressed);
    t
}

/// A `StaticMesh` package with two material slots and one source block per
/// description.
fn mesh_with_sources(descriptions: &[Vec<u8>]) -> Vec<u8> {
    let mut b = PackageBuilder::new();
    let class = b.import("/Script/CoreUObject", "Class", 0, "StaticMesh");
    let wall = b.import_object(
        "MaterialInstanceConstant",
        "/Game/Synthetic/M_Wall",
        "M_Wall",
    );
    let roof = b.import_object(
        "MaterialInstanceConstant",
        "/Game/Synthetic/M_Roof",
        "M_Roof",
    );
    let slots: Vec<Vec<u8>> = [("slot_a", wall), ("slot_b", roof)]
        .into_iter()
        .map(|(name, material)| {
            terminated(&mut b, |p| {
                p.object("MaterialInterface", material)
                    .name_value("MaterialSlotName", name)
                    .name_value("ImportedMaterialSlotName", name)
            })
        })
        .collect();
    let data = terminated(&mut b, |p| {
        p.struct_array("StaticMaterials", "StaticMaterial", slots)
    });
    b.export(class, "Mesh", data);
    b.tail = descriptions.iter().flat_map(|d| chunked(d)).collect();
    b.build()
}

#[test]
fn source_models_and_slots_are_read_from_a_package() {
    let bytes = mesh_with_sources(&[tetra(), tetra_sparse(&[0, 2, 3, 6], 7, 20)]);
    let package = Package::parse(&bytes).unwrap();
    let lods = mesh::source_models(&package, &bytes).unwrap();
    assert_eq!(lods.len(), 2);
    assert_eq!(lods[0], lods[1]);
    assert_eq!(lods[0].triangles.len(), 4);
    let slots = mesh::material_slots(&package, &bytes).unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0].slot_name, "slot_a");
    assert_eq!(slots[0].imported_slot_name, "slot_a");
    assert_eq!(
        slots[1].material.as_deref(),
        Some("/Game/Synthetic/M_Roof.M_Roof")
    );
    // The slot names of the groups match the slots of the mesh.
    assert_eq!(
        lods[0].group_names,
        slots
            .iter()
            .map(|s| s.imported_slot_name.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_package_without_a_source_or_a_mesh_is_a_typed_error() {
    let bytes = mesh_with_sources(&[]);
    let package = Package::parse(&bytes).unwrap();
    assert_eq!(
        mesh::source_models(&package, &bytes).unwrap_err(),
        MeshError::NoSource
    );
    let texture = texture_package(6, 4, &png(6, 4, 3), true, true);
    let package = Package::parse(&texture).unwrap();
    assert_eq!(
        mesh::source_models(&package, &texture).unwrap_err(),
        MeshError::NotAMesh
    );
    assert_eq!(
        mesh::material_slots(&package, &texture).unwrap_err(),
        MeshError::NotAMesh
    );
}

#[test]
fn too_many_source_models_are_refused() {
    let many = vec![tetra(); mesh::MAX_MODELS + 1];
    let bytes = mesh_with_sources(&many);
    let package = Package::parse(&bytes).unwrap();
    assert_eq!(
        mesh::source_models(&package, &bytes).unwrap_err(),
        MeshError::Limit("source models")
    );
}

#[test]
fn cuts_and_flips_of_a_mesh_package_never_panic() {
    let bytes = mesh_with_sources(&[tetra()]);
    for cut in 0..bytes.len() {
        if let Ok(package) = Package::parse(&bytes[..cut]) {
            let _ = mesh::source_models(&package, &bytes[..cut]);
            let _ = mesh::material_slots(&package, &bytes[..cut]);
        }
    }
    let mut state = 7u32;
    for _ in 0..4000 {
        let mut copy = bytes.clone();
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let at = (state >> 8) as usize % copy.len();
        copy[at] ^= (state >> 24) as u8 | 1;
        if let Ok(package) = Package::parse(&copy) {
            let _ = mesh::source_models(&package, &copy);
            let _ = mesh::material_slots(&package, &copy);
        }
    }
}
