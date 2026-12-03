//! 用 BSN 装配新宿区、玩家与可搬方块，所有会话实体返回主菜单时清理。

mod grid;
mod map_land_cover;
mod map_roads;
mod overview;
mod plateau_tiles;
mod shinjuku;

use bevy::prelude::*;
pub(crate) use map_land_cover::MapArea;
pub(crate) use overview::MapOverview;
use shinjuku::{ShinjukuAssets, ShinjukuMap, prepare_shinjuku};

use crate::{
    character::{Character, CharacterIntent, CharacterMotion, character_body},
    first_person::{
        CameraTarget, ControlsCamera, FirstPersonCamera, MouseLookState, PlayerId,
        spawn_keyboard_controller,
    },
    game_flow::{AppState, gameplay_running},
    item_interaction::{CarryGrip, Item, Pickable, item_body},
    settings::PrototypeConfig,
};

const PLAYER_SPAWN_LIFT_M: f32 = 0.03;
// 新宿中央公园的空地避开建筑占地，方块保持在玩家附近。
const PLAYER_START_XZ: Vec2 = Vec2::new(32.0, -14.0);
const ITEM_START_XZ: [Vec2; 3] = [
    Vec2::new(32.0, -15.3),
    Vec2::new(30.7, -17.0),
    Vec2::new(33.3, -17.0),
];

/// 准备本地地图网格，开始会话时装配街区和玩法实体。
pub(crate) struct SceneAssemblyPlugin;

impl Plugin for SceneAssemblyPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(feature = "acceptance-test")]
        app.register_type::<shinjuku::MapEdge>()
            .register_type::<plateau_tiles::StreamedBuildingTile>();

        app.init_resource::<PrototypeConfig>()
            .init_resource::<ShinjukuAssets>()
            .insert_resource(ClearColor(Color::srgb(0.12, 0.14, 0.17)))
            .insert_resource(GlobalAmbientLight {
                color: Color::WHITE,
                brightness: 250.0,
                ..default()
            })
            .add_systems(
                Startup,
                (
                    prepare_shinjuku,
                    spawn_session
                        .run_if(not(resource_exists::<State<AppState>>))
                        .run_if(resource_exists::<ShinjukuMap>),
                )
                    .chain(),
            )
            // 仅新会话离开主菜单时生成；暂停恢复保留实体与现有物理状态。
            .add_systems(
                OnExit(AppState::MainMenu),
                spawn_session.run_if(resource_exists::<ShinjukuMap>),
            )
            .add_systems(
                Update,
                plateau_tiles::stream_buildings.run_if(gameplay_running),
            );
    }
}

fn spawn_session(
    mut commands: Commands,
    config: Res<PrototypeConfig>,
    map: Res<ShinjukuMap>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let ground = map.spawn(&mut commands, config.ground_y);

    let player_position = Vec3::new(
        PLAYER_START_XZ.x,
        map.player_floor + config.ground_y + PLAYER_SPAWN_LIFT_M,
        PLAYER_START_XZ.y,
    );
    let character = commands
        .spawn_scene(bsn! {
            Name("Player")
            DespawnOnEnter::<AppState>(AppState::MainMenu)
            Character
            CharacterIntent
            CharacterMotion { grounded: false }
            Transform::from_translation(player_position)
            Visibility
        })
        .insert(character_body(&config))
        .id();
    let controller = spawn_keyboard_controller(&mut commands, PlayerId { id: 1 }, character);
    commands
        .entity(controller)
        .insert(DespawnOnEnter(AppState::MainMenu));

    let first_person = FirstPersonCamera::default();
    let camera_transform = first_person.transform(player_position);
    // 镜头运行状态和目标关系不提供 BSN 克隆模板，结构声明后直接插入。
    let camera = commands
        .spawn_scene(bsn! {
            Name("First-person camera")
            DespawnOnEnter::<AppState>(AppState::MainMenu)
            Camera3d
            IsDefaultUiCamera
            camera_transform
        })
        .insert((
            first_person,
            CameraTarget { character },
            MouseLookState::default(),
        ))
        .id();
    commands
        .entity(controller)
        .insert(ControlsCamera { camera });

    let cube_size = config.item_half_height * 2.0;
    let cube_mesh = meshes.add(Cuboid::new(cube_size, cube_size, cube_size));
    // 方块底面使用默认握点，中心抬高半边长，使平视时能看到持物。
    let carry_grip = CarryGrip {
        offset: config.hold_offset + Vec3::Y * config.item_half_height,
    };
    for (index, color) in [
        Color::srgb(0.75, 0.76, 0.78),
        Color::srgb(0.50, 0.54, 0.58),
        Color::srgb(0.65, 0.67, 0.70),
    ]
    .into_iter()
    .enumerate()
    {
        let material = materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 1.0,
            ..default()
        });
        let xz = ITEM_START_XZ[index];
        let position = Vec3::new(
            xz.x,
            map.item_floors[index] + config.ground_y + config.item_half_height,
            xz.y,
        );
        let item = commands
            .spawn_scene(bsn! {
                Name({format!("Greybox cube {}", index + 1)})
                DespawnOnEnter::<AppState>(AppState::MainMenu)
                Item
                Pickable
                carry_grip
                Mesh3d({cube_mesh.clone()})
                MeshMaterial3d::<StandardMaterial>(material)
                Transform::from_translation(position)
            })
            .insert(item_body(&config))
            .id();
        info!(target: "demo::scene", ?item, ?position, size = cube_size,
            reason = "session_started", "Greybox cube spawned");
    }

    let daylight = commands
        .spawn_scene(bsn! {
            Name("Shinjuku daylight")
            DespawnOnEnter::<AppState>(AppState::MainMenu)
            DirectionalLight { illuminance: 12_000.0, shadow_maps_enabled: true }
            Transform::from_xyz(6.0, 10.0, 8.0).looking_at(Vec3::ZERO, Vec3::Y)
        })
        .id();
    info!(target: "demo::scene", ?ground, ?character, ?controller, ?camera, ?daylight,
        position = ?player_position, ground_y = config.ground_y,
        reason = "session_started", "Shinjuku session spawned");
}

#[cfg(test)]
mod tests;
