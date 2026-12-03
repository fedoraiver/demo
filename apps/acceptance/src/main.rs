//! 使用独立 BRP 工具运行无窗游戏验收。

use std::path::PathBuf;

use bevy::{
    camera::RenderTarget,
    log::LogPlugin,
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};
use bevy_acceptance_test::{AcceptanceCamera, AcceptancePlugin};
use bevy_enhanced_input::EnhancedInputPlugin;

#[path = "../../../src/audio/mod.rs"]
mod audio;
#[path = "../../../src/character/mod.rs"]
mod character;
#[path = "../../../src/first_person/mod.rs"]
mod first_person;
#[path = "../../../src/game_flow/mod.rs"]
mod game_flow;
#[path = "../../../src/item_interaction/mod.rs"]
mod item_interaction;
#[path = "../../../src/physics/mod.rs"]
mod physics;
#[path = "../../../src/scene_assembly/mod.rs"]
mod scene_assembly;
#[path = "../../../src/session_log/mod.rs"]
mod session_log;
#[path = "../../../src/settings/mod.rs"]
mod settings;
#[path = "../../../src/ui/mod.rs"]
mod ui;

fn main() -> AppExit {
    let acceptance = match AcceptancePlugin::from_env() {
        Ok(acceptance) => acceptance,
        Err(error) => {
            eprintln!("demo-acceptance: {error}");
            return AppExit::error();
        }
    };
    let input_window = acceptance.input_window_plugin();
    let runner = acceptance.runner_plugin();

    let (logging, session) = match session_log::SessionLogPlugin::prepare() {
        Ok(session) => session,
        Err(error) => {
            eprintln!("Failed to initialize session logging: {error}");
            return AppExit::error();
        }
    };
    let mut app = App::new();
    // 日志先于引擎插件安装，记录插件构建阶段的事件。
    app.add_plugins(logging);
    // 远程插件先于渲染子应用，只向主世界开放 BRP。
    app.add_plugins((acceptance, runner)).add_plugins(
        DefaultPlugins
            .build()
            .disable::<LogPlugin>()
            .disable::<bevy::audio::AudioPlugin>()
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<bevy::gilrs::GilrsPlugin>()
            .set(input_window),
    );
    // 菜单和游戏交替创建默认 UI 相机，验收工具捕获当前相机。
    app.register_required_components_with::<IsDefaultUiCamera, AcceptanceCamera>(|| {
        AcceptanceCamera
    });
    app.insert_resource(Time::<Fixed>::from_hz(game_flow::FIXED_SIMULATION_HZ))
        .add_plugins(EnhancedInputPlugin);
    app.add_plugins((
        game_flow::GameFlowPlugin,
        settings::GameSettingsPlugin,
        physics::GamePhysicsPlugin,
        character::CharacterPlugin,
        item_interaction::ItemInteractionPlugin,
        first_person::FirstPersonPlugin,
        scene_assembly::SceneAssemblyPlugin,
        ui::GameUiPlugin,
        audio::GameAudioPlugin,
    ));
    if let Some(directory) = std::env::var_os("DEMO_ACCEPTANCE_MAP_FRAMES") {
        app.insert_resource(MapFrameCapture {
            directory: directory.into(),
            opening: 0,
            frame: 0,
        })
        .add_systems(Last, capture_map_opening_frames);
    }
    let exit = app.run();
    drop(app);
    if let Err(error) = session.record_exit(&exit) {
        eprintln!("Failed to flush session log on exit: {error}");
        return AppExit::error();
    }
    exit
}

/// 验收进程可逐帧保存地图开场，避免 BRP 等待读回时错过中间帧。
#[derive(Resource)]
struct MapFrameCapture {
    directory: PathBuf,
    opening: u32,
    frame: u32,
}

fn capture_map_opening_frames(
    mut commands: Commands,
    mut capture: ResMut<MapFrameCapture>,
    maps: Query<(), With<ui::MapOverlay>>,
    targets: Query<&RenderTarget, With<AcceptanceCamera>>,
) {
    if maps.is_empty() {
        capture.frame = 0;
        return;
    }
    if capture.frame == 0 {
        capture.opening += 1;
    }
    capture.frame = (capture.frame + 1).min(101);
    if matches!(capture.frame, 1..=5 | 100)
        && let Ok(RenderTarget::Image(target)) = targets.single()
    {
        let path = capture.directory.join(format!(
            "map-open-{:02}-frame-{:03}.png",
            capture.opening, capture.frame
        ));
        commands
            .spawn((
                Name::new("Map opening screenshot"),
                Screenshot::image(target.handle.clone()),
            ))
            .observe(save_to_disk(path));
    }
}
