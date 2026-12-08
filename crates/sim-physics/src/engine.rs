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

use crate::vehicle::{apply_control, mounts, new_controller, pose, state};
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

/// Highest a vehicle may be spawned above where it rests, in metres: the drop
/// is short enough that it lands on its wheels.
const MAX_SPAWN_DROP: f64 = 1.0;

/// How much of the bottom of the wheels is left out of the spawn overlap check,
/// so that the surface a vehicle stands on is not an overlap.
const SPAWN_CLEARANCE: f64 = 0.05;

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

    /// Refuses a pose where the vehicle would not stand: with its wheels buried
    /// deeper than the suspension travels, with the chassis or the wheels inside
    /// an obstacle or one of `others`, or without a surface close below every
    /// wheel.
    pub(crate) fn check_spawn(
        &self,
        at: sim_core::Pose,
        others: &[EntitySnapshot],
    ) -> Result<(), SimError> {
        let orientation = sim_core::Orientation::from_yaw(at.yaw);
        let here = pose([at.x, at.y, at.z], orientation);
        let min_z = self.lowest_mount_distance() - self.spec.mount_height;
        if at.z < min_z {
            return Err(SimError::SpawnBelowGround { z: at.z, min_z });
        }
        self.check_overlap(&here, others)?;
        self.check_support(&here, at.z)
    }

    /// How far below its mount the ground may be at the least: the suspension is
    /// then fully compressed, or the chassis touches.
    fn lowest_mount_distance(&self) -> f64 {
        let spec = &self.spec;
        let compressed =
            spec.suspension_rest_length - spec.max_suspension_travel + spec.wheel_radius;
        compressed.max(spec.chassis_half_extents[2] + spec.mount_height)
    }

    /// The box that holds the chassis and the wheels of a vehicle at `at`.
    fn envelope(&self, at: &Pose) -> (Pose, Cuboid) {
        let spec = &self.spec;
        let [half_x, half_y, half_z] = spec.chassis_half_extents;
        let bottom = (SPAWN_CLEARANCE - spec.rest_height()).min(-half_z);
        let half = Vector::new(
            half_x.max(spec.wheelbase / 2.0 + spec.wheel_radius),
            half_y.max(spec.track / 2.0),
            (half_z - bottom) / 2.0,
        );
        let centre = Vector::new(0.0, 0.0, (half_z + bottom) / 2.0);
        (*at * Pose::from_translation(centre), Cuboid::new(half))
    }

    fn check_overlap(&self, here: &Pose, others: &[EntitySnapshot]) -> Result<(), SimError> {
        let (position, shape) = self.envelope(here);
        // A pair of boxes is always a supported query.
        let overlaps = |other_position: &Pose, other: &Cuboid| {
            intersection_test(&position, &shape, other_position, other)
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
            let at = [actor.pose.x, actor.pose.y, actor.pose.z];
            let (position, shape) = self.envelope(&pose(at, actor.orientation));
            overlaps(&position, &shape)
        });
        match actor {
            Some(actor) => Err(SimError::SpawnOverlaps {
                other: CollisionTarget::Actor { actor_id: actor.id },
            }),
            None => Ok(()),
        }
    }

    /// Looks below every wheel for the ground or the top of an obstacle.
    fn check_support(&self, here: &Pose, z: f64) -> Result<(), SimError> {
        let spec = &self.spec;
        let lowest = self.lowest_mount_distance();
        let highest = spec.rest_height() + spec.mount_height + MAX_SPAWN_DROP;
        for mount in mounts(spec) {
            let down = here.rotation * -Vector::Z;
            let mount = *here * mount;
            let distance = self.distance_below(mount, down, highest);
            match distance {
                Some(distance) if distance < lowest => {
                    let min_z = z + (lowest - distance);
                    return Err(SimError::SpawnBelowGround { z, min_z });
                }
                Some(_) => {}
                None => {
                    return Err(SimError::SpawnUnsupported {
                        max_drop: MAX_SPAWN_DROP,
                    });
                }
            }
        }
        Ok(())
    }

    /// Distance from `mount` along `down` to the nearest static surface, at most
    /// `reach`. It looks from roof height, so a surface above the mount gives a
    /// negative distance.
    fn distance_below(&self, mount: Vector, down: Vector, reach: f64) -> Option<f64> {
        let lift = (self.spec.chassis_half_extents[2] - self.spec.mount_height).max(0.0);
        let ray = Ray::new(mount - down * lift, down);
        let max = lift + reach;
        // The ground is a plane at z = 0; a negative time is a surface above.
        let ground = (down.z < 0.0).then(|| -ray.origin.z / down.z);
        let obstacles = self
            .obstacles
            .iter()
            .filter_map(|(position, shape)| shape.cast_ray(position, &ray, max, true));
        ground
            .filter(|&time| time <= max)
            .into_iter()
            .chain(obstacles)
            .reduce(f64::min)
            .map(|time| time - lift)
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

/// Situations that a spawn check no longer lets anyone set up: the world is
/// stepped directly, without asking the engine whether a pose is acceptable.
#[cfg(test)]
mod tests {
    use sim_core::{Command, CommandOutcome, Event, Pose, World, WorldConfig};

    use super::*;

    const SECOND: u32 = 60;

    fn engine() -> (World, Engine) {
        let engine = Engine::new(VehicleSpec::default(), &Scene::default());
        (World::new(WorldConfig::new(1)), engine)
    }

    fn drop_from(world: &mut World, z: f64) -> EntityId {
        let pose = Pose {
            z,
            ..Pose::default()
        };
        match world.apply(Command::Spawn { pose }) {
            Ok(CommandOutcome::Spawned { actor_id }) => actor_id,
            other => panic!("{other:?}"),
        }
    }

    fn run(world: &mut World, engine: &mut Engine, ticks: u32) -> Vec<Event> {
        (0..ticks).flat_map(|_| world.step_with(engine)).collect()
    }

    fn height(world: &World, id: EntityId) -> f64 {
        let entities = world.entities();
        entities.iter().find(|e| e.id == id).unwrap().pose.z
    }

    #[test]
    fn a_hard_landing_reports_the_chassis_touching_the_ground() {
        let (mut world, mut engine) = engine();
        let id = drop_from(&mut world, 10.0);
        let events = run(&mut world, &mut engine, 5 * SECOND);
        assert!(events.iter().any(|event| matches!(
            event,
            Event::Collision { actor_id, other: CollisionTarget::Ground, .. } if *actor_id == id
        )));
        let rest = VehicleSpec::default().rest_height();
        assert!((height(&world, id) - rest).abs() < 0.05);
    }

    #[test]
    fn destroying_the_vehicle_under_another_leaves_no_stale_support() {
        let rest = VehicleSpec::default().rest_height();
        let (mut world, mut engine) = engine();
        let below = drop_from(&mut world, rest);
        let above = drop_from(&mut world, rest + 1.6);
        run(&mut world, &mut engine, 2 * SECOND);
        assert!(height(&world, above) > rest + 0.5);
        world.apply(Command::Destroy { actor_id: below }).unwrap();
        run(&mut world, &mut engine, 3 * SECOND);
        let z = height(&world, above);
        assert!((z - rest).abs() < 0.05, "z {z}");
    }
}
