//! 主机推进回合时钟、判定接触和胶水，并同步经过物理求解的结果。

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_replicon::prelude::*;

use crate::{
    character::{CharacterIntent, CharacterSpeedScale},
    first_person::{FirstPersonCamera, MouseLookState},
    game_flow::{AppState, FixedGameplaySystems},
    physics::GamePhysicsLayer,
};

use super::{
    CHASE_SECONDS, GLUE_USES, GluePose, PlayerInput, PlayerPose, PvpPhase, PvpRole, RoundSnapshot,
    session::{RoundClock, Seat, Session},
    view::{LocalPlayer, LocalRound, RoundPiece},
};

pub(super) const GLUE_RADIUS_M: f32 = 1.0;
const GLUE_SPEED_SCALE: f32 = 0.45;
const GLUE_THROW_SPEED_MPS: f32 = 9.0;
const GLUE_GRAVITY_MPS2: f32 = 12.0;
const GLUE_HAND_HEIGHT_M: f32 = 1.45;
const GLUE_MAX_FLIGHT_S: f32 = 4.0;
const SOLE_TOLERANCE_M: f32 = 0.20;
const INPUT_TIMEOUT_S: f64 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, SystemSet)]
pub(super) enum RoundSystems {
    Spawn,
    Controls,
    Glue,
}

#[derive(Resource, Default)]
struct RemoteInput {
    latest: Option<PlayerInput>,
    received_at: f64,
    used_round: Option<u32>,
    used_jumps: u32,
    used_throws: u32,
}

#[derive(Component)]
struct GlueId {
    index: usize,
}

#[derive(Component)]
struct GlueFlight {
    velocity: Vec3,
    remaining: f32,
}

#[derive(Component)]
struct GluePatch {
    normal: Vec3,
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<RemoteInput>()
        .add_systems(OnEnter(AppState::MainMenu), clear_remote_input)
        .configure_sets(
            FixedUpdate,
            (
                RoundSystems::Spawn,
                RoundSystems::Controls,
                RoundSystems::Glue,
            )
                .chain()
                .before(FixedGameplaySystems::Facing),
        )
        .add_systems(PreUpdate, receive_input.after(ServerSystems::Receive))
        .add_systems(
            FixedUpdate,
            apply_controls
                .in_set(RoundSystems::Controls)
                .run_if(host_running),
        )
        .add_systems(
            FixedUpdate,
            (move_glue, apply_glue_speed)
                .chain()
                .in_set(RoundSystems::Glue)
                .run_if(host_running),
        )
        .add_systems(
            FixedPostUpdate,
            publish_round
                .after(PhysicsSystems::Writeback)
                .run_if(host_running),
        );
}

fn clear_remote_input(mut input: ResMut<RemoteInput>) {
    *input = RemoteInput::default();
}

fn host_running(session: Res<Session>, state: Res<State<AppState>>) -> bool {
    session.seat == Seat::Host && *state.get() == AppState::Running
}

fn receive_input(
    mut messages: MessageReader<FromClient<PlayerInput>>,
    session: Res<Session>,
    round: Query<&RoundSnapshot, With<RoundClock>>,
    peers: Query<Entity, With<AuthorizedClient>>,
    time: Res<Time<Real>>,
    mut input: ResMut<RemoteInput>,
) {
    for event in messages.read() {
        if session.seat != Seat::Host {
            continue;
        }
        let (Ok(round), Ok(peer)) = (round.single(), peers.single()) else {
            continue;
        };
        let message = event.message;
        if !matches!(round.phase, PvpPhase::Preparing | PvpPhase::Chasing)
            || event.client_id.entity() != Some(peer)
            || message.round != round.id
            || !message.movement.iter().all(|value| value.is_finite())
            || !message.yaw.is_finite()
            || !message.pitch.is_finite()
            || input.latest.is_some_and(|current| {
                current.round == message.round
                    && !sequence_is_newer(message.sequence, current.sequence)
            })
        {
            continue;
        }
        input.latest = Some(message);
        input.received_at = time.elapsed_secs_f64();
    }
}

fn sequence_is_newer(candidate: u32, latest: u32) -> bool {
    let difference = candidate.wrapping_sub(latest);
    difference != 0 && difference < (1 << 31)
}

fn apply_controls(
    mut commands: Commands,
    mut snapshots: Query<&mut RoundSnapshot, With<RoundClock>>,
    time: Res<Time<Real>>,
    mut local: ResMut<LocalRound>,
    mut remote: ResMut<RemoteInput>,
    camera: Query<(&FirstPersonCamera, &MouseLookState)>,
    mut players: Query<(
        Entity,
        &PvpRole,
        &RigidBody,
        &Position,
        &mut Rotation,
        &mut Transform,
        &mut CharacterIntent,
        Has<LocalPlayer>,
    )>,
) {
    let Ok(mut round) = snapshots.single_mut() else {
        return;
    };
    if local.id != Some(round.id) {
        return;
    }

    let latest = remote.latest.filter(|input| {
        input.round == round.id && time.elapsed_secs_f64() - remote.received_at <= INPUT_TIMEOUT_S
    });
    if remote.used_round != Some(round.id) {
        remote.used_round = Some(round.id);
        remote.used_jumps = 0;
        remote.used_throws = 0;
    }
    let (remote_jump, remote_throw) = if let Some(input) = latest {
        let actions = (
            sequence_is_newer(input.jumps, remote.used_jumps),
            sequence_is_newer(input.throws, remote.used_throws),
        );
        if actions.0 {
            remote.used_jumps = input.jumps;
        }
        if actions.1 {
            remote.used_throws = input.throws;
        }
        actions
    } else {
        (false, false)
    };
    let local_throw = std::mem::take(&mut local.throw_pending);

    for (entity, role, body, feet, mut rotation, mut transform, mut intent, is_local) in
        &mut players
    {
        if *role == PvpRole::Catcher
            && round.phase == PvpPhase::Chasing
            && *body == RigidBody::Kinematic
        {
            commands.entity(entity).insert(RigidBody::Dynamic);
        }
        if !round.phase.allows_input(*role) {
            *intent = CharacterIntent::default();
            continue;
        }
        let aim = if is_local {
            if let Ok((camera, capture)) = camera.single()
                && capture.is_captured()
            {
                local_throw.then(|| camera.angles())
            } else {
                *intent = CharacterIntent::default();
                None
            }
        } else if let Some(input) = latest {
            intent.movement = Vec2::from_array(input.movement.map(|axis| axis.clamp(-1.0, 1.0)));
            intent.jump_pending = remote_jump;
            let yaw = input.yaw.rem_euclid(std::f32::consts::TAU);
            let facing = Quat::from_rotation_y(yaw);
            transform.rotation = facing;
            rotation.0 = facing;
            remote_throw.then(|| (yaw, input.pitch.clamp(-1.49, 1.49)))
        } else {
            *intent = CharacterIntent::default();
            None
        };
        if *role == PvpRole::Hider
            && round.glue_left > 0
            && let Some((yaw, pitch)) = aim
        {
            let direction =
                Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch) * Vec3::NEG_Z;
            let index = GLUE_USES - usize::from(round.glue_left);
            round.glue_left -= 1;
            commands.spawn((
                Name::new("Thrown glue"),
                RoundPiece,
                DespawnOnEnter(AppState::MainMenu),
                GlueId { index },
                GlueFlight {
                    velocity: direction * GLUE_THROW_SPEED_MPS,
                    remaining: GLUE_MAX_FLIGHT_S,
                },
                Transform::from_translation(feet.0 + Vec3::Y * GLUE_HAND_HEIGHT_M),
            ));
            info!(target: "demo::multiplayer", round = round.id, ?entity, index,
                remaining = round.glue_left, reason = "glue_thrown", "Hider threw glue");
        }
    }
}

fn move_glue(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    snapshots: Query<&RoundSnapshot, With<RoundClock>>,
    spatial: SpatialQuery,
    mut projectiles: Query<(Entity, &mut GlueFlight, &mut Transform)>,
) {
    if !snapshots
        .single()
        .is_ok_and(|round| matches!(round.phase, PvpPhase::Preparing | PvpPhase::Chasing))
    {
        return;
    }
    let dt = time.delta_secs();
    let filter = SpatialQueryFilter::from_mask(GamePhysicsLayer::World);
    for (entity, mut flight, mut transform) in &mut projectiles {
        flight.remaining -= dt;
        if flight.remaining <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        flight.velocity.y -= GLUE_GRAVITY_MPS2 * dt;
        let step = flight.velocity * dt;
        let Ok(direction) = Dir3::new(step) else {
            continue;
        };
        let Some(hit) = spatial.cast_ray(
            transform.translation,
            direction,
            step.length(),
            false,
            &filter,
        ) else {
            transform.translation += step;
            continue;
        };
        let point = transform.translation + direction * hit.distance;
        let (landed, normal) = if hit.normal.y >= 0.65 {
            (point, hit.normal)
        } else {
            // 墙面命中后沿墙落到支撑面，避免胶水贴在竖直表面。
            let start = point + hit.normal * 0.03;
            let Some(floor) = spatial.cast_ray(start, Dir3::NEG_Y, 18.0, false, &filter) else {
                commands.entity(entity).despawn();
                continue;
            };
            if floor.normal.y < 0.65 {
                commands.entity(entity).despawn();
                continue;
            }
            (start - Vec3::Y * floor.distance, floor.normal)
        };
        transform.translation = landed;
        commands
            .entity(entity)
            .remove::<GlueFlight>()
            .insert(GluePatch { normal });
        info!(target: "demo::multiplayer", ?entity, ?landed, reason = "glue_landed", "Glue formed a slowing patch");
    }
}

fn apply_glue_speed(
    patches: Query<(&Transform, &GluePatch)>,
    mut players: Query<(Entity, &Position, &mut CharacterSpeedScale), With<PvpRole>>,
) {
    for (entity, feet, mut speed) in &mut players {
        let slowed = patches.iter().any(|(patch, normal)| {
            let offset = feet.0 - patch.translation;
            let height = offset.dot(normal.normal);
            height.abs() <= SOLE_TOLERANCE_M
                && (offset - normal.normal * height).length_squared() <= GLUE_RADIUS_M.powi(2)
        });
        let factor = if slowed { GLUE_SPEED_SCALE } else { 1.0 };
        if speed.factor != factor {
            info!(target: "demo::multiplayer", ?entity, before = speed.factor, after = factor,
                reason = "glue_contact_changed", "PvP movement scale changed");
            speed.factor = factor;
        }
    }
}

fn publish_round(
    time: Res<Time<Fixed>>,
    mut rounds: Query<(&mut RoundSnapshot, &mut RoundClock)>,
    local: Res<LocalRound>,
    players: Query<(Entity, &PvpRole, &Position, &Rotation)>,
    glue: Query<(&GlueId, &Transform, Option<&GluePatch>)>,
    collisions: Collisions,
) {
    let Ok((mut snapshot, mut clock)) = rounds.single_mut() else {
        return;
    };
    if local.id != Some(snapshot.id)
        || !matches!(snapshot.phase, PvpPhase::Preparing | PvpPhase::Chasing)
    {
        return;
    }
    let mut next = (*snapshot).clone();
    let mut actors = [None; 2];
    for (entity, role, position, rotation) in &players {
        actors[role.index()] = Some(entity);
        next.poses[role.index()] = PlayerPose {
            feet: position.0.to_array(),
            yaw: rotation.0.to_euler(EulerRot::YXZ).0,
        };
    }
    let [Some(catcher), Some(hider)] = actors else {
        return;
    };
    next.glue = [GluePose::Empty; GLUE_USES];
    for (id, transform, patch) in &glue {
        let point = transform.translation.to_array();
        next.glue[id.index] = match patch {
            Some(patch) => GluePose::Patch {
                point,
                normal: patch.normal.to_array(),
            },
            None => GluePose::Flight { point },
        };
    }

    clock.seconds = (clock.seconds - time.delta_secs()).max(0.0);
    next.seconds_left = clock.seconds.ceil() as u16;
    if next.phase == PvpPhase::Preparing && clock.seconds == 0.0 {
        next.phase = PvpPhase::Chasing;
        clock.seconds = f32::from(CHASE_SECONDS);
        next.seconds_left = CHASE_SECONDS;
        info!(target: "demo::multiplayer", round = next.id, reason = "preparation_elapsed", "PvP chase started");
    } else if next.phase == PvpPhase::Chasing {
        let contact = collisions
            .get(catcher, hider)
            .is_some_and(ContactPair::is_touching);
        let winner = if contact {
            Some(PvpRole::Catcher)
        } else if clock.seconds == 0.0 {
            Some(PvpRole::Hider)
        } else {
            None
        };
        if let Some(winner) = winner {
            next.phase = PvpPhase::Finished;
            next.winner = Some(winner);
            info!(target: "demo::multiplayer", round = next.id, ?winner,
                reason = if contact { "caught" } else { "chase_elapsed" }, "PvP round ended");
        }
    }
    snapshot.set_if_neq(next);
}
