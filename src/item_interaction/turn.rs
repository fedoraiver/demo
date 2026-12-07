//! 检查持物的实际转向路径，受阻时在转向前的安全姿态释放。

use super::{
    CarryRotationQuery, HoldingItems, held_world_pose, lifecycle::ReleaseHeldItem,
    queries::HeldItemForTurn,
};
use bevy::{ecs::system::SystemParam, prelude::*};

/// 为角色转向读取持物、挂接姿态和碰撞候选。
#[derive(SystemParam)]
pub(crate) struct HeldItemTurn<'w, 's> {
    holders: Query<'w, 's, &'static HoldingItems>,
    items: Query<'w, 's, HeldItemForTurn>,
    names: Query<'w, 's, &'static Name>,
    collision: CarryRotationQuery<'w, 's>,
}

impl HeldItemTurn<'_, '_> {
    /// 用转向前的物理位置、呈现朝向和有向弧度检查当前持物。
    /// 使用调用方的命令队列，使受阻释放先于本次角色物理旋转提交。
    pub(crate) fn queue_release_if_blocked(
        &self,
        commands: &mut Commands,
        holder: Entity,
        physical_origin: Vec3,
        start_yaw: Quat,
        signed_yaw_delta: f32,
    ) {
        let Some(item) = self
            .holders
            .get(holder)
            .ok()
            .and_then(|items| items.iter().next())
        else {
            return;
        };
        let Ok(held) = self.items.get(item) else {
            return;
        };
        let Some(blocker) = self.collision.yaw_path_blocker(
            held.collider,
            physical_origin,
            start_yaw,
            signed_yaw_delta,
            held.attachment.local_pose.into(),
            &[holder, item],
        ) else {
            return;
        };

        // 记录导致自动放下的阻挡，便于区分真实接触与查询误报。
        info!(target: "demo::camera", ?item, ?holder, ?blocker,
            blocker_name = self.names.get(blocker).map_or("unnamed", Name::as_str),
            yaw_delta = signed_yaw_delta, reason = "turn_collision", "Held item turn blocked");
        commands.queue(ReleaseHeldItem {
            item,
            pose: held_world_pose(physical_origin, start_yaw, held.attachment.local_pose),
            linear_velocity: held.linear_velocity.0,
            angular_velocity: held.angular_velocity.0,
            reason: "turn_collision",
        });
    }
}
