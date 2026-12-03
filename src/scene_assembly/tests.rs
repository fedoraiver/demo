//! 使用新宿区本地资产检验场景装配和原有玩法，无需窗口后端或渲染器。

use std::time::{Duration, Instant};

use avian3d::prelude::{
    Collider, CollisionLayers, LinearVelocity, Position, RigidBody, SpatialQuery,
    SpatialQueryFilter,
};
use bevy::{
    asset::AssetPlugin,
    color::ColorToPacked,
    ecs::{relationship::Relationship, system::SystemState},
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

use super::{plateau_tiles::StreamedBuildingTile, shinjuku::MapEdge, *};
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

fn key(app: &mut App, code: KeyCode, logical: &str, state: ButtonState) {
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut().write_message(KeyboardInput {
        key_code: code,
        logical_key: Key::Character(logical.into()),
        state,
        text: None,
        repeat: false,
        window,
    });
}

fn wait_for_a_building(app: &mut App) -> Entity {
    let start = Instant::now();
    loop {
        app.update();
        if let Some(tile) = app
            .world_mut()
            .query_filtered::<Entity, With<StreamedBuildingTile>>()
            .iter(app.world())
            .next()
        {
            return tile;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "No building tile published near spawn"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn session_spawns_local_grid_terrain_and_streams_buildings_near_the_park() {
    let mut app = scene_app(false);
    app.world_mut().resource_mut::<PrototypeConfig>().ground_y = 2.0;
    let building = wait_for_a_building(&mut app);
    let world = app.world_mut();
    let config = world.resource::<PrototypeConfig>().clone();
    let map = world.resource::<ShinjukuMap>();
    let (floor, item_floors) = (map.player_floor, map.item_floors);
    let (character, player_pose, body, _) = world
        .query_filtered::<(Entity, &Transform, &RigidBody, &Collider), With<Character>>()
        .single(world)
        .unwrap();
    assert_eq!(*body, RigidBody::Dynamic);
    assert_eq!(player_pose.translation.xz(), PLAYER_START_XZ);
    assert_eq!(
        player_pose.translation.y,
        floor + config.ground_y + PLAYER_SPAWN_LIFT_M
    );
    let (controlled, controlled_camera) = world
        .query::<(&ControlsCharacter, &ControlsCamera)>()
        .single(world)
        .unwrap();
    assert_eq!(controlled.character, character);
    assert_eq!(
        world
            .get::<CameraTarget>(controlled_camera.camera)
            .unwrap()
            .character,
        character
    );
    assert!(
        world
            .get::<IsDefaultUiCamera>(controlled_camera.camera)
            .is_some()
    );

    let ground = world
        .query_filtered::<Entity, With<MapEdge>>()
        .single(world)
        .unwrap();
    let terrain = world
        .get::<Collider>(ground)
        .unwrap()
        .shape_scaled()
        .compute_local_aabb();
    assert!(
        terrain.extents().x > 6_000.0
            && terrain.extents().z > 6_000.0
            && terrain.extents().y > 20.0
    );
    assert_eq!(
        world.get::<Transform>(ground).unwrap().translation.y,
        config.ground_y
    );
    for entity in [ground, building] {
        assert_eq!(
            world.get::<CollisionLayers>(entity),
            Some(&world_collision_layers())
        );
        assert_eq!(world.get::<RigidBody>(entity), Some(&RigidBody::Static));
    }
    let boundary = world
        .get::<Children>(ground)
        .unwrap()
        .iter()
        .next()
        .unwrap();
    let walls = world.get::<Children>(boundary).unwrap();
    assert_eq!(walls.len(), 4);
    for wall in walls.iter() {
        assert!(world.get::<Collider>(wall).is_some());
        assert_eq!(
            world.get::<CollisionLayers>(wall),
            Some(&world_collision_layers())
        );
        assert!(world.get::<Mesh3d>(wall).is_none());
    }

    let materials = world.resource::<Assets<StandardMaterial>>();
    let [terrain_grid, building_grid] = [ground, building].map(|entity| {
        let material = &world
            .get::<MeshMaterial3d<StandardMaterial>>(entity)
            .unwrap()
            .0;
        materials
            .get(material)
            .unwrap()
            .base_color_texture
            .clone()
            .unwrap()
    });
    assert_eq!(terrain_grid, building_grid);
    let grid = world
        .resource::<Assets<Image>>()
        .get(&terrain_grid)
        .unwrap();
    let size = grid.width() as usize;
    assert_eq!(grid.texture_descriptor.mip_level_count, size.ilog2() + 1);
    let shade_at = |u: f32, v: f32| {
        grid.data.as_ref().unwrap()
            [4 * ((v * size as f32) as usize * size + (u * size as f32) as usize)]
    };
    assert!(shade_at(0.0, 0.1) < shade_at(0.2, 0.1));
    assert_eq!(shade_at(0.01, 0.1), shade_at(0.99, 0.1));
    for line in 1..5 {
        let meters = line as f32 * 0.2;
        assert!(shade_at(meters, 0.1) < shade_at(meters + 0.01, 0.1));
        assert_eq!(shade_at(meters, 0.1), shade_at(0.1, meters));
    }
    let meshes = world.resource::<Assets<Mesh>>();
    let terrain_mesh = meshes.get(&world.get::<Mesh3d>(ground).unwrap().0).unwrap();
    let positions = terrain_mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .unwrap()
        .as_float3()
        .unwrap();
    let Some(VertexAttributeValues::Float32x2(uvs)) = terrain_mesh.attribute(Mesh::ATTRIBUTE_UV_0)
    else {
        panic!("Expected grid UVs");
    };
    assert_eq!(positions.len(), uvs.len());
    assert!(
        positions
            .iter()
            .zip(uvs)
            .all(|(&[x, _, z], &uv)| uv == [x, z])
    );

    let items: Vec<_> = world
        .query_filtered::<(&Transform, &Collider, &RigidBody), With<Pickable>>()
        .iter(world)
        .collect();
    assert_eq!(items.len(), 3);
    for (pose, collider, body) in items {
        let index = ITEM_START_XZ
            .iter()
            .position(|&xz| xz == pose.translation.xz())
            .unwrap();
        assert_eq!(*body, RigidBody::Dynamic);
        let bounds = collider.shape_scaled().compute_local_aabb();
        assert!((bounds.extents().x - 0.6).abs() < 0.001);
        assert!(
            (pose.translation.y + bounds.mins.y - config.ground_y - item_floors[index]).abs()
                < 0.001
        );
    }
    assert_eq!(world.query::<&DirectionalLight>().iter(world).count(), 1);
    assert_eq!(world.query::<&Camera3d>().iter(world).count(), 1);
}

#[test]
fn player_lands_and_can_pick_up_and_release_the_nearest_cube() {
    let mut app = scene_app(false);
    app.update();
    fixed_steps(&mut app, 90);
    let character = app
        .world_mut()
        .query_filtered::<Entity, With<Character>>()
        .single(app.world())
        .unwrap();
    let world = app.world();
    let pos = world.get::<Position>(character).unwrap();
    assert!((pos.y - world.resource::<ShinjukuMap>().player_floor).abs() < 0.06);
    assert!(world.get::<CharacterMotion>(character).unwrap().grounded);

    key(&mut app, KeyCode::KeyE, "e", ButtonState::Pressed);
    fixed_steps(&mut app, 45);
    let (item, held) = app
        .world_mut()
        .query::<(Entity, &HeldBy)>()
        .single(app.world())
        .unwrap();
    assert_eq!(held.get(), character);
    assert!(app.world().get::<HeldTarget>(item).is_some());
    let (camera_pose, projection) = app
        .world_mut()
        .query_filtered::<(&Transform, &Projection), With<FirstPersonCamera>>()
        .single(app.world())
        .unwrap();
    let Projection::Perspective(projection) = projection else {
        panic!("Expected perspective camera");
    };
    let center = camera_pose
        .compute_affine()
        .inverse()
        .transform_point3(app.world().get::<Transform>(item).unwrap().translation);
    assert!(center.z < 0.0 && center.y.abs() < -center.z * (projection.fov * 0.5).tan());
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
}

#[test]
fn map_shares_projection_and_publishes_each_feature_palette() {
    let mut app = scene_app(false);
    app.update();
    let world = app.world();
    let overview = world.resource::<MapOverview>();
    let images = world.resource::<Assets<Image>>();
    let image = images.get(&overview.image).unwrap();
    let (start, outside) = overview
        .project_player(Vec3::new(PLAYER_START_XZ.x, 0.0, PLAYER_START_XZ.y))
        .unwrap();
    assert!(!outside);
    let east = overview
        .project_player(Vec3::new(PLAYER_START_XZ.x + 100.0, 0.0, PLAYER_START_XZ.y))
        .unwrap()
        .0;
    let south = overview
        .project_player(Vec3::new(PLAYER_START_XZ.x, 0.0, PLAYER_START_XZ.y + 100.0))
        .unwrap()
        .0;
    assert!(east.x > start.x && south.y > start.y);
    assert!(((east.x - start.x) - (south.y - start.y)).abs() < 0.00001);
    assert!((6_000.0..7_500.0).contains(&overview.width_m()));
    let [_, max] = world.resource::<ShinjukuMap>().bounds;
    assert!(
        overview
            .project_player(Vec3::new(0.0, 0.0, max.z + 1.0))
            .unwrap()
            .1
    );
    let pixels = image.data.as_ref().unwrap();
    let index = (start * image.width() as f32).as_uvec2();
    let offset = ((index.y * image.width() + index.x) * 4) as usize;
    let building = MapOverview::building_color().to_srgba().to_u8_array();
    assert_ne!(&pixels[offset..offset + 4], &building);
    assert!(
        pixels
            .chunks_exact(4)
            .filter(|&pixel| pixel == building)
            .count()
            > 10_000
    );
    let ground = MapOverview::background_color().to_srgba().to_u8_array();
    assert!(
        pixels
            .chunks_exact(4)
            .filter(|&pixel| pixel != building && pixel != ground)
            .count()
            > 1_000
    );
    let meshes = world.resource::<Assets<Mesh>>();
    let surface = meshes.get(&overview.relief.terrain).unwrap();
    let surface_positions = surface
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .unwrap()
        .as_float3()
        .unwrap();
    assert_eq!(surface_positions.len(), 4);
    assert!(surface_positions.iter().all(|position| position[1] == 0.0));
    let Some(VertexAttributeValues::Float32x2(surface_uvs)) =
        surface.attribute(Mesh::ATTRIBUTE_UV_0)
    else {
        panic!("Map surface is missing its world-aligned UVs");
    };
    let (image_min, span) = MapOverview::image_bounds(world.resource::<ShinjukuMap>().bounds);
    for (&[x, _, z], uv) in surface_positions.iter().zip(surface_uvs) {
        let expected_uv = (Vec2::new(x, z) - image_min) / span;
        assert!(expected_uv.abs_diff_eq(Vec2::from_array(*uv), 0.00001));
    }
    let roads = meshes.get(overview.road_mesh.as_ref().unwrap()).unwrap();
    assert!(roads.count_vertices() > 1_000);
    assert!(roads.attribute(Mesh::ATTRIBUTE_COLOR).is_some());
    let road_positions = roads
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .unwrap()
        .as_float3()
        .unwrap();
    assert!(
        road_positions
            .iter()
            .all(|position| (0.0..1.0).contains(&position[1]))
    );
    assert!(
        images
            .get(overview.relief.terrain_texture.as_ref().unwrap())
            .is_some()
    );
    for area in [MapArea::Park, MapArea::Woods, MapArea::Water] {
        let color = area.legend_color().to_srgba().to_u8_array();
        assert!(
            pixels
                .chunks_exact(4)
                .filter(|&pixel| pixel == color)
                .count()
                > 100
        );
    }

    let buildings = overview.relief.load_buildings().unwrap();
    let building_positions = buildings
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .unwrap()
        .as_float3()
        .unwrap();
    assert!(building_positions.iter().any(|position| position[1] > 75.0));
    let Some(VertexAttributeValues::Float32x4(colors)) = buildings.attribute(Mesh::ATTRIBUTE_COLOR)
    else {
        panic!("Map buildings are missing height-band vertex colors");
    };
    let palette = colors
        .iter()
        .map(|color| color.map(f32::to_bits))
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(palette.len(), 4);
}

#[test]
fn boundaries_have_world_collision_and_the_south_edge_blocks_walk_and_jump() {
    let mut app = scene_app(false);
    app.update();
    fixed_steps(&mut app, 10);
    let world = app.world_mut();
    let character = world
        .query_filtered::<Entity, With<Character>>()
        .single(world)
        .unwrap();
    let ground = world.query::<&MapEdge>().single(world).unwrap();
    let (start, boundary_z) = (ground.start, ground.boundary_z);
    let [min, max] = world.resource::<ShinjukuMap>().bounds;
    let mut spatial = SystemState::<SpatialQuery>::new(world);
    let query = spatial.get(world).unwrap();
    for (origin, direction) in [
        (Vec3::new(min.x + 2.0, 10.0, 0.0), Dir3::NEG_X),
        (Vec3::new(max.x - 2.0, 10.0, 0.0), Dir3::X),
        (Vec3::new(0.0, 10.0, min.z + 2.0), Dir3::NEG_Z),
        (Vec3::new(0.0, 10.0, max.z - 2.0), Dir3::Z),
    ] {
        let hit = query
            .cast_ray(
                origin,
                direction,
                3.0,
                true,
                &SpatialQueryFilter::from_mask(GamePhysicsLayer::World),
            )
            .unwrap();
        assert!(
            world
                .get::<Name>(hit.entity)
                .unwrap()
                .as_str()
                .ends_with(" wall")
        );
    }
    world
        .entity_mut(character)
        .insert((Position(start), LinearVelocity::ZERO));
    fixed_steps(&mut app, 45);
    key(&mut app, KeyCode::KeyS, "s", ButtonState::Pressed);
    fixed_steps(&mut app, 135);
    let world = app.world();
    let stopped = world.get::<Position>(character).unwrap().0;
    assert!(
        (boundary_z - 0.7..boundary_z).contains(&stopped.z),
        "Stopped at {stopped:?} below edge {boundary_z}"
    );
    assert!(world.get::<LinearVelocity>(character).unwrap().z.abs() < 0.15);
    assert!(world.get::<CharacterMotion>(character).unwrap().grounded);
    key(&mut app, KeyCode::Space, " ", ButtonState::Pressed);
    fixed_steps(&mut app, 18);
    let airborne = app.world().get::<Position>(character).unwrap();
    assert!(airborne.y > stopped.y + 0.6 && airborne.z < boundary_z);
}

#[test]
fn pause_retains_session_and_return_to_menu_despawns_shinjuku_tiles() {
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
            .query::<&StreamedBuildingTile>()
            .iter(app.world())
            .count(),
        0
    );
    change_state(&mut app, AppState::Running);
    let building = wait_for_a_building(&mut app);
    let session: Vec<_> = app
        .world_mut()
        .query_filtered::<Entity, With<DespawnOnEnter<AppState>>>()
        .iter(app.world())
        .collect();
    assert_eq!(session.len(), 9);
    change_state(&mut app, AppState::Paused);
    change_state(&mut app, AppState::Running);
    assert!(app.world().get_entity(building).is_ok());
    for &entity in &session {
        assert!(app.world().get_entity(entity).is_ok());
    }
    change_state(&mut app, AppState::MainMenu);
    for entity in session.into_iter().chain([building]) {
        assert!(app.world().get_entity(entity).is_err());
    }
    assert_eq!(
        app.world_mut()
            .query::<&StreamedBuildingTile>()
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
}

mod streaming_tests {
    use std::{
        fs,
        io::{Cursor, ErrorKind},
        path::{Path, PathBuf},
        sync::Arc,
        time::{Duration, Instant},
    };

    use avian3d::prelude::{Collider, Position, RigidBody};
    use bevy::{asset::AssetPlugin, prelude::*};

    use super::super::plateau_tiles::{
        BuildingTiles, PlateauTile, StreamedBuildingTile, stream_buildings,
    };
    use crate::character::Character;

    fn append_tile(bytes: &mut Vec<u8>, id: u32, east: f32) -> PlateauTile {
        let offset = bytes.len() as u64;
        for count in [3_u32, 1] {
            bytes.extend_from_slice(&count.to_le_bytes());
        }
        for point in [[east, 0.0, 0.0], [east, 0.0, 1.0], [east + 1.0, 0.0, 0.0]] {
            for coordinate in point {
                bytes.extend_from_slice(&coordinate.to_le_bytes());
            }
        }
        for index in [0_u32, 1, 2] {
            bytes.extend_from_slice(&index.to_le_bytes());
        }
        PlateauTile {
            id,
            bounds: [[east, 0.0, 0.0], [east + 1.0, 0.0, 1.0]],
            offset,
            size: bytes.len() as u64 - offset,
        }
    }

    #[test]
    fn plateau_tile_reads_its_exact_range_and_checks_indices() {
        let mut pack = vec![0xff; 9];
        let tile = append_tile(&mut pack, 10, 1_000.0);
        let end = pack.len();
        pack.extend([0xff; 5]);
        let mut reader = Cursor::new(&mut pack);
        let chunk = tile.read_chunk(&mut reader).unwrap();
        assert_eq!(reader.position(), end as u64);
        assert_eq!(chunk.vertices[0], [1_000.0, 0.0, 0.0]);
        assert_eq!(chunk.triangles, [[0, 1, 2]]);

        pack[end - 4..end].copy_from_slice(&3_u32.to_le_bytes());
        let result = tile.read_chunk(&mut Cursor::new(pack));
        assert!(matches!(result, Err(error) if error.kind() == ErrorKind::InvalidData));
    }

    struct TestPack {
        path: PathBuf,
    }

    impl TestPack {
        fn create(bytes: &[u8]) -> Self {
            let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp/shinjuku-tests");
            fs::create_dir_all(&directory).unwrap();
            let path = directory.join(format!("streaming-{}.bin", uuid::Uuid::new_v4()));
            fs::write(&path, bytes).unwrap();
            Self { path }
        }
    }

    impl Drop for TestPack {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
        }
    }

    fn mounted_ids(world: &mut World) -> Vec<u32> {
        let mut ids = Vec::new();
        for (tile, body, _, _) in world
            .query::<(&StreamedBuildingTile, &RigidBody, &Collider, &Mesh3d)>()
            .iter(world)
        {
            assert_eq!(*body, RigidBody::Static);
            ids.push(tile.id);
        }
        ids.sort_unstable();
        ids
    }

    fn wait_for_tiles(app: &mut App, expected: &[u32]) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            app.update();
            let mounted = mounted_ids(app.world_mut());
            if mounted == expected {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "Found tiles {mounted:?}, expected {expected:?}"
            );
            std::thread::yield_now();
        }
    }

    #[test]
    fn plateau_streams_only_near_tiles_and_cleans_up_with_the_layer() {
        let mut bytes = Vec::new();
        let near = append_tile(&mut bytes, 101, 0.0);
        let far = append_tile(&mut bytes, 102, 1_000.0);
        let pack = TestPack::create(&bytes);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), TransformPlugin))
            .init_asset::<Mesh>()
            .add_systems(Update, stream_buildings);
        let atlas_origin = Vec3::new(650.0, 10.0, 70.0);
        let root = app
            .world_mut()
            .spawn((
                Transform::from_translation(atlas_origin),
                GlobalTransform::from_translation(atlas_origin),
                BuildingTiles::new(Arc::from([near, far]), pack.path.clone(), Handle::default()),
            ))
            .id();
        let character = app
            .world_mut()
            .spawn((Character, Position(atlas_origin)))
            .id();
        app.finish();
        app.cleanup();

        wait_for_tiles(&mut app, &[101]);
        // 加载和卸载半径之间保留现有瓦片，避免沿边缘进出时反复构建。
        app.world_mut()
            .entity_mut(character)
            .insert(Position(atlas_origin + 500.0 * Vec3::X));
        app.update();
        assert_eq!(mounted_ids(app.world_mut()), [101]);

        app.world_mut()
            .entity_mut(character)
            .insert(Position(atlas_origin + 1_000.0 * Vec3::X));
        wait_for_tiles(&mut app, &[102]);
        app.world_mut().despawn(root);
        app.update();
        assert!(mounted_ids(app.world_mut()).is_empty());
    }
}
