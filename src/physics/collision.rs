//! 碰撞检测配置、碰撞层约定和接触变化日志。

use avian3d::prelude::*;
use bevy::prelude::*;

/// 动态刚体扫掠所有刚体类别，并按速度扩张预测邻域以覆盖高速相向运动。
pub(crate) fn dynamic_body_ccd() -> impl Bundle {
    // 保留 Avian 按最薄尺寸启用非线性扫掠的门槛，避免低速时持续扫掠静态网格。
    (
        SweptCcd::default().with_filter(CcdFilter::ALL),
        SpeculativeCcd::default(),
    )
}

/// 世界、角色与物品的碰撞分类。
#[derive(PhysicsLayer, Default)]
pub(crate) enum GamePhysicsLayer {
    #[default]
    World,
    Character,
    Item,
}

/// 静态世界接受角色与物品的碰撞。
pub(crate) fn world_collision_layers() -> CollisionLayers {
    CollisionLayers::new(GamePhysicsLayer::World, LayerMask::ALL)
}

/// 自由物品参与世界、人物与物品之间的碰撞。
pub(crate) fn item_collision_layers() -> CollisionLayers {
    CollisionLayers::new(GamePhysicsLayer::Item, LayerMask::ALL)
}

/// 持箱保留全部外部碰撞；同一刚体内部的身体和箱体由 Avian 自动排除接触。
pub(crate) fn held_collision_layers() -> CollisionLayers {
    item_collision_layers()
}

/// 接触开始和结束属于离散变化，通过现有文件日志设施记录碰撞双方。
pub(super) fn log_collisions(
    mut started: MessageReader<CollisionStart>,
    mut ended: MessageReader<CollisionEnd>,
) {
    for collision in started.read() {
        info!(target: "demo::physics", collider1 = ?collision.collider1, collider2 = ?collision.collider2,
            reason = "physics_contact", "Collision started");
    }
    for collision in ended.read() {
        info!(target: "demo::physics", collider1 = ?collision.collider1, collider2 = ?collision.collider2,
            reason = "physics_separation", "Collision ended");
    }
}
