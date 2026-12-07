//! 玩家设置与共享原型参数；配置、草稿和渲染限帧在同一功能边界注册。

mod config;
mod draft;
mod prototype;

use bevy::{
    prelude::*,
    settings::{SaveSettingsSync, SettingsPlugin},
};
use bevy_framepace::{FramepaceSettings, Limiter};
use config::{FpsLimit, SETTINGS_APP_NAME};

pub use config::{
    AudioSettings, CameraSettings, DEFAULT_MOUSE_SENSITIVITY_UNITS, GameSettings, MAX_AUDIO_VOLUME,
    MAX_MOUSE_SENSITIVITY_MULTIPLIER, MIN_MOUSE_SENSITIVITY_UNITS, MOUSE_SENSITIVITY_PER_UNIT,
    MOUSE_SENSITIVITY_STEP, MOUSE_SENSITIVITY_STEPS_PER_UNIT,
};
#[cfg(test)]
pub(crate) use config::{DEFAULT_MOUSE_SENSITIVITY, MAX_MOUSE_SENSITIVITY, MIN_MOUSE_SENSITIVITY};
pub(crate) use draft::{
    DraftValidationError, adjust_draft, normalize_draft_sensitivity,
    set_draft_sensitivity_multiplier, set_draft_sensitivity_text, set_draft_volume,
};
pub use draft::{SettingKey, SettingsDraft};
pub use prototype::PrototypeConfig;

/// 加载玩家设置并初始化原型参数与渲染限帧。
pub struct GameSettingsPlugin;

impl Plugin for GameSettingsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(SettingsPlugin::new(SETTINGS_APP_NAME))
            .init_resource::<PrototypeConfig>();

        let settings = app.world().resource::<GameSettings>();
        info!(target: "demo::settings", max_fps = settings.max_fps.get(),
            camera_mouse_sensitivity = settings.camera.mouse_sensitivity,
            camera_invert_y = settings.camera.invert_y,
            audio_master_volume = settings.audio.master_volume,
            audio_ui_volume = settings.audio.ui_volume,
            "Game settings initialized");
        register_frame_pacing(app);
    }
}

/// 草稿校验通过后立即更新运行设置，并排队保存。
/// `Ok(())` 表示运行设置已更新。Bevy 在命令应用时同步写盘，并通过日志报告写入失败。
pub(crate) fn apply_draft(
    draft: &SettingsDraft,
    mut settings: Mut<GameSettings>,
    commands: &mut Commands,
) -> Result<(), DraftValidationError> {
    let updated = draft.to_settings().inspect_err(|error| {
        warn!(target: "demo::settings", %error, reason = "invalid_settings_input", "Settings input validation failed");
    })?;

    info!(target: "demo::settings",
        max_fps_before = settings.max_fps.get(), max_fps_after = updated.max_fps.get(),
        sensitivity_before = settings.camera.mouse_sensitivity, sensitivity_after = updated.camera.mouse_sensitivity,
        invert_y_before = settings.camera.invert_y, invert_y_after = updated.camera.invert_y,
        master_volume_before = settings.audio.master_volume, master_volume_after = updated.audio.master_volume,
        ui_volume_before = settings.audio.ui_volume, ui_volume_after = updated.audio.ui_volume,
        reason = "settings_apply", "Game settings applied");
    *settings = updated;
    commands.queue(SaveSettingsSync::Always);
    Ok(())
}

fn register_frame_pacing(app: &mut App) {
    app.init_resource::<FramepaceSettings>()
        .add_systems(Startup, log_simulation_timestep)
        // 菜单在 PreUpdate 应用设置，插件在 Update 同步到渲染世界。
        .add_systems(
            RunFixedMainLoop,
            apply_frame_rate_limit.in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop),
        );
}

/// 记录应用配置的固定模拟频率。
fn log_simulation_timestep(time: Res<Time<Fixed>>) {
    info!(
        target: "demo::settings",
        simulation_hz = 1.0 / time.timestep().as_secs_f64(),
        "Fixed simulation timestep initialized"
    );
}

fn apply_frame_rate_limit(
    settings: Res<GameSettings>,
    mut framepace: ResMut<FramepaceSettings>,
    mut applied_max_fps: Local<Option<FpsLimit>>,
) {
    let max_fps = settings.max_fps;
    // 只跟踪已同步的帧率上限，其他设置的变化无需重写限帧配置。
    if *applied_max_fps == Some(max_fps) {
        return;
    }

    framepace.limiter = Limiter::Manual(max_fps.minimum_frame_interval());
    info!(
        target: "demo::settings",
        max_fps_before = ?applied_max_fps.map(FpsLimit::get),
        max_fps_after = max_fps.get(),
        reason = if applied_max_fps.is_some() {
            "settings_changed"
        } else {
            "initialization"
        },
        "Frame rate limit applied"
    );
    *applied_max_fps = Some(max_fps);
}

#[cfg(test)]
mod tests;
