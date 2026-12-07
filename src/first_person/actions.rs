//! 玩家动作、设备绑定与角色意图路由。

use super::*;
use bevy::ecs::system::SystemParam;
use bevy_enhanced_input::prelude::{Cancel, Press, *};

/// 控制者的步行输入上下文；角色实体不直接持有设备绑定。
#[derive(Component, Default, Clone)]
pub struct GameplayContext;

/// 地面移动方向，X 为左右、Y 为前后。
#[derive(InputAction)]
#[action_output(Vec2)]
pub struct MoveAction;

/// 鼠标观察动作，输出本帧汇总位移，由相机 Observer 直接处理。
#[derive(InputAction)]
#[action_output(Vec2)]
pub struct LookAction;

/// 每次按下产生一次跳跃请求。
#[derive(InputAction)]
#[action_output(bool)]
pub struct JumpAction;

/// 每次按下产生一次拾取或放下请求。
#[derive(InputAction)]
#[action_output(bool)]
pub struct InteractAction;

/// 为指定玩家与角色创建键盘控制者，返回本次运行的控制者实体。
///
/// 场景只为获得键盘控制权的玩家调用一次；后续手柄或远程控制者单独配置。
pub fn spawn_keyboard_controller(
    commands: &mut Commands,
    player_id: PlayerId,
    character: Entity,
) -> Entity {
    let id = player_id.id;
    let controller = commands
        .spawn_scene(bsn! {
            Name({format!("Keyboard controller {id}")})
            @keyboard_context()
        })
        .insert((player_id, ControlsCharacter { character }))
        .id();
    info!(
        target: "demo::input",
        player_id = id,
        ?controller,
        ?character,
        "Keyboard controller spawned: WASD to move, Space to jump, E to pick up or drop"
    );
    controller
}

/// 动作和绑定使用原生关系场景，随控制者生命周期一起生成和清理。
pub(super) fn keyboard_context() -> impl Scene {
    bsn! {
        GameplayContext
        GamepadDevice::None
        Actions<GameplayContext> [
            Action::<LookAction>::new()
            ActionSettings { consume_input: true }
            Bindings [ Name("Mouse look binding") Binding::mouse_motion() ]
            --
            Action::<MoveAction>::new()
            ActionSettings { consume_input: true }
            Bindings [ {preset::cardinal::new(
                (KeyCode::KeyW, Name::new("Move forward binding")),
                (KeyCode::KeyD, Name::new("Move right binding")),
                (KeyCode::KeyS, Name::new("Move backward binding")),
                (KeyCode::KeyA, Name::new("Move left binding")),
            )} ]
            --
            Action::<JumpAction>::new()
            ActionSettings { consume_input: true, require_reset: true }
            Press
            Bindings [ Name("Jump binding") Binding(KeyCode::Space) ]
            --
            Action::<InteractAction>::new()
            ActionSettings { consume_input: true, require_reset: true }
            Press
            Bindings [ Name("Interact binding") Binding(KeyCode::KeyE) ]
        ]
    }
}

/// 只在动作上下文仍指向有效角色时提供该角色的输入意图。
/// 即使玩法输入刚停用，完成和取消动作也需要清理角色意图。
#[derive(SystemParam)]
pub(super) struct ControlledCharacterIntents<'w, 's> {
    controllers: Query<'w, 's, &'static ControlsCharacter, With<GameplayContext>>,
    characters: Query<'w, 's, &'static mut CharacterIntent, With<Character>>,
}

impl ControlledCharacterIntents<'_, '_> {
    fn intent_for(&mut self, controller: Entity) -> Option<(Entity, Mut<'_, CharacterIntent>)> {
        let character = self.controllers.get(controller).ok()?.character;
        let intent = self.characters.get_mut(character).ok()?;
        Some((character, intent))
    }

    /// 连续触发的移动动作仅在移动轴变化时写入并记录日志。
    fn set_movement(&mut self, controller: Entity, movement: Vec2, reason: &'static str) {
        let Some((character, mut intent)) = self.intent_for(controller) else {
            return;
        };
        if intent.movement != movement {
            info!(target: "demo::input", ?controller, ?character,
                before = ?intent.movement, after = ?movement, reason,
                "Character movement input changed");
            intent.movement = movement;
        }
    }
}

/// 用当前动作值更新对应角色的移动意图。
pub(super) fn record_movement(
    event: On<Fire<MoveAction>>,
    mut intents: ControlledCharacterIntents,
) {
    intents.set_movement(event.context, event.value, "move_action");
}

/// 移动动作完成时清除对应角色的移动意图。
pub(super) fn clear_completed_movement(
    event: On<Complete<MoveAction>>,
    mut intents: ControlledCharacterIntents,
) {
    intents.set_movement(event.context, Vec2::ZERO, "move_action_completed");
}

/// 移动动作取消时清除对应角色的移动意图。
pub(super) fn clear_cancelled_movement(
    event: On<Cancel<MoveAction>>,
    mut intents: ControlledCharacterIntents,
) {
    intents.set_movement(event.context, Vec2::ZERO, "move_action_cancelled");
}

/// 一次性请求保留到固定步消费，即使本渲染帧没有固定步也不会丢失。
pub(super) fn request_jump(event: On<Fire<JumpAction>>, mut intents: ControlledCharacterIntents) {
    if let Some((_, mut intent)) = intents.intent_for(event.context) {
        intent.jump_pending = true;
    }
}

/// 物品交互请求同样保留到固定步消费。
pub(super) fn request_interaction(
    event: On<Fire<InteractAction>>,
    mut intents: ControlledCharacterIntents,
) {
    if let Some((_, mut intent)) = intents.intent_for(event.context) {
        intent.interact_pending = true;
    }
}
