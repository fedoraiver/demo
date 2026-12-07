# 定义并响应一个动作

示例使用 Bevy `0.20.1` 和 `bevy_enhanced_input 0.27.0`。使用项目的 Bevy feature 配置时，`DefaultPlugins` 提供输入、时间和 BSN 场景支持。[Cargo.toml](../../../Cargo.toml) · [Bevy 0.20.1](https://docs.rs/bevy/0.20.1/bevy/)

## 注册、绑定与响应

1. 在应用装配时安装 `EnhancedInputPlugin`，然后用 `add_input_context::<ConfirmContext>()` 注册控制者的上下文组件。用 `#[derive(InputAction)]` 和 `#[action_output(bool)]` 定义按钮型动作。[插件注册与上下文](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/context/trait.InputContextAppExt.html) · [InputAction](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/action/trait.InputAction.html)
2. 在 `Startup` 生成带 `ConfirmContext` 的实体。BSN 的 `Actions<ConfirmContext>` 包含它的动作，动作的 `Bindings` 包含输入绑定。两个 Binding 实体由 `--` 分隔，共用动作上的 `Press` 条件。[BSN 装配示例](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/#putting-it-all-together)
3. 注册带名称的全局 `Observer`，用 `On<Fire<ConfirmAction>>` 接收动作触发。`event.context` 指向控制者，`event.value` 是动作声明的 `bool` 输出。[Fire](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/action/events/struct.Fire.html) · [Observer](https://docs.rs/bevy/0.20.1/bevy/ecs/observer/struct.Observer.html)

```rust
use bevy::prelude::*;
use bevy_enhanced_input::prelude::{Press, *};

#[derive(Component, Clone, Default)]
struct ConfirmContext;

#[derive(InputAction)]
#[action_output(bool)]
struct ConfirmAction;

fn main() {
    let mut app = App::new();
    app.add_plugins((DefaultPlugins, EnhancedInputPlugin))
        .add_input_context::<ConfirmContext>()
        .add_systems(Startup, spawn_controller);
    app.world_mut().spawn((
        Name::new("Log confirm action observer"),
        Observer::new(log_confirm),
    ));
    app.run();
}

fn spawn_controller(mut commands: Commands) {
    commands.spawn_scene(bsn! {
        Name("Confirm input controller")
        ConfirmContext
        Actions<ConfirmContext> [
            Name("Confirm action")
            Action::<ConfirmAction>::new()
            Press
            Bindings [
                Name("Enter binding")
                Binding(KeyCode::Enter)
                --
                Name("Numpad Enter binding")
                Binding(KeyCode::NumpadEnter)
            ]
        ]
    });
}

fn log_confirm(event: On<Fire<ConfirmAction>>) {
    info!("Confirm on {:?}: {}", event.context, event.value);
}
```

窗口获得键盘焦点后，单独按下任一 Enter 键时会记录一条值为 `true` 的日志。两个键共用同一个动作级 `Press`，两键都松开后，再按任一键会产生下一次 `Fire`。[Press](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/condition/press/struct.Press.html)

## 项目接入

应用入口已安装 `EnhancedInputPlugin`。扩展现有输入时，从所属功能的上下文和动作装配开始。[游戏应用装配](../../../apps/game/src/lib.rs) · [第一人称动作](../../../src/first_person/actions.rs) · [菜单导航绑定](../../../src/ui/navigation.rs)

第一人称输入通过控制者转交给角色或相机，菜单输入进入 UI 请求流程。生产输入和消费输入之间的顺序由项目调度定义。[第一人称动作与相机](../../architecture/first_person.md#动作与相机数据流) · [菜单状态与请求](../../architecture/ui.md#菜单状态与请求) · [调度与模拟边界](../../architecture/game_flow.md#调度与模拟边界)
