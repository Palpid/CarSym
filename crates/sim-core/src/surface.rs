//! The static road surface: the one geometry that physics collides with and
//! that presentation draws.

use serde::{Deserialize, Serialize};

/// What a piece of surface is for.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceKind {
    /// A lane vehicles drive on.
    Driving,
    Shoulder,
    Sidewalk,
    Biking,
    Parking,
    Median,
    Other,
    /// Paving laid just under the lanes of a junction, covering the gaps
    /// between them.
    Junction,
}

/// A connected piece of surface. Positions are in the world frame in metres;
/// triangles are counter-clockwise seen from above.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfacePatch {
    /// What it was generated from, for diagnostics.
    pub source: String,
    pub vertices: Vec<[f64; 3]>,
    /// Indices into `vertices`.
    pub triangles: Vec<[u32; 3]>,
    /// One per triangle.
    pub kinds: Vec<SurfaceKind>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SurfaceMesh {
    pub patches: Vec<SurfacePatch>,
}

impl SurfaceMesh {
    pub fn vertex_count(&self) -> usize {
        self.patches.iter().map(|patch| patch.vertices.len()).sum()
    }

    pub fn triangle_count(&self) -> usize {
        self.patches.iter().map(|patch| patch.triangles.len()).sum()
    }

    /// Height of the lowest vertex, or `None` for an empty mesh.
    pub fn lowest(&self) -> Option<f64> {
        self.patches
            .iter()
            .flat_map(|patch| &patch.vertices)
            .map(|vertex| vertex[2])
            .reduce(f64::min)
    }
}
