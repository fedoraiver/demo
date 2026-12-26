//! 保留拾取瞬间姿态，并沿连续碰撞查询允许的路径逐步对齐到握点。

use super::{
    CarryGrip, CarryRotationQuery, HeldAttachment, HeldBy, HeldCollider, HeldCollisionProxy,
    HeldTarget, Pickable,
    components::CarryBaseMass,
    lifecycle::ReleaseHeldItem,
    queries::{
        BodyPose, BodyPoseItem, FreePickableItem, HeldItemForAlignment, HeldItemForAttachment,
    },
};
use crate::{character::Character, settings::PrototypeConfig};
use avian3d::prelude::*;
use bevy::{ecs::relationship::Relationship, prelude::*};

// 拾取先保持真实姿态，再沿经过碰撞检查的小步对齐双手，不能瞬间把箱子塞进障碍。
const ALIGN_SPEED: f32 = 5.0;
const ALIGN_ANGULAR_SPEED: f32 = std::f32::consts::TAU;
const ALIGN_BLOCKED_TIMEOUT: f32 = 0.35;
const ALIGN_POSITION_TOLERANCE_SQUARED_M2: f32 = 1e-8;
const ALIGN_ANGLE_TOLERANCE_RAD: f32 = 0.0001;

/// 排队建立持有关系和挂接状态。箱子保留世界姿态，挂接等待刚体移除及其 Observer 命令完成。
pub(super) fn begin_attachment(
    commands: &mut Commands,
    holder: Entity,
    holder_pose: &BodyPoseItem<'_, '_>,
    target: HeldTarget,
    item: FreePickableItem<'_, '_>,
) {
    let inverse = holder_pose.rotation.0.inverse();
    commands
        .entity(item.entity)
        .insert((HeldBy { holder }, target));
    // 代理依拾取结果动态创建，须在插入 HeldAttachment 前建立反向索引。
    commands.spawn((
        Name::new("Held item collision proxy"),
        HeldCollisionProxy,
        HeldCollider { item: item.entity },
    ));
    // 活动 ColliderOf 卸载时会迁移 BVH；先移出旧索引，避免恢复时重复注册同一碰撞实体。
    commands
        .entity(item.entity)
        .insert(ColliderDisabled)
        .remove::<RigidBody>()
        .insert((
            HeldAttachment {
                local_pose: Transform {
                    translation: inverse * (item.pose.position.0 - holder_pose.position.0),
                    rotation: inverse * item.pose.rotation.0,
                    scale: item.transform.scale,
                },
                pending: true,
                free_body: *item.rigid_body,
                translation_was_paused: item.translation_paused,
                rotation_was_paused: item.rotation_paused,
                collider_was_disabled: item.collider_disabled,
                blocked_seconds: 0.0,
            },
            NoTranslationEasing,
            NoRotationEasing,
        ));
}

/// 持握期间只保留人物的 Dynamic，碰到箱子即对同一刚体求解，内部形状自动互不碰撞。
pub(super) fn finish_attachments(
    mut commands: Commands,
    mut items: Query<HeldItemForAttachment, (With<Pickable>, Without<RigidBody>)>,
    holders: Query<(&Mass, Option<&CarryBaseMass>), With<Character>>,
) {
    for mut item in &mut items {
        if !item.attachment.pending {
            continue;
        }
        let holder = item.held_by.get();
        let Some(proxy) = item.proxy.get() else {
            continue;
        };
        let Ok((holder_mass, base_mass)) = holders.get(holder) else {
            continue;
        };
        // 旧箱销毁后同一步可以挂接新箱，此时 Mass 仍含旧箱的质量。
        let unloaded_mass = if let Some(base_mass) = base_mass {
            base_mass.mass
        } else {
            commands.entity(holder).insert(CarryBaseMass {
                mass: holder_mass.0,
            });
            holder_mass.0
        };
        let combined_mass = unloaded_mass + item.mass.0;
        commands.entity(holder).insert(Mass(combined_mass));
        // RigidBodyColliders 的 linked_spawn 会销毁附属碰撞，因此使用代理保护独立业务箱。
        // 代理复制真实形状和表面配置，不含模型子树，也没有第二个 Dynamic。
        commands
            .entity(proxy)
            .insert((
                item.collider.clone(),
                *item.layers,
                *item.friction,
                *item.restitution,
                CollisionEventsEnabled,
                Transform::IDENTITY,
            ))
            .insert(ColliderOf { body: holder })
            .insert(ColliderTransform::from(item.attachment.local_pose));
        if item.attachment.collider_was_disabled {
            commands.entity(proxy).insert(ColliderDisabled);
        }
        item.attachment.pending = false;
        info!(target: "demo::carry", item = ?item.entity, ?holder, collider = ?proxy,
            local_position = ?item.attachment.local_pose.translation,
            body_mass = combined_mass,
            reason = "carry_attachment_ready", "Carryable item attached to holder body");
    }
}

/// 用持有者的位置与旋转将局部挂接姿态转为世界姿态，保留物品自己的缩放。
pub(super) fn held_world_pose(
    holder_position: Vec3,
    holder_rotation: Quat,
    local_pose: Transform,
) -> Transform {
    Transform {
        translation: holder_position + holder_rotation * local_pose.translation,
        rotation: holder_rotation * local_pose.rotation,
        scale: local_pose.scale,
    }
}

/// 有限的小步对齐不会积分箱体力；受阻保留安全姿态，持续受阻则解除持握。
pub(super) fn align_attachments(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    config: Res<PrototypeConfig>,
    safety: CarryRotationQuery,
    holders: Query<(BodyPose, &RigidBodyColliders), With<Character>>,
    mut items: Query<HeldItemForAlignment, (With<Pickable>, Without<Character>)>,
) {
    for mut item in &mut items {
        if item.attachment.pending {
            continue;
        }
        let Ok((holder, body_colliders)) = holders.get(item.held_by.get()) else {
            continue;
        };
        let attachment = &mut item.attachment;
        let target = CarryGrip::resolve_offset(item.grip, config.hold_offset);
        let offset = target - attachment.local_pose.translation;
        let angle = attachment.local_pose.rotation.angle_between(Quat::IDENTITY);
        if offset.length_squared() < ALIGN_POSITION_TOLERANCE_SQUARED_M2
            && angle < ALIGN_ANGLE_TOLERANCE_RAD
        {
            continue;
        }
        let mut candidate = attachment.local_pose;
        candidate.translation += offset.clamp_length_max(ALIGN_SPEED * time.delta_secs());
        if angle > ALIGN_ANGLE_TOLERANCE_RAD {
            candidate.rotation = candidate.rotation.slerp(
                Quat::IDENTITY,
                (ALIGN_ANGULAR_SPEED * time.delta_secs() / angle).min(1.0),
            );
        }
        let start = held_world_pose(holder.position.0, holder.rotation.0, attachment.local_pose);
        let end = held_world_pose(holder.position.0, holder.rotation.0, candidate);
        let excluded: Vec<_> = body_colliders.iter().collect();
        if !safety.pose_path_blocked(item.collider, start, end, &excluded) {
            attachment.local_pose = candidate;
            attachment.blocked_seconds = 0.0;
        } else {
            attachment.blocked_seconds += time.delta_secs();
            if attachment.blocked_seconds >= ALIGN_BLOCKED_TIMEOUT {
                commands.queue(ReleaseHeldItem {
                    item: item.entity,
                    pose: Transform::from_translation(item.pose.position.0)
                        .with_rotation(item.pose.rotation.0)
                        .with_scale(attachment.local_pose.scale),
                    linear_velocity: item.velocity.0,
                    angular_velocity: item.angular_velocity.0,
                    reason: "carry_alignment_blocked",
                });
            }
        }
    }
}
