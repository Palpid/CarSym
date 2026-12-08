//! The Rapier scene behind a [`crate::Simulation`].

use std::collections::{BTreeMap, BTreeSet};

use rapier3d_f64::control::DynamicRayCastVehicleController;
use rapier3d_f64::na::Unit;
use rapier3d_f64::parry::query::intersection_test;
use rapier3d_f64::prelude::*;
use sim_core::{
    BodyState, Collision, CollisionTarget, Dynamics, DynamicsStep, EntityId, EntitySnapshot,
    SimError, Timestep,
};

use crate::vehicle::{apply_control, new_controller, pose, state};
use crate::{GRAVITY, Scene, VehicleSpec};

/// A contact is a collision once the shapes are this close, in metres, or once
/// the solver has pushed them apart. The other speculative contacts it holds
/// further out are not collisions.
const TOUCH_DISTANCE: f64 = 0.01;

/// Most that two vehicles may approach each other in one collision substep, as a
/// share of the thinnest half extent of the chassis. Rapier's continuous
/// collision detection never sweeps one `ccd_enabled` body against another, so
/// this subdivision is what keeps vehicles solid.
const APPROACH_PER_SUBSTEP: f64 = 0.5;

/// Most collision substeps in one tick. With the default chassis it covers an
/// approach of 25.6 m per tick; the tests go up to 300 m/s of closing speed.
const MAX_SUBSTEPS: u32 = 128;

/// Obstacles and the ground carry their identity in `Collider::user_data`.
const GROUND_TAG: u128 = u128::MAX;
const ACTOR_TAG: u128 = 1 << 64;

pub(crate) struct Engine {
    spec: VehicleSpec,
    /// The boxes of the scene, in its order, to check spawns against.
    obstacles: Vec<(Pose, Cuboid)>,
    pipeline: PhysicsPipeline,
    islands: IslandManager,
    broad_phase: BroadPhaseBvh,
    narrow_phase: NarrowPhase,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    impulse_joints: ImpulseJointSet,
    multibody_joints: MultibodyJointSet,
    soft_bodies: SoftBodySet,
    ccd: CCDSolver,
    /// Ordered, so that vehicles are always updated in id order.
    vehicles: BTreeMap<EntityId, DynamicRayCastVehicleController>,
    /// Contacts present after the previous step.
    touching: BTreeSet<Collision>,
}

impl Engine {
    /// `spec` and `scene` must already be validated.
    pub(crate) fn new(spec: VehicleSpec, scene: &Scene) -> Self {
        let mut colliders = ColliderSet::new();
        colliders.insert(
            ColliderBuilder::halfspace(Unit::new_unchecked(Vector::Z)).user_data(GROUND_TAG),
        );
        let mut obstacles = Vec::new();
        for (index, obstacle) in scene.obstacles.iter().enumerate() {
            let [x, y, z] = obstacle.half_extents;
            let orientation = sim_core::Orientation::from_yaw(obstacle.yaw);
            let position = pose(obstacle.center, orientation);
            obstacles.push((position, Cuboid::new(Vector::new(x, y, z))));
            colliders.insert(
                ColliderBuilder::cuboid(x, y, z)
                    .position(position)
                    .user_data(index as u128),
            );
        }
        Self {
            spec,
            obstacles,
            pipeline: PhysicsPipeline::new(),
            islands: IslandManager::new(),
            broad_phase: BroadPhaseBvh::new(),
            narrow_phase: NarrowPhase::new(),
            bodies: RigidBodySet::new(),
            colliders,
            impulse_joints: ImpulseJointSet::new(),
            multibody_joints: MultibodyJointSet::new(),
            soft_bodies: SoftBodySet::new(),
            ccd: CCDSolver::new(),
            vehicles: BTreeMap::new(),
            touching: BTreeSet::new(),
        }
    }

    /// Refuses a pose where the chassis would not fit: with its wheels buried
    /// deeper than the suspension travels, or overlapping an obstacle or one of
    /// `others`.
    pub(crate) fn check_spawn(
        &self,
        at: sim_core::Pose,
        others: &[EntitySnapshot],
    ) -> Result<(), SimError> {
        let spec = &self.spec;
        let compressed = spec.suspension_rest_length - spec.max_suspension_travel
            + spec.wheel_radius
            - spec.mount_height;
        let min_z = compressed.max(spec.chassis_half_extents[2]);
        if at.z < min_z {
            return Err(SimError::SpawnBelowGround { z: at.z, min_z });
        }
        let chassis = Cuboid::new(Vector::from_array(spec.chassis_half_extents));
        let here = pose([at.x, at.y, at.z], sim_core::Orientation::from_yaw(at.yaw));
        // A pair of boxes is always a supported query.
        let overlaps = |position: &Pose, shape: &Cuboid| {
            intersection_test(&here, &chassis, position, shape)
                .map_or(true, |found| found.intersecting)
        };
        let obstacle = self
            .obstacles
            .iter()
            .position(|(position, shape)| overlaps(position, shape));
        if let Some(index) = obstacle {
            let other = CollisionTarget::Obstacle {
                index: index as u32,
            };
            return Err(SimError::SpawnOverlaps { other });
        }
        let actor = others.iter().find(|actor| {
            let position = [actor.pose.x, actor.pose.y, actor.pose.z];
            overlaps(&pose(position, actor.orientation), &chassis)
        });
        match actor {
            Some(actor) => Err(SimError::SpawnOverlaps {
                other: CollisionTarget::Actor { actor_id: actor.id },
            }),
            None => Ok(()),
        }
    }

    /// Creates and removes bodies so that they match the living actors.
    fn sync(&mut self, actors: &[EntitySnapshot]) {
        let alive: BTreeSet<EntityId> = actors.iter().map(|actor| actor.id).collect();
        let gone: Vec<EntityId> = self
            .vehicles
            .keys()
            .filter(|id| !alive.contains(id))
            .copied()
            .collect();
        for id in gone {
            if let Some(vehicle) = self.vehicles.remove(&id) {
                self.bodies.remove(
                    vehicle.chassis,
                    &mut self.islands,
                    &mut self.colliders,
                    &mut self.impulse_joints,
                    &mut self.multibody_joints,
                    &mut self.soft_bodies,
                    true,
                );
            }
        }
        for actor in actors {
            if self.vehicles.contains_key(&actor.id) {
                continue;
            }
            let position = [actor.pose.x, actor.pose.y, actor.pose.z];
            let body = RigidBodyBuilder::dynamic()
                .pose(pose(position, actor.orientation))
                .can_sleep(false)
                .ccd_enabled(true);
            let chassis = self.bodies.insert(body);
            let [x, y, z] = self.spec.chassis_half_extents;
            let collider = ColliderBuilder::cuboid(x, y, z)
                .mass(self.spec.mass_kg)
                .user_data(ACTOR_TAG | u128::from(actor.id.0));
            self.colliders
                .insert_with_parent(collider, chassis, &mut self.bodies);
            self.vehicles
                .insert(actor.id, new_controller(chassis, &self.spec));
        }
    }

    /// The suspension, drive and tyre impulses of every vehicle for this step.
    fn drive(&mut self, actors: &[EntitySnapshot], dt: f64) {
        for actor in actors {
            let Some(vehicle) = self.vehicles.get_mut(&actor.id) else {
                continue;
            };
            let body = &self.bodies[vehicle.chassis];
            let forward_speed = body.linvel().dot(*body.rotation() * Vector::X);
            apply_control(vehicle, &self.spec, actor.control, forward_speed, dt);
            let filter = QueryFilter::default().exclude_rigid_body(vehicle.chassis);
            let queries = self.broad_phase.as_query_pipeline_mut(
                self.narrow_phase.query_dispatcher(),
                &mut self.bodies,
                &mut self.colliders,
                filter,
            );
            vehicle.update_vehicle(dt, queries);
            // Gravity goes in the same way as the suspension that balances it:
            // once per step, and after the controller has read the velocities.
            // With Rapier integrating it per solver substep instead, a parked
            // car reads -0.375 * g * dt of vertical velocity and rides high.
            let weight = Vector::new(0.0, 0.0, -GRAVITY * self.spec.mass_kg * dt);
            self.bodies[vehicle.chassis].apply_impulse(weight, true);
        }
    }

    /// Into how many parts the collision step of this tick must be split: more
    /// than one only while two vehicles that can reach each other approach fast.
    fn substeps(&self, dt: f64) -> u32 {
        let half = Vector::from_array(self.spec.chassis_half_extents);
        let radius = half.length();
        let per_substep = APPROACH_PER_SUBSTEP * half.min_element();
        let states: Vec<(Vector, Vector, f64)> = self
            .vehicles
            .values()
            .map(|vehicle| {
                let body = &self.bodies[vehicle.chassis];
                let spin = body.angvel().length() * radius;
                (body.translation(), body.linvel(), spin)
            })
            .collect();
        let mut approach: f64 = 0.0;
        for (index, &(position, velocity, spin)) in states.iter().enumerate() {
            for &(other_position, other_velocity, other_spin) in &states[index + 1..] {
                // Fastest that two surface points can close in, over this tick.
                let travel = ((velocity - other_velocity).length() + spin + other_spin) * dt;
                if (position - other_position).length() <= 2.0 * radius + travel {
                    approach = approach.max(travel);
                }
            }
        }
        // A float to integer conversion saturates, and NaN becomes zero.
        ((approach / per_substep).ceil() as u32).clamp(1, MAX_SUBSTEPS)
    }

    /// Contacts involving a vehicle, as seen after the last pipeline step.
    fn contacts(&self) -> BTreeSet<Collision> {
        self.narrow_phase
            .contact_pairs()
            .filter(|pair| {
                // A glancing or fast hit can be solved while the shapes are
                // still apart: then only the impulse shows it.
                pair.has_any_active_contact()
                    && (pair.total_impulse_magnitude() > 0.0
                        || pair
                            .manifolds()
                            .iter()
                            .flat_map(|manifold| &manifold.points)
                            .any(|point| point.dist <= TOUCH_DISTANCE))
            })
            .filter_map(|pair| {
                let target = |handle: ColliderHandle| target(self.colliders[handle].user_data);
                match (target(pair.collider1), target(pair.collider2)) {
                    (
                        CollisionTarget::Actor { actor_id: a },
                        CollisionTarget::Actor { actor_id: b },
                    ) => Some(Collision {
                        actor_id: a.min(b),
                        other: CollisionTarget::Actor { actor_id: a.max(b) },
                    }),
                    (CollisionTarget::Actor { actor_id }, other)
                    | (other, CollisionTarget::Actor { actor_id }) => {
                        Some(Collision { actor_id, other })
                    }
                    _ => None,
                }
            })
            .collect()
    }
}

fn target(user_data: u128) -> CollisionTarget {
    if user_data == GROUND_TAG {
        CollisionTarget::Ground
    } else if user_data & ACTOR_TAG != 0 {
        CollisionTarget::Actor {
            // The low 64 bits are the id.
            actor_id: EntityId(user_data as u64),
        }
    } else {
        CollisionTarget::Obstacle {
            index: user_data as u32,
        }
    }
}

impl Dynamics for Engine {
    fn step(&mut self, timestep: Timestep, actors: &[EntitySnapshot]) -> DynamicsStep {
        let dt = timestep.seconds();
        self.sync(actors);
        self.drive(actors, dt);
        // The vehicle impulses above are for the whole tick; only moving the
        // bodies and solving their contacts is subdivided.
        let substeps = self.substeps(dt);
        let parameters = IntegrationParameters {
            dt: dt / f64::from(substeps),
            ..IntegrationParameters::default()
        };
        let mut touching = BTreeSet::new();
        for _ in 0..substeps {
            self.pipeline.step(
                // Gravity is already applied, see `Engine::drive`.
                Vector::ZERO,
                &parameters,
                &mut self.islands,
                &mut self.broad_phase,
                &mut self.narrow_phase,
                &mut self.bodies,
                &mut self.colliders,
                &mut self.impulse_joints,
                &mut self.multibody_joints,
                &mut self.soft_bodies,
                &mut self.ccd,
                &(),
                &(),
            );
            // A contact can begin and end within one tick.
            touching.append(&mut self.contacts());
        }

        let collisions = touching.difference(&self.touching).copied().collect();
        self.touching = touching;

        let bodies = self
            .vehicles
            .iter()
            .map(|(&actor_id, vehicle)| {
                let (position, orientation, velocity) = state(&self.bodies[vehicle.chassis]);
                BodyState {
                    actor_id,
                    position,
                    orientation,
                    velocity,
                }
            })
            .collect();
        DynamicsStep { bodies, collisions }
    }
}
