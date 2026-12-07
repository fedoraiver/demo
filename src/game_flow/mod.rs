//! 游戏状态和时钟生命周期，以及功能之间的显式调度契约。

use std::time::Duration;

use avian3d::{
    interpolation::TransformEasingSystems,
    prelude::{Physics, PhysicsTime},
};
use bevy::prelude::*;

/// 固定玩法模拟频率；渲染限帧由设置功能独立管理。
pub const FIXED_SIMULATION_HZ: f64 = 60.0;

/// 应用的唯一运行状态；暂停保留当前会话，返回主菜单才清理实体。
#[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    any(feature = "inspector", feature = "acceptance-test"),
    derive(Reflect)
)]
pub(crate) enum AppState {
    #[default]
    MainMenu,
    Running,
    Paused,
}

/// 固定模拟阶段；结构变更在依赖阶段之间提交。
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum FixedGameplaySystems {
    Facing,
    Motion,
    Interaction,
    Target,
    Attachment,
}

/// 固定循环后的呈现阶段，零固定步的帧也执行同一顺序。
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PresentationSystems {
    Facing,
    HeldPhysics,
    HeldPresentation,
    Camera,
    Visibility,
}

/// 管理游戏状态与时钟，连接各功能公开的调度阶段。
pub(crate) struct GameFlowPlugin;

impl Plugin for GameFlowPlugin {
    fn build(&self, app: &mut App) {
        configure_feature_order(app);
        // Bevy 自动注册非泛型派生类型。State<AppState> 由游戏流程显式注册。
        #[cfg(any(feature = "inspector", feature = "acceptance-test"))]
        app.register_type::<State<AppState>>();
        app.init_state::<AppState>()
            .add_systems(OnEnter(AppState::MainMenu), sync_simulation_clocks)
            .add_systems(OnEnter(AppState::Paused), sync_simulation_clocks)
            .add_systems(OnEnter(AppState::Running), sync_simulation_clocks);
    }
}

/// 只配置执行依赖；无窗口 fixture 可复用，而不创建应用状态或安装其他插件。
pub(crate) fn configure_feature_order(app: &mut App) {
    use crate::{audio::AudioSystems, ui::UiSystems};
    app.configure_sets(
        FixedUpdate,
        (
            FixedGameplaySystems::Facing,
            FixedGameplaySystems::Motion,
            FixedGameplaySystems::Interaction,
            FixedGameplaySystems::Target,
            FixedGameplaySystems::Attachment,
        )
            .chain(),
    )
    .configure_sets(
        RunFixedMainLoop,
        (
            PresentationSystems::Facing,
            PresentationSystems::HeldPhysics,
            PresentationSystems::HeldPresentation,
            PresentationSystems::Camera,
            PresentationSystems::Visibility,
        )
            .chain()
            .in_set(RunFixedMainLoopSystems::AfterFixedMainLoop)
            .after(TransformEasingSystems::Ease)
            .before(TransformEasingSystems::UpdateEasingTick),
    )
    .configure_sets(
        Update,
        (UiSystems::Style, AudioSystems::Mix, AudioSystems::Playback).chain(),
    );
}

/// 仅在 Running 时允许玩法，缺少应用状态的独立测试也允许执行。
pub(crate) fn allows_gameplay(app_state: Option<AppState>) -> bool {
    matches!(app_state, None | Some(AppState::Running))
}

/// 为调度提供玩法运行条件。
pub(crate) fn gameplay_running(app_state: Option<Res<State<AppState>>>) -> bool {
    allows_gameplay(app_state.map(|state| *state.get()))
}

/// 在固定循环前按已生效的应用状态同步时钟。最小 App 可以缺少时间插件。
fn sync_simulation_clocks(
    app_state: Res<State<AppState>>,
    virtual_time: Option<ResMut<Time<Virtual>>>,
    physics_time: Option<ResMut<Time<Physics>>>,
) {
    let state = *app_state.get();
    if let Some(mut time) = virtual_time {
        match state {
            AppState::Paused => {
                time.pause();
                time.advance_by(Duration::ZERO);
            }
            AppState::MainMenu | AppState::Running => time.unpause(),
        }
    }
    if let Some(mut time) = physics_time {
        if allows_gameplay(Some(state)) {
            time.unpause();
        } else {
            time.pause();
            // Avian 仍可能读取上一非零 delta，状态入口必须立即清零。
            time.advance_by(Duration::ZERO);
        }
    }
}

#[cfg(test)]
mod tests;
