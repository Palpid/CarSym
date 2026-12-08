//! The Rapier scene behind a [`crate::Simulation`].

use std::collections::{BTreeMap, BTreeSet};

use rapier3d_f64::control::DynamicRayCastVehicleController;
use rapier3d_f64::na::Unit;
use rapier3d_f64::prelude::*;
use sim_core::{
    BodyState, Collision, CollisionTarget, Dynamics, DynamicsStep, EntityId, EntitySnapshot,
    Timestep,
};

use crate::vehicle::{apply_control, new_controller, pose, state};
use crate::{GRAVITY, Scene, VehicleSpec};

/// A contact is a collision once the shapes are this close, in metres. The
/// solver also holds speculative contacts further out, which are not collisions.
const TOUCH_DISTANCE: f64 = 0.01;

/// Obstacles and the ground carry their identity in `Collider::user_data`.
const GROUND_TAG: u128 = u128::MAX;
const ACTOR_TAG: u128 = 1 << 64;

pub(crate) struct Engine {
    spec: VehicleSpec,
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
        for (index, obstacle) in scene.obstacles.iter().enumerate() {
            let [x, y, z] = obstacle.half_extents;
            let orientation = sim_core::Orientation::from_yaw(obstacle.yaw);
            colliders.insert(
                ColliderBuilder::cuboid(x, y, z)
                    .position(pose(obstacle.center, orientation))
                    .user_data(index as u128),
            );
        }
        Self {
            spec,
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

    /// Contacts involving a vehicle, as seen after the last pipeline step.
    fn contacts(&self) -> BTreeSet<Collision> {
        self.narrow_phase
            .contact_pairs()
            .filter(|pair| {
                pair.has_any_active_contact()
                    && pair
                        .manifolds()
                        .iter()
                        .flat_map(|manifold| &manifold.points)
                        .any(|point| point.dist <= TOUCH_DISTANCE)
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
        let parameters = IntegrationParameters {
            dt,
            ..IntegrationParameters::default()
        };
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

        let touching = self.contacts();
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
