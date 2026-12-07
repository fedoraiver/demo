//! 将观察角度同步到角色，并处理持物的安全转向。

use super::*;
use crate::item_interaction::HeldItemTurn;

const TURN_INPUT_TOLERANCE_RADIANS: f32 = 0.000001;
const FACING_QUATERNION_COMPONENT_TOLERANCE: f32 = 0.000001;

/// 在固定模拟前及逐帧持握目标同步前设置水平朝向，站立、横移和后退时也跟随视角。
pub(super) fn sync_character_facing(
    mut commands: Commands,
    controllers: Query<ControllerTargets, With<GameplayContext>>,
    mut cameras: Query<(&mut FirstPersonCamera, &CameraTarget)>,
    mut characters: Query<(&mut Transform, &Position), With<Character>>,
    held_turn: HeldItemTurn,
) {
    for controller in &controllers {
        let controlled_character = controller.character;
        let Ok((mut view, target)) = cameras.get_mut(controller.camera.camera) else {
            continue;
        };
        let character = controlled_character.character;
        if target.character != character {
            continue;
        }
        let Ok((mut transform, position)) = characters.get_mut(character) else {
            continue;
        };
        let rotation = Quat::from_rotation_y(view.yaw);
        let input_turn = std::mem::take(&mut view.pending_yaw_delta);
        if input_turn.abs() > TURN_INPUT_TOLERANCE_RADIANS
            || !transform
                .rotation
                .abs_diff_eq(rotation, FACING_QUATERNION_COMPONENT_TOLERANCE)
        {
            let turn = if input_turn != 0.0 {
                input_turn
            } else {
                (rotation * transform.rotation.inverse())
                    .to_euler(EulerRot::YXZ)
                    .0
            };
            held_turn.queue_release_if_blocked(
                &mut commands,
                character,
                position.0,
                transform.rotation,
                turn,
            );
            transform.rotation = rotation;
            // 只同步安全朝向，不积分平移；延迟命令在同帧持箱同步前应用，避免零固定步状态分裂。
            commands.entity(character).insert(Rotation(rotation));
        }
    }
}
