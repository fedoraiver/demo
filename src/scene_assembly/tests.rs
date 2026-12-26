//! 直接检查灰盒几何、物理身体、真实动作绑定与会话清理，不安装窗口或渲染器。

use std::{fs, path::PathBuf, time::Duration};

use avian3d::prelude::{CollisionLayers, LinearVelocity, Position};
use bevy::{
    asset::AssetPlugin,
    camera::primitives::Aabb,
    ecs::{relationship::Relationship, schedule::SingleThreadedExecutor},
    input::{
        ButtonState, InputPlugin,
        keyboard::{Key, KeyboardInput},
    },
    log::{tracing, tracing_subscriber},
    mesh::VertexAttributeValues,
    scene::ScenePlugin,
    state::app::StatesPlugin,
    time::TimeUpdateStrategy,
    window::{CursorOptions, PrimaryWindow},
};
use bevy_enhanced_input::prelude::EnhancedInputPlugin;

use super::*;
use crate::{
    character::CharacterPlugin,
    first_person::{ControlsCharacter, FirstPersonPlugin},
    game_flow::GameFlowPlugin,
    item_interaction::{HeldBy, HeldTarget, ItemInteractionPlugin},
    physics::{GamePhysicsLayer, GamePhysicsPlugin},
};

fn scene_app(with_states: bool) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        ScenePlugin,
        TransformPlugin,
        InputPlugin,
        EnhancedInputPlugin,
    ))
    .init_asset::<Mesh>()
    .init_asset::<StandardMaterial>()
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
    .insert_resource(Time::<Fixed>::from_hz(60.0))
    .add_plugins((
        GamePhysicsPlugin,
        CharacterPlugin,
        ItemInteractionPlugin,
        FirstPersonPlugin,
        SceneAssemblyPlugin,
    ));
    if with_states {
        app.add_plugins((StatesPlugin, GameFlowPlugin));
    } else {
        crate::game_flow::configure_feature_order(&mut app);
    }
    // Window 仅提供捕获与动作路由所需的 ECS 数据，不安装窗口后端。
    app.world_mut().spawn((
        Name::new("Test input window"),
        Window {
            focused: true,
            ..default()
        },
        CursorOptions::default(),
        PrimaryWindow,
    ));
    app.finish();
    app.cleanup();
    app
}

fn fixed_steps(app: &mut App, count: usize) {
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    for _ in 0..count {
        app.update();
    }
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
}

fn change_state(app: &mut App, state: AppState) {
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(state);
    app.update();
}

fn key(app: &mut App, state: ButtonState) {
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::KeyE,
        logical_key: Key::Character("e".into()),
        state,
        text: None,
        repeat: false,
        window,
    });
}

#[test]
fn startup_spawns_complete_geometry_bodies_and_controller() {
    const CUBE_HALF_HEIGHT_M: f32 = 0.4;
    const SIZE_TOLERANCE_M: f32 = 0.001;

    let mut app = scene_app(false);
    let mut config = app.world_mut().resource_mut::<PrototypeConfig>();
    config.ground_y = 2.0;
    config.item_half_height = CUBE_HALF_HEIGHT_M;
    let directory = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("../../tmp/scene-assembly-tests");
    fs::create_dir_all(&directory).unwrap();
    let log_path = directory.join(format!("{}.log", uuid::Uuid::new_v4()));
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .with_writer(fs::File::create_new(&log_path).unwrap())
        .finish();
    app.edit_schedule(Startup, |schedule| {
        // 局部订阅者只在测试线程接收装配日志。
        schedule.set_executor(SingleThreadedExecutor::new());
    });
    tracing::subscriber::with_default(subscriber, || app.update());
    let logs = fs::read_to_string(&log_path).unwrap();
    fs::remove_file(log_path).unwrap();
    let cubes: Vec<_> = logs
        .lines()
        .filter(|line| line.contains("Greybox cube spawned"))
        .collect();
    assert_eq!(cubes.len(), 3, "{logs}");
    assert!(
        cubes
            .iter()
            .all(|line| line.contains("size=0.8") && line.contains("session_started")),
        "{logs}"
    );
    assert!(
        logs.lines()
            .any(|line| line.contains("Greybox session spawned") && line.contains("ground_y=2")),
        "{logs}"
    );
    assert!(
        logs.lines().any(
            |line| line.contains("Keyboard controller spawned") && line.contains("player_id=1")
        ),
        "{logs}"
    );
    let world = app.world_mut();
    let config = world.resource::<PrototypeConfig>().clone();
    let (character, character_pose, body, _) = world
        .query_filtered::<(Entity, &Transform, &RigidBody, &Collider), With<Character>>()
        .single(world)
        .unwrap();
    assert_eq!(*body, RigidBody::Dynamic);
    assert_eq!(
        character_pose.translation.y,
        config.ground_y + PLAYER_SPAWN_LIFT_M
    );
    let (controlled, controlled_camera) = world
        .query::<(&ControlsCharacter, &ControlsCamera)>()
        .single(world)
        .unwrap();
    assert_eq!(controlled.character, character);
    let target = world.get::<CameraTarget>(controlled_camera.camera).unwrap();
    assert_eq!(target.character, character);
    assert!(
        world
            .get::<IsDefaultUiCamera>(controlled_camera.camera)
            .is_some()
    );

    let (ground_pose, ground_collider, ground_mesh, layers) = world
        .query_filtered::<(&Transform, &Collider, &Mesh3d, &CollisionLayers), With<RigidBody>>()
        .iter(world)
        .find(|(_, _, _, layers)| layers.memberships.has_all(GamePhysicsLayer::World))
        .unwrap();
    let bounds = ground_collider.shape_scaled().compute_local_aabb();
    assert!((ground_pose.translation.y + bounds.maxs.y - config.ground_y).abs() < 0.001);
    assert!((bounds.extents().x - GROUND_SIZE_M).abs() < 0.001);
    assert!((bounds.extents().z - GROUND_SIZE_M).abs() < 0.001);
    assert_eq!(*layers, world_collision_layers());
    assert!(
        world
            .resource::<Assets<Mesh>>()
            .get(&ground_mesh.0)
            .is_some()
    );

    let items: Vec<_> = world
        .query_filtered::<(&Transform, &Collider, &RigidBody, &Mesh3d, &CarryGrip), With<Pickable>>(
        )
        .iter(world)
        .collect();
    assert_eq!(items.len(), 3);
    let expected_half_extents = Vec3::splat(CUBE_HALF_HEIGHT_M);
    for (pose, collider, body, mesh, grip) in items {
        assert_eq!(*body, RigidBody::Dynamic);
        let bounds = collider.shape_scaled().compute_local_aabb();
        assert!(
            bounds
                .mins
                .abs_diff_eq(-expected_half_extents, SIZE_TOLERANCE_M)
        );
        assert!(
            bounds
                .maxs
                .abs_diff_eq(expected_half_extents, SIZE_TOLERANCE_M)
        );
        assert!((pose.translation.y + bounds.mins.y - config.ground_y).abs() < SIZE_TOLERANCE_M);
        assert!(grip.offset.abs_diff_eq(
            config.hold_offset + Vec3::Y * CUBE_HALF_HEIGHT_M,
            SIZE_TOLERANCE_M,
        ));

        let mesh = world.resource::<Assets<Mesh>>().get(&mesh.0).unwrap();
        let VertexAttributeValues::Float32x3(positions) =
            mesh.try_attribute(Mesh::ATTRIBUTE_POSITION).unwrap()
        else {
            panic!("Expected Float32x3 vertex positions for a cube");
        };
        let mesh_bounds = Aabb::enclosing(positions.iter().copied().map(Vec3::from_array)).unwrap();
        assert!(Vec3::from(mesh_bounds.min()).abs_diff_eq(bounds.mins, SIZE_TOLERANCE_M));
        assert!(Vec3::from(mesh_bounds.max()).abs_diff_eq(bounds.maxs, SIZE_TOLERANCE_M));
    }
    assert_eq!(world.query::<&DirectionalLight>().iter(world).count(), 1);
    assert_eq!(world.query::<&Camera3d>().iter(world).count(), 1);
}

#[test]
fn default_scene_settles_on_ground_and_real_e_binding_picks_up_and_releases_nearest_cube() {
    let mut app = scene_app(false);
    app.update();
    fixed_steps(&mut app, 90);
    let character = app
        .world_mut()
        .query_filtered::<Entity, With<Character>>()
        .single(app.world())
        .unwrap();
    let pose = app.world().get::<Position>(character).unwrap();
    assert!(
        pose.y.abs() < 0.05,
        "Player must stand on the generated ground"
    );
    assert!(
        app.world()
            .get::<CharacterMotion>(character)
            .unwrap()
            .grounded
    );
    for position in app
        .world_mut()
        .query_filtered::<&Position, With<Item>>()
        .iter(app.world())
    {
        assert!((position.y - 0.3).abs() < 0.05);
    }

    key(&mut app, ButtonState::Pressed);
    fixed_steps(&mut app, 45);
    let (item, held) = app
        .world_mut()
        .query::<(Entity, &HeldBy)>()
        .single(app.world())
        .unwrap();
    assert_eq!(held.get(), character);
    assert!(app.world().get::<HeldTarget>(item).is_some());
    key(&mut app, ButtonState::Released);
    fixed_steps(&mut app, 1);
    key(&mut app, ButtonState::Pressed);
    fixed_steps(&mut app, 1);
    assert!(app.world().get::<HeldBy>(item).is_none());
    assert!(app.world().get::<HeldTarget>(item).is_none());
    assert_eq!(
        app.world().get::<RigidBody>(item),
        Some(&RigidBody::Dynamic)
    );
    assert!(app.world().get::<LinearVelocity>(item).is_some());
}

#[test]
fn pause_retains_session_and_return_to_menu_cleans_all_session_entities_before_restart() {
    let mut app = scene_app(true);
    app.update();
    assert_eq!(
        app.world_mut()
            .query::<&Character>()
            .iter(app.world())
            .count(),
        0
    );
    assert_eq!(
        app.world_mut()
            .query::<&Camera3d>()
            .iter(app.world())
            .count(),
        0
    );
    change_state(&mut app, AppState::Running);
    let world = app.world_mut();
    let session: Vec<_> = world
        .query::<(Entity, &DespawnOnEnter<AppState>, Option<&Name>)>()
        .iter(world)
        .map(|(entity, cleanup, name)| {
            assert_eq!(cleanup.0, AppState::MainMenu);
            assert!(name.is_some_and(|name| !name.as_str().is_empty()));
            entity
        })
        .collect();
    assert_eq!(session.len(), 8);
    let entity_count = app.world().entities().len();
    change_state(&mut app, AppState::Paused);
    change_state(&mut app, AppState::Running);
    assert_eq!(app.world().entities().len(), entity_count);
    for &entity in &session {
        assert!(app.world().get_entity(entity).is_ok());
    }

    change_state(&mut app, AppState::MainMenu);
    for entity in session {
        assert!(app.world().get_entity(entity).is_err());
    }
    assert_eq!(
        app.world_mut()
            .query::<&Character>()
            .iter(app.world())
            .count(),
        0
    );
    assert_eq!(
        app.world_mut().query::<&Item>().iter(app.world()).count(),
        0
    );
    change_state(&mut app, AppState::Running);
    assert_eq!(
        app.world_mut()
            .query::<&Character>()
            .iter(app.world())
            .count(),
        1
    );
    assert_eq!(
        app.world_mut().query::<&Item>().iter(app.world()).count(),
        3
    );
    assert_eq!(
        app.world_mut()
            .query::<&Camera3d>()
            .iter(app.world())
            .count(),
        1
    );
    assert_eq!(app.world().entities().len(), entity_count);
}
