//! 统一安装 Avian、重力与共享碰撞层；业务身体由角色和物品功能装配。

mod collision;
#[cfg(test)]
mod tests;

pub(crate) use collision::{
    GamePhysicsLayer, dynamic_body_ccd, held_collision_layers, item_collision_layers,
    world_collision_layers,
};
#[cfg(test)]
pub(crate) use tests::ground_body;

use crate::{game_flow::FixedGameplaySystems, settings::PrototypeConfig};
use avian3d::{prelude::*, schedule::LastPhysicsTick};
use bevy::{
    ecs::{change_detection::Tick, query::QueryData, system::SystemChangeTick},
    prelude::*,
};

/// 注册固定物理模拟与统一碰撞日志；不加载场景、窗口或音频设备。
pub(crate) struct GamePhysicsPlugin;

impl Plugin for GamePhysicsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PhysicsPlugins::default())
            .add_systems(
                FixedPostUpdate,
                wake_changed_bodies
                    .in_set(PhysicsSystems::First)
                    .before(PhysicsSystems::Prepare),
            )
            .add_systems(
                FixedUpdate,
                sync_gravity.before(FixedGameplaySystems::Motion),
            )
            .add_systems(
                FixedPostUpdate,
                collision::log_collisions.after(PhysicsSystems::StepSimulation),
            );
    }
}

#[derive(QueryData)]
struct BodyWakeState {
    entity: Entity,
    position: Ref<'static, Position>,
    rotation: Ref<'static, Rotation>,
    linear_velocity: Ref<'static, LinearVelocity>,
    angular_velocity: Ref<'static, AngularVelocity>,
    sleep_timer: Ref<'static, SleepTimer>,
}

impl BodyWakeStateItem<'_, '_> {
    /// 以上次物理求解末尾为基线，跳过物理解算对静置身体的写入。
    fn changed_since_physics_step(&self, last_physics_tick: Tick, this_run: Tick) -> bool {
        [
            self.position.last_changed(),
            self.rotation.last_changed(),
            self.linear_velocity.last_changed(),
            self.angular_velocity.last_changed(),
            self.sleep_timer.last_changed(),
        ]
        .into_iter()
        .any(|tick| tick.is_newer_than(last_physics_tick, this_run))
    }
}

/// Avian 的自动唤醒在求解之后；外部冲量和施力应在本步准备求解器之前生效。
fn wake_changed_bodies(
    mut commands: Commands,
    bodies: Query<
        BodyWakeState,
        (
            With<Sleeping>,
            Or<(
                Changed<Position>,
                Changed<Rotation>,
                Changed<LinearVelocity>,
                Changed<AngularVelocity>,
                Changed<SleepTimer>,
            )>,
        ),
    >,
    last_physics_tick: Res<LastPhysicsTick>,
    system_tick: SystemChangeTick,
) {
    let this_run = system_tick.this_run();
    for body in &bodies {
        if body.changed_since_physics_step(last_physics_tick.0, this_run) {
            commands.queue(WakeBody(body.entity));
            debug!(target: "demo::physics", entity = ?body.entity, reason = "external_physics_change",
                "Physics body scheduled to wake before simulation");
        }
    }
}

/// 检查器修改重力参数后，在本固定步求解前更新唯一的重力资源。
fn sync_gravity(config: Res<PrototypeConfig>, mut gravity: ResMut<Gravity>) {
    if !config.is_changed() {
        return;
    }
    // Avian 在 Gravity 标记变更时唤醒所有休眠岛，其他配置的编辑应保持休眠。
    let desired = Vec3::NEG_Y * config.gravity;
    if gravity.0 != desired {
        gravity.0 = desired;
    }
}
