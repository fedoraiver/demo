//! 自由物品的质量、箱体形状、表面与连续碰撞配置。

use crate::{
    physics::{dynamic_body_ccd, item_collision_layers},
    settings::PrototypeConfig,
};
use avian3d::prelude::*;
use bevy::prelude::*;

const ITEM_FRICTION: f32 = 0.65;
const ITEM_RESTITUTION: f32 = 0.08;
const ITEM_ANGULAR_DAMPING: f32 = 0.15;

/// 自由物品根位于箱体中心；持握时归属人物刚体，释放后恢复这份独立物理配置。
pub(crate) fn item_body(config: &PrototypeConfig) -> impl Bundle {
    let size = config.item_cube_edge_length();
    (
        RigidBody::Dynamic,
        Collider::cuboid(size, size, size),
        Mass(config.item_mass),
        Friction::new(ITEM_FRICTION),
        Restitution::new(ITEM_RESTITUTION),
        AngularDamping(ITEM_ANGULAR_DAMPING),
        item_collision_layers(),
        CollisionEventsEnabled,
        dynamic_body_ccd(),
        TransformInterpolation,
    )
}
