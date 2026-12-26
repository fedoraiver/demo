mod clocks {
    use std::time::Duration;

    use avian3d::prelude::{Collider, LinearVelocity, Physics, PhysicsTime, Position, RigidBody};
    use bevy::{prelude::*, state::app::StatesPlugin, time::TimeUpdateStrategy};

    use super::super::{AppState, FIXED_SIMULATION_HZ, GameFlowPlugin};
    use crate::{
        character::CharacterPlugin, item_interaction::ItemInteractionPlugin,
        physics::GamePhysicsPlugin,
    };

    #[test]
    fn state_lifecycle_runs_in_an_app_without_clock_resources() {
        let mut app = App::new();
        app.add_plugins((StatesPlugin, GameFlowPlugin));
        app.update();
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::MainMenu
        );

        for state in [AppState::Running, AppState::Paused, AppState::MainMenu] {
            app.world_mut()
                .resource_mut::<NextState<AppState>>()
                .set(state);
            app.update();
            assert_eq!(app.world().resource::<State<AppState>>().get(), &state);
        }
        assert!(!app.world().contains_resource::<Time<Virtual>>());
        assert!(!app.world().contains_resource::<Time<Physics>>());
    }

    #[test]
    fn pause_freezes_actual_physics_immediately_and_resume_does_not_catch_up() {
        // 使用真实 Avian 调度和单个几何刚体，直接检查每次 app.update 返回后的位姿。
        let mut app = App::new();
        let fixed_time = Time::<Fixed>::from_hz(FIXED_SIMULATION_HZ);
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            StatesPlugin,
            GameFlowPlugin,
            GamePhysicsPlugin,
            CharacterPlugin,
            ItemInteractionPlugin,
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(fixed_time.timestep()))
        .insert_resource(fixed_time);
        app.finish();
        app.cleanup();
        app.update();
        // 初始主菜单在渲染帧间推进虚拟时间，物理从启动时就暂停。
        assert!(app.world().resource::<Time<Physics>>().is_paused());
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Running);
        app.update();
        let body = app
            .world_mut()
            .spawn((
                RigidBody::Dynamic,
                Collider::cuboid(0.6, 0.6, 0.6),
                LinearVelocity(Vec3::new(2.0, 0.0, 0.0)),
                Transform::from_xyz(0.0, 10.0, 0.0),
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }
        let position = *app.world().get::<Position>(body).unwrap();
        let velocity = *app.world().get::<LinearVelocity>(body).unwrap();
        assert!(position.x > 0.0);
        assert!(velocity.y < 0.0);
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Paused);
        for _ in 0..12 {
            app.update();
            assert_eq!(*app.world().get::<Position>(body).unwrap(), position);
            assert_eq!(*app.world().get::<LinearVelocity>(body).unwrap(), velocity);
            assert_eq!(
                app.world().resource::<Time<Physics>>().delta(),
                Duration::ZERO
            );
            assert_eq!(
                app.world().resource::<Time<Virtual>>().delta(),
                Duration::ZERO
            );
        }
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Running);
        app.update();
        app.update();
        let resumed = app.world().get::<Position>(body).unwrap();
        assert!(resumed.x > position.x);
        assert!(
            resumed.x - position.x < 0.08,
            "resume must not integrate paused wall time"
        );

        // 返回菜单重新推进虚拟时钟，但遗留测试刚体也不能继续模拟。
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Paused);
        app.update();
        let position = *app.world().get::<Position>(body).unwrap();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::MainMenu);
        app.update();
        let menu_started = app.world().resource::<Time<Virtual>>().elapsed();
        for _ in 0..3 {
            app.update();
            assert_eq!(*app.world().get::<Position>(body).unwrap(), position);
            assert_eq!(
                app.world().resource::<Time<Physics>>().delta(),
                Duration::ZERO
            );
        }
        assert!(app.world().resource::<Time<Virtual>>().elapsed() > menu_started);
    }
}

#[cfg(feature = "acceptance-test")]
mod remote_contract {
    //! 使用原生 BRP 处理器验证 Demo 的业务反射接口。

    use avian3d::prelude::{LinearVelocity, Position};
    use bevy::{
        prelude::*,
        reflect::TypePath,
        remote::{RemoteMethodSystemId, RemoteMethods, RemotePlugin},
    };
    use serde_json::{Value, json};

    use crate::{
        character::{Character, CharacterMotion},
        game_flow::AppState,
        session_log::SessionLogInfo,
        settings::{GameSettings, SettingKey, SettingsDraft},
        ui::{MenuButton, UiAction},
    };

    fn fixture() -> App {
        let mut app = App::new();
        app.add_plugins(RemotePlugin::default());
        app
    }

    fn request(app: &mut App, method: &str, params: Value) -> Value {
        let Some(RemoteMethodSystemId::Instant(handler)) =
            app.world().resource::<RemoteMethods>().get(method).copied()
        else {
            panic!("missing instant BRP method: {method}");
        };
        app.world_mut()
            .run_system_with(handler, Some(params))
            .unwrap()
            .unwrap()
    }

    #[test]
    fn native_reads_game_resources_and_menu_actions() {
        let mut app = fixture();
        app.insert_resource(State::new(AppState::MainMenu))
            .register_type::<State<AppState>>()
            .init_resource::<GameSettings>()
            .init_resource::<SettingsDraft>()
            .insert_resource(SessionLogInfo {
                id: "test-id".to_string(),
                path: "logs/test.log".to_string(),
            });
        let button = app
            .world_mut()
            .spawn(MenuButton {
                action: UiAction::Adjust(SettingKey::FrameRate, 1),
                index: 0,
            })
            .id();

        let mut read_resource = |resource: &str| {
            request(
                &mut app,
                "world.get_resources",
                json!({"resource": resource}),
            )["value"]
                .clone()
        };
        assert_eq!(
            read_resource(State::<AppState>::type_path()),
            json!("MainMenu")
        );
        let settings = read_resource(GameSettings::type_path());
        let draft = read_resource(SettingsDraft::type_path());
        assert_eq!(settings["max_fps"], draft["max_fps"]);
        assert_eq!(
            read_resource(SessionLogInfo::type_path()),
            json!({"id": "test-id", "path": "logs/test.log"})
        );
        let component = MenuButton::type_path();
        let button = request(
            &mut app,
            "world.get_components",
            json!({"entity": button, "components": [component], "strict": true}),
        );
        assert_eq!(
            button[component]["action"],
            json!({"Adjust": ["FrameRate", 1]})
        );
    }

    #[test]
    fn native_reads_auto_registered_gameplay_and_physics_components() {
        let mut app = fixture();
        let character = app
            .world_mut()
            .spawn((
                Character,
                CharacterMotion { grounded: true },
                Position(Vec3::new(1.0, 2.0, 3.0)),
                LinearVelocity(Vec3::new(4.0, 5.0, 6.0)),
            ))
            .id();
        let motion = CharacterMotion::type_path();
        let position = Position::type_path();
        let velocity = LinearVelocity::type_path();
        let components = request(
            &mut app,
            "world.get_components",
            json!({"entity": character, "components": [motion, position, velocity], "strict": true}),
        );
        assert_eq!(components[motion]["grounded"], json!(true));
        assert_eq!(components[position], json!([1.0, 2.0, 3.0]));
        assert_eq!(components[velocity], json!([4.0, 5.0, 6.0]));
    }
}

mod initialization_tests {
    //! 通过实际功能插件的无窗口装配验证启动日志的归属、内容和一次性生命周期。

    use std::{fs, sync::Arc, time::Duration};

    use bevy::{
        asset::AssetPlugin,
        ecs::schedule::SingleThreadedExecutor,
        input::InputPlugin,
        log::{tracing, tracing_subscriber},
        prelude::*,
        render::RenderApp,
        shader::Shader,
        time::TimeUpdateStrategy,
        window::ExitCondition,
    };
    #[cfg(feature = "inspector")]
    use bevy_inspector_egui::{bevy_egui::EguiPlugin, quick::WorldInspectorPlugin};
    use uuid::Uuid;

    #[cfg(feature = "inspector")]
    use crate::inspector::InspectorPlugin;
    use crate::{
        character::CharacterPlugin, game_flow::AppState, item_interaction::ItemInteractionPlugin,
        physics::GamePhysicsPlugin, settings::GameSettingsPlugin, settings::PrototypeConfig,
    };

    #[test]
    fn startup_logs_preserve_targets_and_config_and_run_once() {
        const CHILD: &str = "DEMO_STARTUP_LOG_TEST_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let contents = capture_initialization_logs();
            assert_initialization_logs(&contents);
            return;
        }

        // 和其他 Bevy 测试隔离 tracing 调用点，确保局部订阅器能收齐启动事件。
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "game_flow::tests::initialization_tests::startup_logs_preserve_targets_and_config_and_run_once",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{stdout}\n{stderr}");
        assert!(stdout.contains("running 1 test"), "{stdout}");
    }

    /// 只安装必要的时间、输入消息和资产存储；WindowPlugin 不生成窗口，也不安装原生后端。
    fn test_app() -> App {
        let mut app = App::new();
        app.insert_resource(PrototypeConfig {
            move_speed: 7.0,
            ..default()
        })
        .insert_resource(Time::<Fixed>::from_seconds(0.5))
        .add_plugins((
            MinimalPlugins,
            TransformPlugin,
            InputPlugin,
            AssetPlugin::default(),
            WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            },
        ))
        .init_asset::<Image>()
        .init_asset::<Shader>()
        // 在主菜单执行 Startup，避免日志测试推进逐帧玩法。
        .insert_resource(State::new(AppState::MainMenu))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
        .add_plugins((
            GamePhysicsPlugin,
            CharacterPlugin,
            ItemInteractionPlugin,
            GameSettingsPlugin,
        ));

        #[cfg(feature = "inspector")]
        {
            app.add_plugins(InspectorPlugin);
            assert!(app.is_plugin_added::<EguiPlugin>());
            assert!(app.is_plugin_added::<WorldInspectorPlugin>());
        }

        // 功能注册保留已有资源，Startup 则必须读取注册完成后的最终资源值。
        assert_eq!(app.world().resource::<PrototypeConfig>().move_speed, 7.0);
        assert_eq!(
            app.world().resource::<Time<Fixed>>().timestep(),
            Duration::from_millis(500)
        );
        app.insert_resource(custom_config())
            .insert_resource(Time::<Fixed>::from_seconds(0.25))
            .edit_schedule(Startup, |schedule| {
                // 局部 subscriber 只覆盖当前线程，启动系统显式串行以完整捕获记录。
                schedule.set_executor(SingleThreadedExecutor::new());
            });
        app.finish();
        app.cleanup();
        assert!(app.get_sub_app(RenderApp).is_none());
        assert!(!app.is_plugin_added::<bevy::winit::WinitPlugin>());
        app
    }

    fn custom_config() -> PrototypeConfig {
        PrototypeConfig {
            move_speed: 9.0,
            acceleration: 36.0,
            character_mass: 75.0,
            item_mass: 3.0,
            ..default()
        }
    }

    /// 不直接调用日志函数：注册真实插件并执行多次完整 update，检查不会提前或重复输出。
    fn capture_initialization_logs() -> String {
        let directory = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
            .join("../../tmp/initialization-log-tests");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join(format!("{}.log", Uuid::new_v4()));
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(Arc::new(fs::File::create_new(&path).unwrap()))
            .finish();

        tracing::subscriber::with_default(subscriber, || {
            let mut app = test_app();
            let before_startup = fs::read_to_string(&path).unwrap();
            for message in [
                "Prototype gameplay initialized",
                "Fixed simulation timestep initialized",
                "World inspector enabled",
            ] {
                assert!(!before_startup.contains(message), "{before_startup}");
            }
            for _ in 0..3 {
                app.update();
            }
            assert_eq!(
                app.world_mut().query::<&Window>().iter(app.world()).count(),
                0
            );
            assert_eq!(
                app.world_mut().query::<&Camera>().iter(app.world()).count(),
                0
            );
        });

        let contents = fs::read_to_string(&path).unwrap();
        fs::remove_file(path).unwrap();
        contents
    }

    fn assert_initialization_logs(contents: &str) {
        for (target, message, fields) in [
            (
                "demo::gameplay",
                "Prototype gameplay initialized",
                vec![
                    // ?config 格式化的是 Res 包装；逐项核对配置，避免假设包装的 Debug 外观。
                    "config=",
                    "PrototypeConfig",
                    "move_speed: 9.0",
                    "acceleration: 36.0",
                    "braking_acceleration: 45.0",
                    "air_acceleration: 6.0",
                    "jump_speed: 5.0",
                    "gravity: 9.81",
                    "pickup_radius: 1.8",
                    "hold_offset: Vec3(0.0, 1.0, -0.9)",
                    "ground_y: 0.0",
                    "item_half_height: 0.3",
                    "character_mass: 75.0",
                    "character_height: 1.9",
                    "character_radius: 0.32",
                    "item_mass: 3.0",
                    "physics_engine=\"avian3d\"",
                    "character_body=\"dynamic\"",
                    "item_body=\"dynamic_free_shared_held\"",
                    "grip_mode=\"shared_body\"",
                    "release_mode=\"preserve_velocity\"",
                ],
            ),
            (
                "demo::settings",
                "Fixed simulation timestep initialized",
                vec!["simulation_hz=4"],
            ),
            #[cfg(feature = "inspector")]
            (
                "demo::inspector",
                "World inspector enabled",
                vec![
                    "plugin=\"WorldInspectorPlugin\"",
                    "reason=\"initialization\"",
                ],
            ),
        ] {
            let records: Vec<_> = contents
                .lines()
                .filter(|line| line.contains(message))
                .collect();
            assert_eq!(
                records.len(),
                1,
                "Unexpected startup log count for {message}: {contents}"
            );
            let record = records[0];
            assert!(
                record.contains("INFO") && record.contains(target),
                "{record}"
            );
            for field in fields {
                assert!(record.contains(field), "Missing {field}: {record}");
            }
        }
    }
}
