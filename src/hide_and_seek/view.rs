//! 场景装配、本机输入转发与同步后的地图呈现。

use avian3d::prelude::{Position, RigidBody};
use bevy::prelude::*;

use crate::{
    character::{Character, CharacterIntent, CharacterMotion, CharacterSpeedScale, character_body},
    first_person::{
        CameraTarget, CharacterVisual, ControlsCamera, FirstPersonCamera, MouseLookState, PlayerId,
        spawn_keyboard_controller,
    },
    game_flow::AppState,
    settings::PrototypeConfig,
};

use super::{
    GluePose, PlayerInput, PvpPhase, PvpRole, PvpStatus, RoundSnapshot, building,
    round::{GLUE_RADIUS_M, RoundSystems},
    session::{Seat, Session},
};

/// 重新开局时替换角色和临时物品，建筑继续使用原有场景。
#[derive(Clone, Component, Default)]
pub(super) struct RoundPiece;

/// 标记本机控制的角色，远端控制权按主机房间席位判定。
#[derive(Component)]
pub(super) struct LocalPlayer;

#[derive(Component)]
struct GlueVisual {
    index: usize,
}

#[derive(Resource, Default)]
pub(super) struct LocalRound {
    pub id: Option<u32>,
    pub throw_pending: bool,
    packet: PlayerInput,
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<LocalRound>()
        .add_systems(OnExit(AppState::MainMenu), spawn_level.run_if(pvp_in_round))
        .add_systems(OnEnter(AppState::MainMenu), reset_local_round)
        .add_systems(PreUpdate, read_throw.after(bevy::input::InputSystems))
        .add_systems(
            FixedUpdate,
            assemble_round
                .in_set(RoundSystems::Spawn)
                .run_if(in_state(AppState::Running)),
        )
        .add_systems(FixedUpdate, send_input.in_set(RoundSystems::Controls))
        .add_systems(Update, (apply_guest_poses, draw_glue));
}

fn pvp_in_round(status: Res<PvpStatus>) -> bool {
    status.active && status.phase != PvpPhase::Lobby
}

fn spawn_level(mut commands: Commands, assets: Res<AssetServer>) {
    building::spawn_building(&mut commands, &assets);
}

fn reset_local_round(mut local: ResMut<LocalRound>) {
    *local = LocalRound::default();
}

fn assemble_round(
    mut commands: Commands,
    snapshots: Query<&RoundSnapshot>,
    session: Res<Session>,
    mut local: ResMut<LocalRound>,
    old: Query<Entity, With<RoundPiece>>,
    config: Res<PrototypeConfig>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Ok(round) = snapshots.single() else {
        return;
    };
    if session.seat == Seat::Offline || round.phase == PvpPhase::Lobby || local.id == Some(round.id)
    {
        return;
    }
    for entity in &old {
        commands.entity(entity).despawn();
    }
    *local = LocalRound {
        id: Some(round.id),
        packet: PlayerInput {
            round: round.id,
            ..default()
        },
        ..default()
    };

    let is_host = session.seat == Seat::Host;
    let local_role = round.local_role(is_host);
    let visual_offset = Transform::from_xyz(0.0, config.character_height * 0.5, 0.0);
    let avatar = meshes.add(Capsule3d::new(
        config.character_radius,
        config.character_height - 2.0 * config.character_radius,
    ));
    for role in [PvpRole::Catcher, PvpRole::Hider] {
        let (name, color) = match role {
            PvpRole::Catcher => ("Catcher", Color::srgb(0.95, 0.34, 0.20)),
            PvpRole::Hider => ("Hider", Color::srgb(0.22, 0.75, 0.99)),
        };
        let material = materials.add(StandardMaterial {
            base_color: color,
            ..default()
        });
        let pose = round.poses[role.index()];
        let feet = Vec3::from_array(pose.feet);
        let character = commands
            .spawn_scene(bsn! {
                Name(name)
                RoundPiece
                DespawnOnEnter::<AppState>(AppState::MainMenu)
                Character
                CharacterIntent
                Transform::from_translation(feet)
                Visibility
                Children [
                    Name("PvP character visual")
                    CharacterVisual
                    Mesh3d({avatar.clone()})
                    MeshMaterial3d::<StandardMaterial>(material)
                    visual_offset
                ]
            })
            .insert(role)
            .id();
        if is_host {
            commands.entity(character).insert((
                character_body(&config),
                CharacterMotion::default(),
                CharacterSpeedScale::default(),
            ));
            if role == PvpRole::Catcher && round.phase == PvpPhase::Preparing {
                commands.entity(character).insert(RigidBody::Kinematic);
            }
        } else {
            // 客户端仅显示主机确认的运动，键鼠意图仍由现有控制者收集。
            commands.entity(character).insert(Position(feet));
        }
        if role == local_role {
            commands.entity(character).insert(LocalPlayer);
            spawn_local_rig(&mut commands, role, character, feet);
        }
    }

    let glue_mesh = meshes.add(Cylinder::new(GLUE_RADIUS_M, 0.025));
    let glue_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.82, 0.96, 0.18),
        emissive: LinearRgba::rgb(0.22, 0.30, 0.01),
        ..default()
    });
    for index in 0..super::GLUE_USES {
        commands.spawn((
            Name::new("Glue marker"),
            RoundPiece,
            DespawnOnEnter(AppState::MainMenu),
            GlueVisual { index },
            Mesh3d(glue_mesh.clone()),
            MeshMaterial3d(glue_material.clone()),
            Transform::default(),
            Visibility::Hidden,
        ));
    }
}

fn spawn_local_rig(commands: &mut Commands, role: PvpRole, character: Entity, feet: Vec3) {
    let view = FirstPersonCamera::default();
    let transform = view.transform(feet);
    let camera = commands
        .spawn_scene(bsn! {
            Name("PvP first-person camera")
            RoundPiece
            DespawnOnEnter::<AppState>(AppState::MainMenu)
            Camera3d
            IsDefaultUiCamera
            transform
        })
        .insert((view, CameraTarget { character }, MouseLookState::default()))
        .id();
    let controller = spawn_keyboard_controller(
        commands,
        PlayerId {
            id: role.index() as u64 + 1,
        },
        character,
    );
    commands.entity(controller).insert((
        RoundPiece,
        DespawnOnEnter(AppState::MainMenu),
        ControlsCamera { camera },
    ));
}

fn read_throw(
    keys: Res<ButtonInput<KeyCode>>,
    status: Res<PvpStatus>,
    local_camera: Query<&MouseLookState>,
    mut local: ResMut<LocalRound>,
) {
    if status.active
        && status.role == Some(PvpRole::Hider)
        && status.phase.allows_input(PvpRole::Hider)
        && keys.just_pressed(KeyCode::KeyQ)
        && local_camera.single().is_ok_and(MouseLookState::is_captured)
    {
        local.throw_pending = true;
    }
}

fn send_input(
    session: Res<Session>,
    status: Res<PvpStatus>,
    mut local: ResMut<LocalRound>,
    mut actor: Query<&mut CharacterIntent, With<LocalPlayer>>,
    camera: Query<(&FirstPersonCamera, &MouseLookState)>,
    mut outbound: MessageWriter<PlayerInput>,
) {
    if session.seat != Seat::Guest || !status.connected || local.id.is_none() {
        return;
    }
    let (Ok(mut intent), Ok((camera, capture))) = (actor.single_mut(), camera.single()) else {
        return;
    };
    let can_control = capture.is_captured()
        && status
            .role
            .is_some_and(|role| status.phase.allows_input(role));
    let jump = std::mem::take(&mut intent.jump_pending);
    let throw = std::mem::take(&mut local.throw_pending);
    let packet = &mut local.packet;
    packet.sequence = packet.sequence.wrapping_add(1);
    packet.movement = if can_control {
        intent.movement.to_array()
    } else {
        [0.0; 2]
    };
    (packet.yaw, packet.pitch) = camera.angles();
    if can_control && jump {
        packet.jumps = packet.jumps.wrapping_add(1);
    }
    if can_control && throw {
        packet.throws = packet.throws.wrapping_add(1);
    }
    outbound.write(*packet);
}

fn apply_guest_poses(
    time: Res<Time>,
    session: Res<Session>,
    snapshots: Query<&RoundSnapshot>,
    local: Res<LocalRound>,
    mut players: Query<(&PvpRole, &mut Transform, &mut Position, Has<LocalPlayer>)>,
) {
    if session.seat != Seat::Guest {
        return;
    }
    let Ok(round) = snapshots.single() else {
        return;
    };
    if local.id != Some(round.id) {
        return;
    }
    for (role, mut transform, mut position, own) in &mut players {
        let pose = round.poses[role.index()];
        let target = Vec3::from_array(pose.feet);
        let weight = 1.0 - (-36.0 * time.delta_secs()).exp();
        transform.translation = transform.translation.lerp(target, weight);
        position.0 = transform.translation;
        if !own {
            transform.rotation = Quat::from_rotation_y(pose.yaw);
        }
    }
}

fn draw_glue(
    snapshots: Query<&RoundSnapshot>,
    local: Res<LocalRound>,
    mut visuals: Query<(&GlueVisual, &mut Transform, &mut Visibility)>,
) {
    let Ok(round) = snapshots.single() else {
        return;
    };
    if local.id != Some(round.id) {
        return;
    }
    for (glue, mut transform, mut visibility) in &mut visuals {
        let (pose, show) = match round.glue[glue.index] {
            GluePose::Empty => (Transform::default(), Visibility::Hidden),
            GluePose::Flight { point } => (
                Transform::from_translation(point.into()).with_scale(Vec3::new(0.08, 3.0, 0.08)),
                Visibility::Inherited,
            ),
            GluePose::Patch { point, normal } => {
                let normal = Vec3::from_array(normal);
                (
                    Transform::from_translation(Vec3::from_array(point) + normal * 0.018)
                        .with_rotation(Quat::from_rotation_arc(Vec3::Y, normal)),
                    Visibility::Inherited,
                )
            }
        };
        transform.set_if_neq(pose);
        visibility.set_if_neq(show);
    }
}
