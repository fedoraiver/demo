//! 运动、物理与场景共用的原型参数；运行时实体状态由各功能拥有。

use bevy::prelude::*;

const SOURCE_UNIT_M: f32 = 0.0254;
const REFERENCE_KNIFE_RUN_SPEED_SOURCE_UNITS_PER_S: f32 = 250.0;
const REFERENCE_GROUND_ACCELERATION_PER_S: f32 = 5.5;
const REFERENCE_GROUND_FRICTION_PER_S: f32 = 5.2;
const REFERENCE_GROUND_STOP_SPEED_SOURCE_UNITS_PER_S: f32 = 80.0;
const REFERENCE_GRAVITY_SOURCE_UNITS_PER_S2: f32 = 800.0;
const REFERENCE_STANDING_JUMP_HEIGHT_SOURCE_UNITS: f32 = 55.82;
const REFERENCE_AIR_WISH_SPEED_SOURCE_UNITS_PER_S: f32 = 30.0;
const REFERENCE_AIR_ACCELERATION_PER_S: f32 = 12.0;

/// 原型的运动、平地和持箱参数。
#[derive(Resource, Clone, Debug)]
#[cfg_attr(
    any(feature = "inspector", feature = "acceptance-test"),
    derive(Reflect),
    reflect(Resource)
)]
pub struct PrototypeConfig {
    pub move_speed: f32,
    /// 地面沿完整目标速率计算加速的系数，单位为每秒。
    pub ground_acceleration: f32,
    pub ground_friction: f32,
    /// 地面摩擦计算使用的最低参考速率，单位为 m/s。
    pub ground_stop_speed: f32,
    /// 空中沿完整目标速率计算加速的系数，单位为每秒。
    pub air_acceleration: f32,
    /// 输入方向上的速度投影上限，单位为 m/s。
    pub air_wish_speed_limit: f32,
    pub jump_speed: f32,
    pub gravity: f32,
    pub pickup_radius: f32,
    pub hold_offset: Vec3,
    pub ground_y: f32,
    pub item_half_height: f32,
    pub character_mass: f32,
    pub character_height: f32,
    pub character_radius: f32,
}

impl Default for PrototypeConfig {
    fn default() -> Self {
        let gravity = REFERENCE_GRAVITY_SOURCE_UNITS_PER_S2 * SOURCE_UNIT_M;
        let jump_height = REFERENCE_STANDING_JUMP_HEIGHT_SOURCE_UNITS * SOURCE_UNIT_M;
        Self {
            move_speed: REFERENCE_KNIFE_RUN_SPEED_SOURCE_UNITS_PER_S * SOURCE_UNIT_M,
            ground_acceleration: REFERENCE_GROUND_ACCELERATION_PER_S,
            ground_friction: REFERENCE_GROUND_FRICTION_PER_S,
            ground_stop_speed: REFERENCE_GROUND_STOP_SPEED_SOURCE_UNITS_PER_S * SOURCE_UNIT_M,
            air_acceleration: REFERENCE_AIR_ACCELERATION_PER_S,
            air_wish_speed_limit: REFERENCE_AIR_WISH_SPEED_SOURCE_UNITS_PER_S * SOURCE_UNIT_M,
            jump_speed: (2.0 * gravity * jump_height).sqrt(),
            gravity,
            pickup_radius: 1.8,
            hold_offset: Vec3::new(0.0, 1.0, -0.9),
            ground_y: 0.0,
            item_half_height: 0.3,
            character_mass: 75.0,
            character_height: 1.9,
            character_radius: 0.32,
        }
    }
}
