//! 离线裁剪的赫尔辛基地形和建筑，两者用同一组顶点构建渲染与静态碰撞。

use avian3d::prelude::{Collider, RigidBody, TrimeshFlags};
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use serde::Deserialize;

use super::{
    grid::{GridProjection, meter_grid_texture},
    overview::MapOverview,
};
use crate::{game_flow::AppState, physics::world_collision_layers};

const ASSET: &str = include_str!("../../assets/maps/helsinki.json");
const BOUNDARY_THICKNESS_M: f32 = 1.0;
const BOUNDARY_VERTICAL_MARGIN_M: f32 = 10.0;

/// 供无窗验收定位陆地边缘的可行走起点。
#[derive(Component)]
#[cfg_attr(feature = "acceptance-test", derive(Reflect), reflect(Component))]
pub(super) struct MapEdge {
    start: Vec3,
    boundary_z: f32,
}

#[derive(Resource)]
pub(super) struct HelsinkiMap {
    ground: PhysicalSurface,
    buildings: PhysicalSurface,
    water: Surface,
    bounds: [Vec3; 2],
    edge: MapEdge,
}

struct Surface {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

struct PhysicalSurface {
    surface: Surface,
    collider: Collider,
}

#[derive(Deserialize)]
struct MapData {
    ground: SurfaceData,
    buildings: SurfaceData,
    water: SurfaceData,
    edge_start: [f32; 3],
    edge_z: f32,
}

#[derive(Deserialize)]
pub(super) struct SurfaceData {
    pub(super) vertices: Vec<[f32; 3]>,
    pub(super) triangles: Vec<[u32; 3]>,
}

impl SurfaceData {
    fn into_surface(
        self,
        meshes: &mut Assets<Mesh>,
        material: Handle<StandardMaterial>,
        grid: Option<GridProjection>,
    ) -> Surface {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.vertices)
        .with_inserted_indices(Indices::U32(self.triangles.into_iter().flatten().collect()));
        if grid == Some(GridProjection::Building) {
            mesh.duplicate_vertices();
        }
        mesh.compute_normals();
        if let Some(projection) = grid {
            projection.insert_uvs(&mut mesh);
        }

        Surface {
            mesh: meshes.add(mesh),
            material,
        }
    }

    fn into_physical_surface(
        self,
        meshes: &mut Assets<Mesh>,
        material: Handle<StandardMaterial>,
        grid: GridProjection,
    ) -> PhysicalSurface {
        let flags = TrimeshFlags::FIX_INTERNAL_EDGES
            | TrimeshFlags::DELETE_DEGENERATE_TRIANGLES
            | TrimeshFlags::DELETE_DUPLICATE_TRIANGLES;
        let collider = Collider::trimesh_with_config(
            self.vertices
                .iter()
                .copied()
                .map(Vec3::from_array)
                .collect(),
            self.triangles.clone(),
            flags,
        );
        let surface = self.into_surface(meshes, material, Some(grid));
        PhysicalSurface { surface, collider }
    }
}

pub(super) fn prepare_helsinki(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let data: MapData = serde_json::from_str(ASSET).expect("Invalid bundled Helsinki map");
    let bounds = data
        .ground
        .vertices
        .iter()
        .chain(&data.buildings.vertices)
        .chain(&data.water.vertices)
        .copied()
        .map(Vec3::from_array)
        .fold(
            [Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)],
            |[min, max], point| [min.min(point), max.max(point)],
        );
    commands.insert_resource(MapOverview::new(
        bounds,
        &data.ground,
        &data.water,
        &data.buildings,
        &mut images,
    ));
    let counts = (
        data.ground.triangles.len(),
        data.buildings.triangles.len(),
        data.water.triangles.len(),
    );
    let grid_texture = images.add(meter_grid_texture());
    let ground = data.ground.into_physical_surface(
        &mut meshes,
        materials.add(map_material(
            Color::srgb(0.34, 0.36, 0.38),
            Some(grid_texture.clone()),
        )),
        GridProjection::Ground,
    );
    let buildings = data.buildings.into_physical_surface(
        &mut meshes,
        materials.add(map_material(
            Color::srgb(0.64, 0.62, 0.59),
            Some(grid_texture),
        )),
        GridProjection::Building,
    );
    let water = data.water.into_surface(
        &mut meshes,
        materials.add(map_material(Color::srgb(0.22, 0.34, 0.40), None)),
        None,
    );
    commands.insert_resource(HelsinkiMap {
        ground,
        buildings,
        water,
        bounds,
        edge: MapEdge {
            start: Vec3::from_array(data.edge_start),
            boundary_z: data.edge_z,
        },
    });
    info!(target: "demo::scene", ground_triangles = counts.0, building_triangles = counts.1,
        water_triangles = counts.2, ?bounds, asset = "maps/helsinki.json",
        reason = "startup", "Helsinki geometry prepared");
}

fn map_material(color: Color, texture: Option<Handle<Image>>) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        base_color_texture: texture,
        perceptual_roughness: 1.0,
        ..default()
    }
}

impl HelsinkiMap {
    pub(super) fn spawn(&self, commands: &mut Commands, elevation: f32) -> Entity {
        let map_translation = Vec3::Y * elevation;
        let ground_collider = self.ground.collider.clone();
        let building_collider = self.buildings.collider.clone();
        let edge = MapEdge {
            start: self.edge.start + map_translation,
            boundary_z: self.edge.boundary_z,
        };
        commands
            .spawn_scene(bsn! {
                Name("Helsinki ground")
                DespawnOnEnter::<AppState>(AppState::MainMenu)
                Transform::from_translation(map_translation)
                Mesh3d({self.ground.surface.mesh.clone()})
                MeshMaterial3d::<StandardMaterial>({self.ground.surface.material.clone()})
                RigidBody::Static
                ground_collider
                world_collision_layers()
                Children [
                    Name("Helsinki buildings")
                    Transform::IDENTITY
                    Mesh3d({self.buildings.surface.mesh.clone()})
                    MeshMaterial3d::<StandardMaterial>({self.buildings.surface.material.clone()})
                    building_collider
                    world_collision_layers()
                    --
                    Name("Helsinki harbor")
                    Mesh3d({self.water.mesh.clone()})
                    MeshMaterial3d::<StandardMaterial>({self.water.material.clone()})
                    --
                    @boundary_walls(self.bounds)
                ]
            })
            .insert(edge)
            .id()
    }
}

fn boundary_walls([min, max]: [Vec3; 2]) -> impl Scene + use<> {
    let center = (min + max) * 0.5;
    let span = max - min;
    let thickness = BOUNDARY_THICKNESS_M;
    let half_thickness = thickness * 0.5;
    let height = span.y + 2.0 * BOUNDARY_VERTICAL_MARGIN_M;
    // 碰撞体放在裁切线外，四角重叠，保留陆地的完整可行走范围。
    let along_x = Vec3::new(span.x + 2.0 * thickness, height, thickness);
    let along_z = Vec3::new(thickness, height, span.z + 2.0 * thickness);
    let west = Vec3::new(min.x - half_thickness, center.y, center.z);
    let east = Vec3::new(max.x + half_thickness, center.y, center.z);
    let north = Vec3::new(center.x, center.y, min.z - half_thickness);
    let south = Vec3::new(center.x, center.y, max.z + half_thickness);
    bsn! {
        Name("Helsinki boundary")
        Transform::IDENTITY
        Children [
            @boundary_wall("Helsinki west wall", west, along_z)
            --
            @boundary_wall("Helsinki east wall", east, along_z)
            --
            @boundary_wall("Helsinki north wall", north, along_x)
            --
            @boundary_wall("Helsinki south wall", south, along_x)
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
