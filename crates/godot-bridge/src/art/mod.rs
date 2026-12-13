//! Reader of the optional art package (`.carsymart`) for the presentation
//! layer. It knows nothing of the simulation, and the simulation never calls
//! it: the road remains the drivable surface and art meshes have no collision.
//! See `docs/ART_PACKAGE.md`, "Godot loader".

pub mod blob;
pub mod container;
pub mod error;
pub mod package;
pub mod transform;

#[cfg(test)]
mod tests;
