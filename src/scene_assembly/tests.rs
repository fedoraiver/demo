//! 直接检查街区几何、物理身体、真实动作绑定与会话清理，不安装窗口或渲染器。

use std::time::Duration;

use avian3d::prelude::{
    Collider, CollisionLayers, LinearVelocity, Position, RigidBody, SpatialQuery,
    SpatialQueryFilter,
};
use bevy::{
    asset::AssetPlugin,
    ecs::{relationship::Relationship, system::SystemState},
    input::{
        ButtonState, InputPlugin,
        keyboard::{Key, KeyboardInput},
    },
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
    physics::{GamePhysicsLayer, GamePhysicsPlugin, world_collision_layers},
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

fn key(app: &mut App, key_code: KeyCode, logical: &str, state: ButtonState) {
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key: Key::Character(logical.into()),
        state,
        text: None,
        repeat: false,
        window,
    });
}

#[test]
fn startup_spawns_helsinki_meshes_bodies_and_controller_from_bundled_data() {
    let mut app = scene_app(false);
    app.world_mut().resource_mut::<PrototypeConfig>().ground_y = 2.0;
    app.update();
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

    let (ground, ground_pose, ground_collider, ground_mesh, layers) = world
        .query_filtered::<(Entity, &Transform, &Collider, &Mesh3d, &CollisionLayers), With<RigidBody>>()
        .iter(world)
        .find(|(_, _, _, _, layers)| layers.memberships.has_all(GamePhysicsLayer::World))
        .unwrap();
    let bounds = ground_collider.shape_scaled().compute_local_aabb();
    assert_eq!(ground_pose.translation.y, config.ground_y);
    assert!(bounds.extents().x > 500.0 && bounds.extents().z > 500.0);
    assert!(bounds.extents().y > 10.0);
    assert_eq!(*layers, world_collision_layers());
    assert!(
        world
            .resource::<Assets<Mesh>>()
            .get(&ground_mesh.0)
            .is_some()
    );

    let children = world.get::<Children>(ground).unwrap();
    assert_eq!(children.len(), 3);
    let buildings = children[0];
    let water = children[1];
    let boundary = world.get::<Children>(children[2]).unwrap();
    assert_eq!(boundary.len(), 4);
    for wall in boundary.iter() {
        assert!(world.get::<Collider>(wall).is_some());
        assert_eq!(
            world.get::<CollisionLayers>(wall),
            Some(&world_collision_layers())
        );
        assert!(world.get::<Mesh3d>(wall).is_none());
    }
    assert!(world.get::<Collider>(buildings).is_some());
    assert_eq!(
        world.get::<CollisionLayers>(buildings),
        Some(&world_collision_layers())
    );
    assert!(world.get::<Collider>(water).is_none());
    for surface in [ground, buildings, water] {
        let handle = world
            .get::<MeshMaterial3d<StandardMaterial>>(surface)
            .unwrap();
        let material = world
            .resource::<Assets<StandardMaterial>>()
            .get(&handle.0)
            .unwrap();
        assert!(material.base_color_texture.is_none());
    }

    let items: Vec<_> = world
        .query_filtered::<(&Transform, &Collider, &RigidBody, &Mesh3d), With<Pickable>>()
        .iter(world)
        .collect();
    assert_eq!(items.len(), 3);
    for (pose, collider, body, mesh) in items {
        assert_eq!(*body, RigidBody::Dynamic);
        let bounds = collider.shape_scaled().compute_local_aabb();
        assert!((bounds.extents().x - 0.6).abs() < 0.001);
        assert!((pose.translation.y + bounds.mins.y - config.ground_y).abs() < 0.001);
        assert!(world.resource::<Assets<Mesh>>().get(&mesh.0).is_some());
    }
    assert_eq!(world.query::<&DirectionalLight>().iter(world).count(), 1);
    assert_eq!(world.query::<&Camera3d>().iter(world).count(), 1);
    for name in world.query::<&Name>().iter(world) {
        assert!(!name.as_str().is_empty());
    }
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
        "Player must stand on the Helsinki ground"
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

    key(&mut app, KeyCode::KeyE, "e", ButtonState::Pressed);
    fixed_steps(&mut app, 45);
    let (item, held) = app
        .world_mut()
        .query::<(Entity, &HeldBy)>()
        .single(app.world())
        .unwrap();
    assert_eq!(held.get(), character);
    assert!(app.world().get::<HeldTarget>(item).is_some());
    // 默认持物姿态须落在实际相机的竖直视锥内，避免替换模型后只剩箱顶可见。
    let (camera_pose, projection) = app
        .world_mut()
        .query_filtered::<(&Transform, &Projection), With<FirstPersonCamera>>()
        .single(app.world())
        .unwrap();
    let Projection::Perspective(projection) = projection else {
        panic!("The first-person camera must use perspective projection");
    };
    let center = camera_pose
        .compute_affine()
        .inverse()
        .transform_point3(app.world().get::<Transform>(item).unwrap().translation);
    assert!(center.z < 0.0);
    assert!(center.y.abs() < -center.z * (projection.fov * 0.5).tan());
    key(&mut app, KeyCode::KeyE, "e", ButtonState::Released);
    fixed_steps(&mut app, 1);
    key(&mut app, KeyCode::KeyE, "e", ButtonState::Pressed);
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
fn imported_streets_support_walking_and_the_cathedral_has_collision() {
    let mut app = scene_app(false);
    app.update();
    fixed_steps(&mut app, 10);
    let character = app
        .world_mut()
        .query_filtered::<Entity, With<Character>>()
        .single(app.world())
        .unwrap();
    // 向东走出原型原有的 20 米半径，确认地图实际承托角色。
    key(&mut app, KeyCode::KeyD, "d", ButtonState::Pressed);
    fixed_steps(&mut app, 420);
    key(&mut app, KeyCode::KeyD, "d", ButtonState::Released);
    fixed_steps(&mut app, 15);

    let world = app.world_mut();
    let position = world.get::<Position>(character).unwrap();
    assert!(position.x > 25.0, "Only reached {position:?}");
    assert!(world.get::<CharacterMotion>(character).unwrap().grounded);

    // 大教堂与广场位于不同高度，向下的射线应该先撞到建筑。
    let mut query = SystemState::<SpatialQuery>::new(world);
    let hit = query
        .get(world)
        .unwrap()
        .cast_ray(
            Vec3::new(-10.0, 100.0, -149.0),
            Dir3::NEG_Y,
            100.0,
            true,
            &SpatialQueryFilter::from_mask(GamePhysicsLayer::World),
        )
        .unwrap();
    assert_eq!(
        world.get::<Name>(hit.entity).unwrap().as_str(),
        "Helsinki buildings"
    );
}

#[test]
fn invisible_walls_stop_walking_at_all_four_edges_and_block_a_jump() {
    let mut app = scene_app(false);
    app.update();
    fixed_steps(&mut app, 10);
    let character = app
        .world_mut()
        .query_filtered::<Entity, With<Character>>()
        .single(app.world())
        .unwrap();

    // 每条路径穿过靠近裁切线的平缓陆地，避开建筑和岸线。
    for (start, key_code, logical, outward) in [
        (
            Vec3::new(-140.0, 9.689, -294.0),
            KeyCode::KeyW,
            "w",
            Vec3::NEG_Z,
        ),
        (
            Vec3::new(-294.0, 0.648, 182.0),
            KeyCode::KeyA,
            "a",
            Vec3::NEG_X,
        ),
        (Vec3::new(294.0, -0.201, 65.0), KeyCode::KeyD, "d", Vec3::X),
        (Vec3::new(62.0, -2.654, 294.0), KeyCode::KeyS, "s", Vec3::Z),
    ] {
        app.world_mut()
            .entity_mut(character)
            .insert((Position(start), LinearVelocity::ZERO));
        fixed_steps(&mut app, 45);
        assert!(
            app.world()
                .get::<CharacterMotion>(character)
                .unwrap()
                .grounded
        );

        key(&mut app, key_code, logical, ButtonState::Pressed);
        fixed_steps(&mut app, 145);
        let world = app.world();
        let position = world.get::<Position>(character).unwrap().0;
        let outward_position = position.dot(outward);
        let outward_speed = world.get::<LinearVelocity>(character).unwrap().dot(outward);
        assert!(
            (299.3..300.0).contains(&outward_position),
            "{key_code:?}: {position}"
        );
        assert!(outward_speed.abs() < 0.15, "{key_code:?}: {outward_speed}");
        assert!(world.get::<CharacterMotion>(character).unwrap().grounded);

        if key_code == KeyCode::KeyS {
            key(&mut app, KeyCode::Space, " ", ButtonState::Pressed);
            fixed_steps(&mut app, 18);
            let airborne = app.world().get::<Position>(character).unwrap();
            assert!(airborne.y > position.y + 0.6 && airborne.z < 300.0);
            key(&mut app, KeyCode::Space, " ", ButtonState::Released);
            fixed_steps(&mut app, 60);
            assert!(
                app.world()
                    .get::<CharacterMotion>(character)
                    .unwrap()
                    .grounded
            );
            assert!(app.world().get::<Position>(character).unwrap().z < 300.0);
        }

        key(&mut app, key_code, logical, ButtonState::Released);
        fixed_steps(&mut app, 1);
    }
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
    let session: Vec<_> = app
        .world_mut()
        .query_filtered::<Entity, With<DespawnOnEnter<AppState>>>()
        .iter(app.world())
        .collect();
    assert_eq!(session.len(), 8);
    let map_surfaces: Vec<_> = app
        .world_mut()
        .query::<(Entity, &Name)>()
        .iter(app.world())
        .filter(|(_, name)| {
            matches!(
                name.as_str(),
                "Helsinki ground" | "Helsinki buildings" | "Helsinki harbor" | "Helsinki boundary"
            ) || name.as_str().ends_with(" wall")
        })
        .map(|(entity, _)| entity)
        .collect();
    assert_eq!(map_surfaces.len(), 8);
    let entity_count = app.world().entities().len();
    change_state(&mut app, AppState::Paused);
    change_state(&mut app, AppState::Running);
    assert_eq!(app.world().entities().len(), entity_count);
    for &entity in &session {
        assert!(app.world().get_entity(entity).is_ok());
    }

    change_state(&mut app, AppState::MainMenu);
    for entity in session.into_iter().chain(map_surfaces) {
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
