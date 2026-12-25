//! 装配 Blender 灰盒的视觉场景、同步物理碰撞和室内光源。

use avian3d::prelude::{Collider, RigidBody};
use bevy::{gltf::GltfAssetLabel, prelude::*};
use serde::Deserialize;

use crate::{game_flow::AppState, physics::world_collision_layers};

const BUILDING_PATH: &str = "hide_and_seek/building.glb";
const BUILDING_COLLIDERS: &str = include_str!("../../assets/hide_and_seek/colliders.json");
const FLOOR_HEIGHTS_M: [f32; 3] = [0.0, 3.8, 7.6];

/// 抓方出生在一层走廊南端，脚底略高于地板。
pub(super) const CATCHER_SPAWN: Vec3 = Vec3::new(-4.1, 0.03, 5.4);
/// 躲方出生在一层走廊中部，脚底略高于地板。
pub(super) const HIDER_SPAWN: Vec3 = Vec3::new(-4.1, 0.03, -0.9);

#[derive(Deserialize)]
struct ColliderBox {
    center: [f32; 3],
    size: [f32; 3],
    pitch: f32,
}

/// 碰撞与关卡一起生成，楼梯以连续斜面承载胶囊角色。
pub(super) fn spawn_building(commands: &mut Commands, assets: &AssetServer) {
    let boxes: Vec<ColliderBox> =
        serde_json::from_str(BUILDING_COLLIDERS).expect("Invalid authored building colliders");
    let part_count = boxes.len();
    let collider = Collider::compound(
        boxes
            .into_iter()
            .map(|part| {
                let [x, y, z] = part.size;
                (
                    Vec3::from_array(part.center),
                    Quat::from_rotation_x(part.pitch),
                    Collider::cuboid(x, y, z),
                )
            })
            .collect(),
    );
    let scene = assets.load(GltfAssetLabel::Scene(0).from_asset(BUILDING_PATH));
    let building = commands
        .spawn_scene(bsn! {
            Name("Hide and seek building")
            DespawnOnEnter::<AppState>(AppState::MainMenu)
            WorldAssetRoot(scene)
            RigidBody::Static
            Transform::IDENTITY
            collider
            world_collision_layers()
        })
        .id();
    for level in FLOOR_HEIGHTS_M {
        for (x, z) in [(-6.8, -4.6), (-6.8, 4.8), (4.5, -4.2), (4.5, 4.3)] {
            commands.spawn_scene(bsn! {
                Name("Building interior light")
                ChildOf(building)
                PointLight { intensity: 6_400.0, range: 8.0 }
                Transform::from_xyz(x, level + 3.2, z)
            });
        }
    }
    info!(target: "demo::scene", ?building, path = BUILDING_PATH, part_count,
        reason = "pvp_session_started", "Hide and seek building spawned");
}
