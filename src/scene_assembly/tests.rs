//! 直接检查灰盒几何、物理身体、真实动作绑定与会话清理，不安装窗口或渲染器。

use std::time::Duration;

use avian3d::prelude::{CollisionLayers, Position};
use bevy::{
    asset::AssetPlugin,
    camera::primitives::MeshAabb,
    image::{ImageAddressMode, ImageSampler},
    input::{
        ButtonState, InputPlugin,
        keyboard::{Key, KeyboardInput},
    },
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
    item_interaction::{HeldBy, HeldTarget, ItemInteractionPlugin, Pickable},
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
    .init_asset::<Image>()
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

fn key(app: &mut App, key_code: KeyCode, key: &str, state: ButtonState) {
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key: Key::Character(key.into()),
        state,
        text: None,
        repeat: false,
        window,
    });
}

fn assert_ground_grid(world: &World, mesh: &Mesh3d, material: &MeshMaterial3d<StandardMaterial>) {
    let meshes = world.resource::<Assets<Mesh>>();
    let mesh = meshes.get(&mesh.0).unwrap();
    assert_eq!(
        mesh.get_aabb().unwrap().half_extents,
        Vec3A::new(50.0, 0.5, 50.0)
    );
    let VertexAttributeValues::Float32x2(uvs) = mesh.attribute(Mesh::ATTRIBUTE_UV_0).unwrap()
    else {
        panic!("Ground must carry grid texture coordinates");
    };
    let positions = mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .unwrap()
        .as_float3()
        .unwrap();
    let normals = mesh
        .attribute(Mesh::ATTRIBUTE_NORMAL)
        .unwrap()
        .as_float3()
        .unwrap();
    for ((&[x, _, z], normal), uv) in positions.iter().zip(normals).zip(uvs) {
        if normal[1] > 0.0 {
            assert_eq!(*uv, [x / 5.0, z / 5.0]);
        }
    }

    let materials = world.resource::<Assets<StandardMaterial>>();
    let texture_handle = materials
        .get(&material.0)
        .unwrap()
        .base_color_texture
        .as_ref()
        .unwrap();
    let images = world.resource::<Assets<Image>>();
    let texture = images.get(texture_handle).unwrap();
    let ImageSampler::Descriptor(sampler) = &texture.sampler else {
        panic!("Ground grid needs its own repeating sampler");
    };
    assert_eq!(sampler.address_mode_u, ImageAddressMode::Repeat);
    assert_eq!(sampler.address_mode_v, ImageAddressMode::Repeat);
    let width = texture.width() as usize;
    let pixels = texture.data.as_ref().unwrap();
    let sample = |x, y| pixels[(y * width + x) * 4];
    let cell_mid = width / 10;
    let minor_line = width / 5;
    assert!(sample(0, cell_mid) > sample(minor_line, cell_mid));
    assert!(sample(minor_line, cell_mid) > sample(cell_mid, cell_mid));
    assert_eq!(sample(minor_line, cell_mid), sample(cell_mid, minor_line));
    assert_eq!(sample(0, cell_mid), sample(width - 1, cell_mid));
    assert_eq!(
        texture.texture_descriptor.mip_level_count,
        width.ilog2() + 1
    );
    assert_eq!(pixels.len(), (4 * width * width - 1) / 3 * 4);
}

#[test]
fn startup_spawns_complete_geometry_bodies_and_controller() {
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

    let (ground_pose, ground_collider, ground_mesh, ground_material, layers, body) = world
        .query_filtered::<(
            &Transform,
            &Collider,
            &Mesh3d,
            &MeshMaterial3d<StandardMaterial>,
            &CollisionLayers,
            &RigidBody,
        ), Without<Item>>()
        .iter(world)
        .find(|(_, _, _, _, layers, _)| layers.memberships.has_all(GamePhysicsLayer::World))
        .unwrap();
    assert_eq!(*body, RigidBody::Static);
    let bounds = ground_collider.shape_scaled().compute_local_aabb();
    assert!((ground_pose.translation.y + bounds.maxs.y - config.ground_y).abs() < 0.001);
    assert!((bounds.extents().x - 100.0).abs() < 0.001);
    assert!((bounds.extents().z - 100.0).abs() < 0.001);
    assert_eq!(*layers, world_collision_layers());
    assert_ground_grid(world, ground_mesh, ground_material);

    let cubes: Vec<_> = world
        .query_filtered::<(
            &Transform,
            &Collider,
            &RigidBody,
            &Mesh3d,
            &CollisionLayers,
            Has<Pickable>,
        ), With<Item>>()
        .iter(world)
        .collect();
    assert_eq!(cubes.len(), 3);
    for (pose, collider, body, mesh, layers, pickable) in cubes {
        assert_eq!(*body, RigidBody::Static);
        assert_eq!(*layers, world_collision_layers());
        assert!(!pickable);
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
fn default_scene_supports_player_and_static_cubes_block_movement_without_pickup() {
    let mut app = scene_app(false);
    app.update();
    fixed_steps(&mut app, 90);
    let character = app
        .world_mut()
        .query_filtered::<Entity, With<Character>>()
        .single(app.world())
        .unwrap();
    let pose = app.world().get::<Position>(character).unwrap();
    let start_z = pose.z;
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
    let cubes: Vec<_> = app
        .world_mut()
        .query_filtered::<(Entity, &Position), With<Item>>()
        .iter(app.world())
        .map(|(entity, position)| (entity, position.0))
        .collect();
    assert_eq!(cubes.len(), 3);
    let config = app.world().resource::<PrototypeConfig>();
    let half_height = config.item_half_height;
    let player_radius = config.character_radius;
    let front_cube = cubes
        .iter()
        .find(|(_, position)| position.x == 0.0)
        .unwrap();
    let front_face_z = front_cube.1.z + half_height;
    assert!(cubes.iter().all(|(_, position)| position.y == half_height));

    // 从出生点按 E 考察拾取，再持续向正前方的障碍移动。
    key(&mut app, KeyCode::KeyE, "e", ButtonState::Pressed);
    fixed_steps(&mut app, 1);
    key(&mut app, KeyCode::KeyE, "e", ButtonState::Released);
    key(&mut app, KeyCode::KeyW, "w", ButtonState::Pressed);
    fixed_steps(&mut app, 90);
    let blocked_position = app.world().get::<Position>(character).unwrap().0;
    assert!(
        blocked_position.z < start_z - 0.1
            && blocked_position.z >= front_face_z
            && blocked_position.z < front_face_z + player_radius + 0.1,
        "Player should approach the cube and stop at its front face, got {blocked_position:?}"
    );
    for (cube, initial) in cubes {
        assert_eq!(app.world().get::<Position>(cube).unwrap().0, initial);
        assert!(app.world().get::<HeldBy>(cube).is_none());
        assert!(app.world().get::<HeldTarget>(cube).is_none());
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
