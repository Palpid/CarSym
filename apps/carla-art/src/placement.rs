//! Turns the levels and Blueprints the pass collected into world placements of
//! static meshes: one transform (project frame) per placed instance, with the
//! attachment chain composed up to the root of the actor, the Blueprint
//! template defaults applied where a level component does not override them,
//! and per-instance matrices composed with their component. Everything that
//! cannot be placed is a counted, typed skip.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::blueprint::{Blueprint, Template};
use crate::level::{Component, Instances, Level, MeshRef, comp_props_merge};
use crate::xform::{Projected, Xf};

/// How a placed mesh got into the level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A mesh component of a `StaticMeshActor` (not instanced).
    StaticActor,
    /// An instanced component (instance matrices) of an ordinary actor.
    Instanced,
    /// A mesh component, plain or instanced, of a Blueprint actor.
    Blueprint,
    /// An instance of the foliage actor.
    Foliage,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::StaticActor => "static_actor",
            Kind::Instanced => "instanced",
            Kind::Blueprint => "blueprint",
            Kind::Foliage => "foliage",
        }
    }
}

/// Largest absolute scale component (and the inverse of the smallest) of a
/// placement; `verify` applies the same limit.
pub const MAX_SCALE: f64 = 1000.0;

/// A placed instance of a mesh, before the mesh has an id.
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    /// Index into [`Resolved::levels`].
    pub level: usize,
    pub kind: Kind,
    /// Package of the mesh.
    pub mesh: String,
    pub transform: Projected,
    /// Package of the override material of each slot (empty: no override).
    pub materials: Vec<Option<String>>,
}

/// The outcome of resolving all levels.
#[derive(Debug, Default)]
pub struct Resolved {
    /// Package of each level, sorted.
    pub levels: Vec<String>,
    pub placements: Vec<Placement>,
    /// Typed reasons a component or instance was not placed, with counts. A
    /// component counts once; the instances of an instanced component count
    /// one by one only where a reason is about each instance.
    pub skips: BTreeMap<&'static str, u64>,
    /// Blueprint actors whose class package was not found, by package.
    pub missing_blueprints: BTreeMap<String, u64>,
    /// Mesh components that name no mesh, by the class of their actor
    /// (original names: local diagnostics only).
    pub no_mesh_actors: BTreeMap<String, u64>,
    /// Parent classes of placed Blueprints whose package was not found.
    pub missing_parents: BTreeSet<String>,
    /// Mesh components seen, by kind (before any drop).
    pub components_seen: BTreeMap<&'static str, u64>,
    /// Components of other classes the levels hold, by class (not placed).
    pub other_components: BTreeMap<String, u64>,
    /// Components attached to the actor root because nothing said otherwise.
    pub defaulted_to_root: u64,
    /// Placements whose matrix shears (kept as the closest rotation and scale).
    pub sheared: u64,
    /// Streaming levels that carry a transform (not applied).
    pub level_transforms: u64,
    /// Every override material package a placement names.
    pub override_materials: BTreeSet<String>,
}

const MAX_DEPTH: usize = 64;
const MAX_CHAIN: usize = 16;
/// Axis dot products above this count as shear.
pub const SHEAR_TOLERANCE: f64 = 1e-3;

fn bump(map: &mut BTreeMap<&'static str, u64>, key: &'static str) {
    *map.entry(key).or_default() += 1;
}

/// The Blueprint classes of an actor, child first.
fn class_chain<'a>(
    package: &str,
    blueprints: &'a BTreeMap<String, Blueprint>,
) -> Option<Vec<&'a Blueprint>> {
    let mut chain = Vec::new();
    let mut current = Some(package.to_string());
    while let Some(name) = current {
        if chain.len() >= MAX_CHAIN {
            break;
        }
        // The class itself must be known; a parent that is not simply adds
        // nothing (its defaults are then missing, which the counts show).
        let Some(bp) = blueprints.get(&name) else {
            break;
        };
        chain.push(bp);
        current = bp.parent.clone();
    }
    (!chain.is_empty()).then_some(chain)
}

fn template<'a>(chain: &[&'a Blueprint], name: &str) -> Vec<&'a Template> {
    chain
        .iter()
        .filter_map(|bp| bp.templates.get(name))
        .collect()
}

struct Scope<'a> {
    level: &'a Level,
    chain: HashMap<usize, Option<Vec<&'a Blueprint>>>,
    blueprints: &'a BTreeMap<String, Blueprint>,
    denied: &'a BTreeSet<String>,
    world: HashMap<usize, Result<Xf, &'static str>>,
    defaulted: u64,
}

impl<'a> Scope<'a> {
    fn chain_of(&mut self, actor: usize) -> Option<Vec<&'a Blueprint>> {
        let package = self.level.actors.get(&actor)?.blueprint.clone()?;
        let blueprints = self.blueprints;
        self.chain
            .entry(actor)
            .or_insert_with(|| class_chain(&package, blueprints))
            .clone()
    }

    /// The component with its template defaults filled in.
    fn merged(&mut self, comp: &Component) -> (Component, Vec<&'a Template>) {
        let templates = self
            .chain_of(comp.outer)
            .map(|chain| template(&chain, &comp.name))
            .unwrap_or_default();
        let mut merged = comp.clone();
        for t in &templates {
            comp_props_merge(&mut merged.props, &t.props);
        }
        (merged, templates)
    }

    fn local(&self, props: &crate::level::CompProps) -> Xf {
        Xf::from_trs(
            props.location.unwrap_or([0.0; 3]),
            props.rotation.unwrap_or([0.0; 3]),
            props.scale.unwrap_or([1.0; 3]),
        )
    }

    /// The parent of a component: an explicit `AttachParent`, else the
    /// attachment its template or the construction script names, else the root
    /// of the actor.
    fn parent_of(
        &mut self,
        comp: &Component,
        templates: &[&Template],
    ) -> Result<Option<usize>, &'static str> {
        if let Some(parent) = comp.props.attach_parent {
            let parent = usize::try_from(parent).map_err(|_| "attach_outside_level")?;
            return if self.level.components.contains_key(&parent) {
                Ok(Some(parent))
            } else {
                Err("attach_outside_level")
            };
        }
        let actor = self.level.actors.get(&comp.outer);
        let named = |scope: &Self, name: &str| {
            scope
                .level
                .components
                .values()
                .find(|c| c.outer == comp.outer && c.name == name)
                .map(|c| c.export)
        };
        if let Some(name) = templates.iter().find_map(|t| t.attach_name.as_deref())
            && let Some(found) = named(self, name)
        {
            return Ok(Some(found));
        }
        if let Some(chain) = self.chain_of(comp.outer)
            && let Some(name) = chain
                .iter()
                .find_map(|bp| bp.scs_parent.get(&comp.name))
                .map(String::as_str)
            && let Some(found) = named(self, name)
        {
            return Ok(Some(found));
        }
        match actor.and_then(|a| a.root) {
            Some(root) if root != comp.export && self.level.components.contains_key(&root) => {
                self.defaulted += 1;
                Ok(Some(root))
            }
            _ => Ok(None),
        }
    }

    fn world_of(&mut self, export: usize, depth: usize) -> Result<Xf, &'static str> {
        if let Some(done) = self.world.get(&export) {
            return *done;
        }
        if depth > MAX_DEPTH {
            return Err("attach_cycle");
        }
        let result = (|| {
            let comp = self
                .level
                .components
                .get(&export)
                .ok_or("attach_outside_level")?
                .clone();
            let (merged, templates) = self.merged(&comp);
            let local = self.local(&merged.props);
            match self.parent_of(&comp, &templates)? {
                None => Ok(local),
                Some(parent) => {
                    let parent_world = self.world_of(parent, depth + 1)?;
                    Ok(local.then(&parent_world))
                }
            }
        })();
        self.world.insert(export, result);
        result
    }
}

/// Resolves every level into placements, in a fixed order: levels by package,
/// then components by export index, then instances in stored order.
pub fn resolve(
    levels: &BTreeMap<String, Level>,
    blueprints: &BTreeMap<String, Blueprint>,
    denied: &BTreeSet<String>,
) -> Resolved {
    let mut out = Resolved {
        levels: levels.keys().cloned().collect(),
        ..Resolved::default()
    };
    for (li, (_, level)) in levels.iter().enumerate() {
        out.level_transforms += level.level_transforms;
        out.skips
            .entry("unreadable_export")
            .and_modify(|n| *n += level.unreadable)
            .or_insert(level.unreadable);
        for (class, n) in &level.other_components {
            *out.other_components.entry(class.clone()).or_default() += n;
        }
        for actor in level.actors.values() {
            let mut next = actor.blueprint.clone();
            for _ in 0..MAX_CHAIN {
                let Some(name) = next.take() else { break };
                match blueprints.get(&name) {
                    Some(bp) => next = bp.parent.clone(),
                    None if &name != actor.blueprint.as_ref().unwrap_or(&name) => {
                        out.missing_parents.insert(name);
                    }
                    None => {}
                }
            }
        }
        let mut scope = Scope {
            level,
            chain: HashMap::new(),
            blueprints,
            denied,
            world: HashMap::new(),
            defaulted: 0,
        };
        for comp in level.components.values() {
            if !crate::level::is_mesh_class(&comp.class) {
                continue;
            }
            place_component(&mut scope, comp, li, &mut out);
        }
        out.defaulted_to_root += scope.defaulted;
    }
    out.skips.retain(|_, n| *n > 0);
    out
}

fn place_component(scope: &mut Scope<'_>, comp: &Component, li: usize, out: &mut Resolved) {
    let Some(actor) = scope.level.actors.get(&comp.outer) else {
        bump(&mut out.skips, "component_without_actor");
        return;
    };
    let kind = if actor.blueprint.is_some() {
        Kind::Blueprint
    } else if actor.class == "InstancedFoliageActor" || comp.class.starts_with("Foliage") {
        Kind::Foliage
    } else if crate::level::is_instanced_class(&comp.class) {
        Kind::Instanced
    } else {
        Kind::StaticActor
    };
    *out.components_seen.entry(kind.key()).or_default() += 1;
    if actor.class.contains("LODActor") {
        bump(&mut out.skips, "hlod_proxy");
        return;
    }
    if let Some(package) = &actor.blueprint
        && scope.chain_of(comp.outer).is_none()
    {
        bump(
            &mut out.skips,
            if scope.denied.contains(package) {
                "blueprint_denied"
            } else {
                "blueprint_not_found"
            },
        );
        *out.missing_blueprints.entry(package.clone()).or_default() += 1;
        return;
    }
    let (merged, _) = scope.merged(comp);
    let mesh = match &merged.props.mesh {
        MeshRef::Game(package) => package.clone(),
        MeshRef::Other => {
            bump(&mut out.skips, "engine_mesh");
            return;
        }
        MeshRef::Absent | MeshRef::Null => {
            bump(&mut out.skips, "no_mesh");
            *out.no_mesh_actors.entry(actor.class.clone()).or_default() += 1;
            return;
        }
    };
    let world = match scope.world_of(comp.export, 0) {
        Ok(world) => world,
        Err(reason) => {
            bump(&mut out.skips, reason);
            return;
        }
    };
    let materials = merged.props.override_materials.clone().unwrap_or_default();
    let emit = |xf: Xf, out: &mut Resolved| match xf.project() {
        Ok(projected)
            if projected
                .scale
                .iter()
                .any(|v| v.abs() > MAX_SCALE || v.abs() < 1.0 / MAX_SCALE) =>
        {
            // A sky dome or a placeholder, not something that stands in the map.
            bump(&mut out.skips, "scale_out_of_range");
        }
        Ok(projected) => {
            if projected.shear > SHEAR_TOLERANCE {
                out.sheared += 1;
            }
            out.override_materials
                .extend(materials.iter().flatten().cloned());
            out.placements.push(Placement {
                level: li,
                kind,
                mesh: mesh.clone(),
                transform: projected,
                materials: materials.clone(),
            });
        }
        Err(_) => bump(&mut out.skips, "bad_transform"),
    };
    match &comp.instances {
        Instances::None => emit(world, out),
        Instances::Unreadable(reason) => bump(&mut out.skips, reason),
        Instances::Matrices(instances) if instances.is_empty() => {
            // A Blueprint fills these when it is spawned (a spline, a row).
            bump(
                &mut out.skips,
                if kind == Kind::Blueprint {
                    "generated_by_construction_script"
                } else {
                    "instanced_without_instances"
                },
            );
        }
        Instances::Matrices(instances) => {
            for instance in instances {
                emit(instance.then(&world), out);
            }
        }
    }
}
