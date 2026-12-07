//! 固定步读取角色意图并施加控制力，接地与速度观察直接读取 Avian 状态。

use avian3d::prelude::*;
use bevy::prelude::*;

use super::{
    Character, CharacterMotion,
    queries::{GroundSupport, GroundedCharacter, JumpingCharacter, MovingCharacter},
};
use crate::settings::PrototypeConfig;

pub(super) const GROUND_PROBE_RADIUS_RATIO: f32 = 0.8;
pub(super) const GROUND_PROBE_DISTANCE_M: f32 = 0.12;
const GROUND_PROBE_MAX_RISING_SPEED_MPS: f32 = 0.5;
pub(super) const GROUND_SUPPORT_MIN_NORMAL_Y: f32 = 0.65;
const VELOCITY_LOG_SAMPLE_INTERVAL_SECONDS: f64 = 0.5;

/// 脚底附近的小球向下探测支撑面；墙面法线和上升中的角色不能算接地。
pub(super) fn update_grounded(
    config: Res<PrototypeConfig>,
    spatial_query: SpatialQuery,
    colliders: Query<GroundSupport>,
    mut characters: Query<GroundedCharacter, With<Character>>,
) {
    let probe = Collider::sphere(config.character_radius * GROUND_PROBE_RADIUS_RATIO);
    let probe_offset = Vec3::Y * config.character_radius;
    let cast_config = ShapeCastConfig::from_max_distance(GROUND_PROBE_DISTANCE_M);
    for mut character in &mut characters {
        let vertical_velocity = character.velocity.y;
        let mut grounded = false;
        if vertical_velocity <= GROUND_PROBE_MAX_RISING_SPEED_MPS {
            let filter = SpatialQueryFilter::from_excluded_entities([character.entity]);
            let character_layers = character.layers.copied().unwrap_or_default();
            // 继续检查命中，直到找到同时满足法线、持握身份和双方碰撞层约束的支撑面。
            spatial_query.shape_hits_callback(
                &probe,
                character.position.0 + probe_offset,
                Quat::IDENTITY,
                Dir3::NEG_Y,
                &cast_config,
                &filter,
                |hit| {
                    // Avian 逐棵碰撞树遍历，退出当前树后仍须保留已经找到的支撑。
                    grounded |= hit.normal1.y >= GROUND_SUPPORT_MIN_NORMAL_Y
                        && colliders.get(hit.entity).is_ok_and(|support| {
                            // 持物的实际碰撞代理没有 HeldBy，须单独排除。
                            !support.held
                                && !support.held_proxy
                                && !support.sensor
                                && character_layers
                                    .interacts_with(support.layers.copied().unwrap_or_default())
                        });
                    !grounded
                },
            );
        }
        let was_grounded = character.motion.grounded;
        if grounded == was_grounded {
            continue;
        }
        info!(target: "demo::gameplay",
            entity = ?character.entity,
            before = was_grounded,
            after = grounded,
            vertical_velocity,
            reason = "support_probe",
            "Character grounded state changed"
        );
        if grounded {
            info!(target: "demo::gameplay",
                entity = ?character.entity,
                landing_velocity = vertical_velocity,
                reason = "ground_contact",
                "Character landed"
            );
        }
        character.motion.grounded = grounded;
    }
}

/// 用有上限的加速度趋近目标水平速度，保留碰撞和外部冲量造成的实际运动。
pub(super) fn move_characters(
    time: Res<Time<Fixed>>,
    config: Res<PrototypeConfig>,
    mut characters: Query<MovingCharacter, With<Character>>,
) {
    let delta_secs = time.delta_secs();
    for mut character in &mut characters {
        let axes = character.intent.movement.clamp_length_max(1.0);
        // 空中松键保留惯性，地面松键使用较快的主动刹车。
        let has_input = axes != Vec2::ZERO;
        let limit = match (character.motion.grounded, has_input) {
            (true, true) => config.acceleration,
            (true, false) => config.braking_acceleration,
            (false, true) => config.air_acceleration,
            (false, false) => continue,
        };
        let target =
            character.transform.rotation * Vec3::new(axes.x, 0.0, -axes.y) * config.move_speed;
        let velocity = character.forces.linear_velocity();
        let horizontal = Vec3::new(velocity.x, 0.0, velocity.z);
        let acceleration = ((target - horizontal) / delta_secs).clamp_length_max(limit);
        character.forces.apply_linear_acceleration(acceleration);
    }
}

/// 跳跃只消费一次，通过冲量改变速度；重力和位置积分全部交给 Avian。
pub(super) fn jump_characters(
    config: Res<PrototypeConfig>,
    mut characters: Query<JumpingCharacter, With<Character>>,
) {
    for mut character in &mut characters {
        if !character.intent.jump_pending {
            continue;
        }
        character.intent.jump_pending = false;
        if character.motion.grounded {
            let speed_before = character.forces.linear_velocity().y;
            character.forces.apply_linear_impulse(
                Vec3::Y * character.mass.value() * (config.jump_speed - speed_before),
            );
            character.motion.grounded = false;
            info!(target: "demo::gameplay",
                entity = ?character.entity,
                before = "grounded",
                after = "airborne",
                jump_speed = config.jump_speed,
                reason = "jump_action",
                "Character jumped"
            );
        } else {
            info!(target: "demo::gameplay", entity = ?character.entity, reason = "already_airborne", "Jump request ignored");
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
