//! 装配新宿区的地形、碰撞边界和建筑瓦片入口。

use std::{
    fs::{self, File},
    io::{self, BufReader},
    path::{Path, PathBuf},
    sync::Arc,
};

use avian3d::prelude::{Collider, RigidBody};
use bevy::{asset::io::file::FileAssetReader, prelude::*};
use serde::Deserialize;

use super::{
    ITEM_START_XZ, PLAYER_START_XZ,
    grid::{GridProjection, meter_grid_texture},
    map_land_cover::{MapArea, MapLandCover},
    map_roads::RoadNetwork,
    overview::{MapOverview, MapReliefSource},
    plateau_tiles::{BuildingTiles, PlateauChunk, PlateauTile},
};
use crate::{game_flow::AppState, physics::world_collision_layers};

const PACK_VERSION: u32 = 1;
const BUILDING_EXTENT_MARGIN_M: f32 = 25.0;
// 预留缩远、旋转和平移后的画幅，区域贴图在扩展部分采样中性边缘。
const MAP_SURFACE_SPAN_FACTOR: f32 = 6.0;
#[cfg(any(test, feature = "acceptance-test"))]
const EDGE_START_INSET_M: f32 = 3.0;
#[cfg(any(test, feature = "acceptance-test"))]
const EDGE_START_LIFT_M: f32 = 0.4;
const BOUNDARY_THICKNESS_M: f32 = 1.0;
const BOUNDARY_VERTICAL_MARGIN_M: f32 = 10.0;

/// 供无窗验收定位南侧边缘和当前地形上的可行走起点。
#[cfg(any(test, feature = "acceptance-test"))]
#[derive(Component)]
#[cfg_attr(feature = "acceptance-test", derive(Reflect), reflect(Component))]
pub(super) struct MapEdge {
    pub(super) start: Vec3,
    pub(super) boundary_z: f32,
}

/// 按应用的 Bevy 资产根定位本地瓦片包。
#[derive(Resource)]
pub(super) struct ShinjukuAssets {
    pub(super) directory: PathBuf,
}

impl Default for ShinjukuAssets {
    fn default() -> Self {
        Self {
            directory: FileAssetReader::get_base_path().join("assets/maps/shinjuku"),
        }
    }
}

#[derive(Deserialize)]
struct BuildingsIndex {
    version: u32,
    origin: [f64; 3],
    bounds: [[f32; 3]; 2],
    tiles: Vec<PlateauTile>,
}

#[derive(Deserialize)]
struct TerrainIndex {
    version: u32,
    origin: [f64; 3],
    bounds: [[f32; 3]; 2],
    coverage_xz: [[f32; 2]; 2],
}

#[derive(Resource)]
pub(super) struct ShinjukuMap {
    terrain_mesh: Handle<Mesh>,
    terrain_material: Handle<StandardMaterial>,
    terrain_collider: Collider,
    buildings_material: Handle<StandardMaterial>,
    buildings_pack: PathBuf,
    buildings_tiles: Arc<[PlateauTile]>,
    pub(super) bounds: [Vec3; 2],
    #[cfg(any(test, feature = "acceptance-test"))]
    edge_start: Vec3,
    pub(super) player_floor: f32,
    pub(super) item_floors: [f32; 3],
}

pub(super) fn prepare_shinjuku(
    mut commands: Commands,
    source: Res<ShinjukuAssets>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut exit: MessageWriter<AppExit>,
) {
    let directory = &source.directory;
    match load_shinjuku(directory, &mut images, &mut meshes, &mut materials) {
        Ok((map, overview)) => {
            info!(target: "demo::scene", asset = %directory.display(), building_tiles = map.buildings_tiles.len(),
                bounds = ?map.bounds, reason = "startup", "Shinjuku map index and terrain prepared");
            commands.insert_resource(map);
            commands.insert_resource(overview);
        }
        Err(error) => {
            error!(target: "demo::scene", asset = %directory.display(), %error, reason = "map_assets_unavailable",
                "Could not prepare local Shinjuku map. See docs/assets/shinjuku.md");
            exit.write(AppExit::error());
        }
    }
}

fn load_shinjuku(
    directory: &Path,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> io::Result<(ShinjukuMap, MapOverview)> {
    let buildings: BuildingsIndex = read_index(&directory.join("buildings.json"))?;
    let terrain: TerrainIndex = read_index(&directory.join("terrain.json"))?;
    if buildings.version != PACK_VERSION
        || terrain.version != PACK_VERSION
        || buildings.origin != terrain.origin
        || buildings.tiles.is_empty()
    {
        return Err(invalid("Incompatible Shinjuku map indexes"));
    }

    let buildings_pack = directory.join("buildings.bin");
    let pack_len = fs::metadata(&buildings_pack)?.len();
    if buildings.tiles.iter().any(|tile| {
        tile.size < 8
            || tile
                .offset
                .checked_add(tile.size)
                .is_none_or(|end| end > pack_len)
    }) {
        return Err(invalid("Building tile index exceeds its binary pack"));
    }
    let footprint = fs::read(directory.join("buildings-overview.bin"))?;
    let building_bounds = buildings.bounds.map(Vec3::from_array);
    let terrain_bounds = terrain.bounds.map(Vec3::from_array);
    let [min, max] = building_bounds;
    let margin = Vec2::splat(BUILDING_EXTENT_MARGIN_M);
    let playable_min = min.xz() - margin;
    let playable_max = max.xz() + margin;
    let [coverage_min, coverage_max] = terrain.coverage_xz.map(Vec2::from_array);
    if !playable_min.cmplt(playable_max).all()
        || !coverage_min.cmple(playable_min).all()
        || !coverage_max.cmpge(playable_max).all()
    {
        return Err(invalid(
            "Shinjuku terrain does not cover the building extent",
        ));
    }
    let bounds = [
        Vec3::new(
            playable_min.x,
            terrain_bounds[0].y.min(min.y),
            playable_min.y,
        ),
        Vec3::new(
            playable_max.x,
            terrain_bounds[1].y.max(max.y),
            playable_max.y,
        ),
    ];
    let terrain_file = directory.join("terrain.bin");
    let mut file = File::open(&terrain_file)?;
    let terrain_tile = PlateauTile {
        id: 0,
        bounds: terrain.bounds,
        offset: 0,
        size: file.metadata()?.len(),
    };
    let ground = terrain_tile.read_chunk(&mut file)?;
    let floor = |at| {
        terrain_floor(&ground, at)
            .ok_or_else(|| invalid("Shinjuku terrain is missing at a session spawn point"))
    };
    let player_floor = floor(PLAYER_START_XZ)?;
    let item_floors = [
        floor(ITEM_START_XZ[0])?,
        floor(ITEM_START_XZ[1])?,
        floor(ITEM_START_XZ[2])?,
    ];
    #[cfg(any(test, feature = "acceptance-test"))]
    let edge_start = {
        let edge_xz = Vec2::new(PLAYER_START_XZ.x, playable_max.y - EDGE_START_INSET_M);
        Vec3::new(edge_xz.x, floor(edge_xz)? + EDGE_START_LIFT_M, edge_xz.y)
    };

    let collider = ground.collider()?;
    let roads_path = directory.join("roads.json");
    let road_network = match RoadNetwork::load(&roads_path) {
        Ok(roads) => {
            info!(target: "demo::scene", asset = %roads_path.display(), reason = "startup",
                "Shinjuku district roads prepared");
            Some(roads)
        }
        Err(error) => {
            // 道路只用于地图显示，资源异常时仍可进入街区。
            warn!(target: "demo::scene", asset = %roads_path.display(), %error,
                reason = "district_roads_unavailable", "Could not prepare Shinjuku district roads");
            None
        }
    };
    let land_cover_path = directory.join("land-cover.json");
    let land_cover = match MapLandCover::load(&land_cover_path) {
        Ok(cover) => {
            info!(target: "demo::scene", asset = %land_cover_path.display(), reason = "startup",
                "Shinjuku map land cover prepared");
            Some(cover)
        }
        Err(error) => {
            warn!(target: "demo::scene", asset = %land_cover_path.display(), %error,
                reason = "map_land_cover_unavailable", "Could not prepare Shinjuku map land cover");
            None
        }
    };
    let (image_min, span) = MapOverview::image_bounds(bounds);
    let roads = road_network.as_ref().and_then(|network| {
        let is_water = |point| {
            land_cover.as_ref().is_some_and(|cover| {
                cover.area_at((point - image_min) / span) == Some(MapArea::Water)
            })
        };
        network
            .mesh([image_min, image_min + Vec2::splat(span)], is_water)
            .map(|mesh| (network, meshes.add(mesh)))
    });
    let map_center = image_min + Vec2::splat(span * 0.5);
    let surface_span = span * MAP_SURFACE_SPAN_FACTOR;
    let uv_min = (1.0 - MAP_SURFACE_SPAN_FACTOR) * 0.5;
    let uv_max = 1.0 - uv_min;
    // 平面的四角沿 X/Z 展开，扩展底色时保持区域贴图与俯视底图对齐。
    let map_terrain = Plane3d::default()
        .mesh()
        .size(surface_span, surface_span)
        .build()
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_UV_0,
            vec![
                [uv_min, uv_min],
                [uv_max, uv_min],
                [uv_min, uv_max],
                [uv_max, uv_max],
            ],
        )
        .translated_by(Vec3::new(map_center.x, 0.0, map_center.y));
    let terrain_texture = land_cover
        .as_ref()
        .map(|cover| images.add(cover.relief_image()));
    let terrain_mesh = meshes.add(ground.into_mesh(GridProjection::Ground));
    let buildings_tiles: Arc<[PlateauTile]> = buildings.tiles.into();
    let relief = MapReliefSource {
        terrain: meshes.add(map_terrain),
        terrain_texture,
        building_ground: collider.clone(),
        building_ground_bounds: terrain_bounds,
        buildings_pack: buildings_pack.clone(),
        buildings_tiles: buildings_tiles.clone(),
    };
    let overview = MapOverview::from_footprint(
        bounds,
        building_bounds,
        &footprint,
        images,
        relief,
        roads,
        land_cover.as_ref(),
    )
    .ok_or_else(|| invalid("Invalid Shinjuku building overview raster"))?;
    let grid = images.add(meter_grid_texture());
    let terrain_material =
        materials.add(grid_material(Color::srgb(0.34, 0.36, 0.38), grid.clone()));
    let buildings_material = materials.add(grid_material(Color::srgb(0.64, 0.62, 0.59), grid));
    Ok((
        ShinjukuMap {
            terrain_mesh,
            terrain_material,
            terrain_collider: collider,
            buildings_material,
            buildings_pack,
            buildings_tiles,
            bounds,
            #[cfg(any(test, feature = "acceptance-test"))]
            edge_start,
            player_floor,
            item_floors,
        },
        overview,
    ))
}

fn read_index<T: serde::de::DeserializeOwned>(path: &Path) -> io::Result<T> {
    let read =
        || serde_json::from_reader(BufReader::new(File::open(path)?)).map_err(io::Error::from);
    read().map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn grid_material(color: Color, texture: Handle<Image>) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        base_color_texture: Some(texture),
        perceptual_roughness: 1.0,
        ..default()
    }
}

fn terrain_floor(ground: &PlateauChunk, point: Vec2) -> Option<f32> {
    // 使用与碰撞体相同的三角面找出生高度，避免开局落在坡面内。
    ground.triangles.iter().find_map(|triangle| {
        let [a, b, c] = triangle.map(|index| Vec3::from_array(ground.vertices[index as usize]));
        let ab = (b - a).xz();
        let ac = (c - a).xz();
        let ap = point - a.xz();
        let area = ab.perp_dot(ac);
        if area == 0.0 {
            return None;
        }
        let weight_b = ap.perp_dot(ac) / area;
        let weight_c = ab.perp_dot(ap) / area;
        (weight_b >= 0.0 && weight_c >= 0.0 && weight_b + weight_c <= 1.0)
            .then_some(a.y + weight_b * (b.y - a.y) + weight_c * (c.y - a.y))
    })
}

impl ShinjukuMap {
    pub(super) fn spawn(&self, commands: &mut Commands, elevation: f32) -> Entity {
        let translation = Vec3::Y * elevation;
        let terrain_collider = self.terrain_collider.clone();
        let ground = commands
            .spawn_scene(bsn! {
                Name("Shinjuku ground")
                DespawnOnEnter::<AppState>(AppState::MainMenu)
                Transform::from_translation(translation)
                Mesh3d({self.terrain_mesh.clone()})
                MeshMaterial3d::<StandardMaterial>({self.terrain_material.clone()})
                RigidBody::Static
                terrain_collider
                world_collision_layers()
                Children [@boundary_walls(self.bounds)]
            })
            .id();
        #[cfg(any(test, feature = "acceptance-test"))]
        commands.entity(ground).insert(MapEdge {
            start: self.edge_start + translation,
            boundary_z: self.bounds[1].z,
        });
        commands
            .spawn_scene(bsn! {
                Name("Shinjuku buildings")
                DespawnOnEnter::<AppState>(AppState::MainMenu)
                Transform::from_translation(translation)
                Visibility
            })
            .insert(BuildingTiles::new(
                self.buildings_tiles.clone(),
                self.buildings_pack.clone(),
                self.buildings_material.clone(),
            ));
        ground
    }
}

fn boundary_walls([min, max]: [Vec3; 2]) -> impl Scene + use<> {
    let center = (min + max) * 0.5;
    let span = max - min;
    let thickness = BOUNDARY_THICKNESS_M;
    let half_thickness = thickness * 0.5;
    let height = span.y + 2.0 * BOUNDARY_VERTICAL_MARGIN_M;
    // 包住全部建筑和边缘缓冲区，边墙四角重叠，幽灵飞行可越过。
    let along_x = Vec3::new(span.x + 2.0 * thickness, height, thickness);
    let along_z = Vec3::new(thickness, height, span.z + 2.0 * thickness);
    let west = Vec3::new(min.x - half_thickness, center.y, center.z);
    let east = Vec3::new(max.x + half_thickness, center.y, center.z);
    let north = Vec3::new(center.x, center.y, min.z - half_thickness);
    let south = Vec3::new(center.x, center.y, max.z + half_thickness);
    bsn! {
        Name("Shinjuku boundary")
        Transform::IDENTITY
        Children [
            @boundary_wall("Shinjuku west wall", west, along_z)
            --
            @boundary_wall("Shinjuku east wall", east, along_z)
            --
            @boundary_wall("Shinjuku north wall", north, along_x)
            --
            @boundary_wall("Shinjuku south wall", south, along_x)
        ]
    }
}

fn boundary_wall(name: &'static str, position: Vec3, size: Vec3) -> impl Scene + use<> {
    bsn! {
        Name(name)
        Transform::from_translation(position)
        Collider::cuboid(size.x, size.y, size.z)
        world_collision_layers()
    }
}
