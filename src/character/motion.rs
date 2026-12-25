//! 固定步读取角色意图并施加冲量，从 Avian 读取接地和落地状态。

use avian3d::prelude::*;
use bevy::prelude::*;

use super::{Character, CharacterIntent, CharacterMotion};
use crate::{
    item_interaction::{HeldBy, HeldCollisionProxy},
    settings::PrototypeConfig,
};

const GROUND_PROBE_RADIUS_RATIO: f32 = 0.8;
const GROUND_PROBE_DISTANCE_M: f32 = 0.12;
const GROUND_PROBE_MAX_RISING_SPEED_MPS: f32 = 0.5;
const GROUND_SUPPORT_MIN_NORMAL_Y: f32 = 0.65;
const VELOCITY_LOG_SAMPLE_INTERVAL_SECONDS: f64 = 0.5;

/// 脚底附近的小球向下探测支撑面；墙面法线和上升中的角色不能算接地。
pub(super) fn update_grounded(
    config: Res<PrototypeConfig>,
    spatial_query: SpatialQuery,
    colliders: Query<(
        Option<&CollisionLayers>,
        Has<HeldBy>,
        Has<HeldCollisionProxy>,
        Has<Sensor>,
    )>,
    mut characters: Query<
        (
            Entity,
            &Position,
            &LinearVelocity,
            Option<&CollisionLayers>,
            &mut CharacterMotion,
        ),
        With<Character>,
    >,
) {
    let probe = Collider::sphere(config.character_radius * GROUND_PROBE_RADIUS_RATIO);
    for (entity, position, velocity, layers, mut motion) in &mut characters {
        let filter = SpatialQueryFilter::from_excluded_entities([entity]);
        let character_layers = layers.copied().unwrap_or_default();
        let mut grounded = false;
        if velocity.y <= GROUND_PROBE_MAX_RISING_SPEED_MPS {
            // 空间查询只按目标所属层过滤；支撑还必须满足双方碰撞掩码并排除持握物和传感器。
            // 遍历所有命中，避免最近的侧墙挡住稍远的有效地面。
            spatial_query.shape_hits_callback(
                &probe,
                position.0 + Vec3::Y * config.character_radius,
                Quat::IDENTITY,
                Dir3::NEG_Y,
                &ShapeCastConfig::from_max_distance(GROUND_PROBE_DISTANCE_M),
                &filter,
                |hit| {
                    if let Ok((layers, held, held_proxy, sensor)) = colliders.get(hit.entity) {
                        // 手持的实际碰撞代理没有 HeldBy，不能被脚底探测误判为外部支撑。
                        grounded |= !held
                            && !held_proxy
                            && !sensor
                            && character_layers.interacts_with(layers.copied().unwrap_or_default())
                            && hit.normal1.y >= GROUND_SUPPORT_MIN_NORMAL_Y;
                    }
                    !grounded
                },
            );
        }
        if grounded != motion.grounded {
            info!(target: "demo::gameplay",
                ?entity,
                before = motion.grounded,
                after = grounded,
                vertical_velocity = velocity.y,
                reason = "support_probe",
                "Character grounded state changed"
            );
            motion.grounded = grounded;
        }
    }
}

/// 先处理地面摩擦，再沿输入方向按速度投影计算加速度。
pub(super) fn move_characters(
    time: Res<Time<Fixed>>,
    config: Res<PrototypeConfig>,
    mut characters: Query<
        (
            Forces,
            &Transform,
            &ComputedMass,
            &CharacterIntent,
            &CharacterMotion,
        ),
        With<Character>,
    >,
) {
    let dt = time.delta_secs();
    for (mut forces, transform, mass, intent, motion) in &mut characters {
        let axes = intent.movement.clamp_length_max(1.0);
        let wish =
            (transform.rotation * Vec3::new(axes.x, 0.0, -axes.y) * config.move_speed).with_y(0.0);
        let wish_speed = wish.length();
        let wish_direction = wish.normalize_or_zero();
        let velocity = forces.linear_velocity();
        let horizontal = velocity.with_y(0.0);
        let (after_friction, projection_limit, acceleration) =
            if motion.grounded && !motion.jump_in_flight {
                let speed = horizontal.length();
                let drop = speed.max(config.ground_stop_speed) * config.ground_friction * dt;
                let slowed = horizontal.clamp_length_max((speed - drop).max(0.0));
                (slowed, wish_speed, config.ground_acceleration)
            } else {
                (
                    horizontal,
                    config.air_wish_speed_limit.min(wish_speed),
                    config.air_acceleration,
                )
            };
        let available = projection_limit - after_friction.dot(wish_direction);
        let speed_gain = (acceleration * wish_speed * dt).min(available).max(0.0);
        let delta_velocity = (after_friction - horizontal) + wish_direction * speed_gain;
        if delta_velocity != Vec3::ZERO {
            // 步首提交完整速度增量，后续物理子步沿更新后的速度积分。
            forces.apply_linear_impulse(delta_velocity * mass.value());
        }
    }
}

/// 跳跃只消费一次，通过冲量改变速度；重力和位置积分全部交给 Avian。
pub(super) fn jump_characters(
    config: Res<PrototypeConfig>,
    mut characters: Query<
        (
            Entity,
            Forces,
            &ComputedMass,
            &mut CharacterIntent,
            &mut CharacterMotion,
        ),
        With<Character>,
    >,
) {
    for (entity, mut forces, mass, mut intent, mut motion) in &mut characters {
        if !std::mem::take(&mut intent.jump_pending) {
            continue;
        }
        if motion.grounded && !motion.jump_in_flight {
            let speed_before = forces.linear_velocity().y;
            forces
                .apply_linear_impulse(Vec3::Y * mass.value() * (config.jump_speed - speed_before));
            motion.grounded = false;
            motion.jump_in_flight = true;
            info!(target: "demo::gameplay",
                ?entity,
                before = "grounded",
                after = "airborne",
                jump_speed = config.jump_speed,
                reason = "jump_action",
                "Character jumped"
            );
        } else {
            info!(target: "demo::gameplay", ?entity, reason = "already_airborne", "Jump request ignored");
        }
    }
}

/// 求解产生向上的支撑冲量后结束跳跃；提前命中的接地探测不能中断空中操控。
pub(super) fn finish_jumps(
    contacts: Res<ContactGraph>,
    held_colliders: Query<(), Or<(With<HeldBy>, With<HeldCollisionProxy>)>>,
    mut characters: Query<(Entity, &LinearVelocity, &mut CharacterMotion), With<Character>>,
) {
    for (entity, velocity, mut motion) in &mut characters {
        if !motion.jump_in_flight || velocity.y > GROUND_PROBE_MAX_RISING_SPEED_MPS {
            continue;
        }
        let supported = contacts.contact_pairs_with(entity).any(|pair| {
            if !pair.generates_constraints() {
                return false;
            }
            // 接触法线从 collider1 指向 collider2，换算成施加到角色的方向。
            let (other, normal_sign) = if pair.collider1 == entity {
                (pair.collider2, -1.0)
            } else {
                (pair.collider1, 1.0)
            };
            !held_colliders.contains(other)
                && pair.manifolds.iter().any(|manifold| {
                    normal_sign * manifold.normal.y >= GROUND_SUPPORT_MIN_NORMAL_Y
                        && manifold
                            .points
                            .iter()
                            .any(|point| point.normal_impulse > 0.0)
                })
        });
        if supported {
            motion.jump_in_flight = false;
            info!(target: "demo::gameplay", ?entity, vertical_velocity = velocity.y,
                reason = "ground_contact", "Character landed");
        }
    }
}

/// 采样物理解算后的实际速度，便于检查加速度、刹车和碰撞反馈。
pub(super) fn log_character_velocity(
    time: Res<Time<Fixed>>,
    mut next_log_time: Local<f64>,
    characters: Query<(Entity, &LinearVelocity, &CharacterMotion), With<Character>>,
) {
    if time.elapsed_secs_f64() < *next_log_time {
        return;
    }
    *next_log_time = time.elapsed_secs_f64() + VELOCITY_LOG_SAMPLE_INTERVAL_SECONDS;
    for (entity, velocity, motion) in &characters {
        debug!(target: "demo::gameplay", ?entity, velocity = ?velocity.0, grounded = motion.grounded,
            reason = "physics_sample", "Character velocity sampled");
    }
}
