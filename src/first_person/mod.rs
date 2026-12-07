//! 第一人称控制：设备动作路由到角色，捕获、朝向与镜头各自同步。

use std::f32::consts::TAU;

use avian3d::prelude::{Position, Rotation};
use bevy::{
    input::InputSystems,
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow, WindowFocused},
};
use bevy_enhanced_input::prelude::{
    ContextActivity, EnhancedInputSystems, Fire, InputContextAppExt,
};
#[cfg(feature = "inspector")]
use bevy_inspector_egui::bevy_egui::{
    EguiContextSettings, EguiInput, EguiPreUpdateSet, PrimaryEguiContext,
};

use crate::{
    character::{Character, CharacterIntent},
    game_flow::{AppState, FixedGameplaySystems, PresentationSystems, gameplay_running},
    settings::GameSettings,
};

mod actions;
mod camera;
mod capture;
mod facing;
mod queries;

pub(crate) use actions::{GameplayContext, spawn_keyboard_controller};
use actions::{
    LookAction, clear_cancelled_movement, clear_completed_movement, record_movement,
    request_interaction, request_jump,
};
use camera::{follow_first_person_camera, on_camera_look, sync_character_visibility};
use capture::sync_mouse_capture;
use facing::sync_character_facing;
use queries::{CaptureCamera, CaptureController, ControllerTargets};

const EYE_HEIGHT_M: f32 = 1.65;
const PITCH_LIMIT_DEGREES: f32 = 85.0;

/// 独立于本次运行实体标识的玩家身份。
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    any(feature = "inspector", feature = "acceptance-test"),
    derive(Reflect),
    reflect(Component)
)]
pub(crate) struct PlayerId {
    pub id: u64,
}

/// 控制者当前关联的角色，设备和角色状态分别保存。
#[derive(Component)]
#[relationship(relationship_target = CharacterControllers)]
pub(crate) struct ControlsCharacter {
    pub character: Entity,
}

/// Bevy 自动维护的角色控制者集合，业务代码只读取。
#[derive(Component)]
#[relationship_target(relationship = ControlsCharacter)]
pub(crate) struct CharacterControllers {
    controllers: Vec<Entity>,
}

/// 控制者当前关联的第一人称相机。
#[derive(Component)]
#[relationship(relationship_target = CameraControllers)]
pub(crate) struct ControlsCamera {
    pub camera: Entity,
}

/// Bevy 自动维护的相机控制者集合，业务代码只读取。
#[derive(Component)]
#[relationship_target(relationship = ControlsCamera)]
pub(crate) struct CameraControllers {
    controllers: Vec<Entity>,
}

/// 相机跟随的角色，与可编辑的观察状态分别保存。
#[derive(Component)]
#[relationship(relationship_target = CharacterCameras)]
pub(crate) struct CameraTarget {
    pub character: Entity,
}

/// Bevy 自动维护的角色相机集合，不随角色销毁相机实体。
#[derive(Component)]
#[relationship_target(relationship = CameraTarget)]
pub(crate) struct CharacterCameras {
    cameras: Vec<Entity>,
}

/// 相机仅隐藏受控角色的视觉子树。
#[derive(Component, Default, Clone)]
#[cfg_attr(
    any(feature = "inspector", feature = "acceptance-test"),
    derive(Reflect),
    reflect(Component)
)]
pub(crate) struct CharacterVisual;

/// 观察角度的唯一来源；有向转角保留到下一次安全朝向同步。
#[derive(Component)]
#[cfg_attr(
    any(feature = "inspector", feature = "acceptance-test"),
    derive(Reflect),
    reflect(Component)
)]
pub(crate) struct FirstPersonCamera {
    yaw: f32,
    pending_yaw_delta: f32,
    pitch: f32,
    eye_height: f32,
}

impl Default for FirstPersonCamera {
    /// 初始平视，眼位相对角色脚底保持固定高度。
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pending_yaw_delta: 0.0,
            pitch: 0.0,
            eye_height: EYE_HEIGHT_M,
        }
    }
}

impl FirstPersonCamera {
    /// 根据角色世界位置派生镜头姿态。
    pub(crate) fn transform(&self, target_position: Vec3) -> Transform {
        Transform::from_translation(target_position + Vec3::Y * self.eye_height)
            .with_rotation(Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(-self.pitch))
    }

    /// 根据观察位移对应的弧度增量计算受限的俯仰角。
    fn pitch_after_look(&self, delta_radians: f32) -> f32 {
        (self.pitch + delta_radians).clamp(
            -PITCH_LIMIT_DEGREES.to_radians(),
            PITCH_LIMIT_DEGREES.to_radians(),
        )
    }
}

/// 每个相机的捕获状态；恢复捕获的第一帧跳过自由光标位移。
#[derive(Component, Default)]
#[cfg_attr(
    any(feature = "inspector", feature = "acceptance-test"),
    derive(Reflect),
    reflect(Component)
)]
pub(crate) struct MouseLookState {
    active: bool,
    initialized: bool,
    skip_motion: bool,
    target_available: bool,
}

/// 注册第一人称动作、捕获、朝向与镜头，不安装输入基础设施或物理插件。
pub(crate) struct FirstPersonPlugin;

impl Plugin for FirstPersonPlugin {
    fn build(&self, app: &mut App) {
        register_input_actions(app);
        let capture = sync_mouse_capture
            .after(InputSystems)
            .before(EnhancedInputSystems::Prepare);
        #[cfg(feature = "inspector")]
        let capture = capture
            .after(EguiPreUpdateSet::InitContexts)
            .before(EguiPreUpdateSet::ProcessInput);
        app.init_resource::<GameSettings>()
            .add_message::<WindowFocused>();
        app.world_mut().spawn((
            Name::new("Apply first-person camera look"),
            Observer::new(on_camera_look),
        ));
        app.add_systems(PreUpdate, capture)
            .add_systems(
                FixedUpdate,
                sync_character_facing
                    .in_set(FixedGameplaySystems::Facing)
                    .run_if(gameplay_running),
            )
            .add_systems(
                RunFixedMainLoop,
                (
                    sync_character_facing.in_set(PresentationSystems::Facing),
                    follow_first_person_camera.in_set(PresentationSystems::Camera),
                    sync_character_visibility.in_set(PresentationSystems::Visibility),
                )
                    .run_if(gameplay_running),
            )
            .add_systems(OnEnter(AppState::MainMenu), suspend_controls)
            .add_systems(OnEnter(AppState::Paused), suspend_controls)
            .add_systems(OnEnter(AppState::Running), resume_capture);
    }
}

fn register_input_actions(app: &mut App) {
    app.add_input_context::<GameplayContext>();
    let world = app.world_mut();
    world.spawn((
        Name::new("Record character movement input"),
        Observer::new(record_movement),
    ));
    world.spawn((
        Name::new("Clear completed movement input"),
        Observer::new(clear_completed_movement),
    ));
    world.spawn((
        Name::new("Clear cancelled movement input"),
        Observer::new(clear_cancelled_movement),
    ));
    world.spawn((
        Name::new("Request character jump"),
        Observer::new(request_jump),
    ));
    world.spawn((
        Name::new("Request item interaction"),
        Observer::new(request_interaction),
    ));
}

fn suspend_controls(
    mut commands: Commands,
    controllers: Query<Entity, With<GameplayContext>>,
    mut captures: Query<&mut MouseLookState>,
    mut cursors: Query<&mut CursorOptions>,
) {
    for entity in &controllers {
        commands
            .entity(entity)
            .insert(ContextActivity::<GameplayContext>::INACTIVE);
    }
    for mut capture in &mut captures {
        capture.active = false;
        capture.skip_motion = true;
    }
    for mut cursor in &mut cursors {
        cursor.visible = true;
        cursor.grab_mode = CursorGrabMode::None;
    }
}

fn resume_capture(mut captures: Query<&mut MouseLookState>) {
    for mut capture in &mut captures {
        capture.initialized = false;
        capture.skip_motion = true;
    }
}

#[cfg(test)]
mod tests;
