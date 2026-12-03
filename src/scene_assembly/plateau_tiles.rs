//! 按角色周围的水平范围读取离线 PLATEAU 建筑瓦片。

use std::{
    collections::HashSet,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
};

use avian3d::prelude::{Collider, Position, RigidBody, TrimeshFlags};
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use serde::Deserialize;

use super::grid::GridProjection;
use crate::{character::Character, physics::world_collision_layers};

const LOAD_RADIUS_M: f32 = 420.0;
const KEEP_RADIUS_M: f32 = 560.0;
const MAX_PENDING_TILES: usize = 2;
const CHUNK_HEADER_BYTES: u64 = 8;
const RECORD_BYTES: u64 = 12;
const MAX_CHUNK_BYTES: u64 = 64 * 1024 * 1024;

/// 数据包中的一个独立瓦片，包围盒及内容采用本地米制坐标。
#[derive(Clone, Copy, Debug, Deserialize)]
pub(super) struct PlateauTile {
    pub(super) id: u32,
    pub(super) bounds: [[f32; 3]; 2],
    pub(super) offset: u64,
    pub(super) size: u64,
}

impl PlateauTile {
    /// 只解析索引声明的字节区间，校验计数后再分配几何缓冲。
    pub(super) fn read_chunk(self, reader: &mut (impl Read + Seek)) -> io::Result<PlateauChunk> {
        if !(CHUNK_HEADER_BYTES..=MAX_CHUNK_BYTES).contains(&self.size) {
            return Err(invalid_data("Invalid PLATEAU tile size"));
        }
        reader.seek(SeekFrom::Start(self.offset))?;
        let mut header = [0; CHUNK_HEADER_BYTES as usize];
        reader.read_exact(&mut header)?;
        let vertex_count = decode_u32(&header[..4]);
        let triangle_count = decode_u32(&header[4..]);
        let expected_size = CHUNK_HEADER_BYTES
            + RECORD_BYTES * (u64::from(vertex_count) + u64::from(triangle_count));
        if vertex_count == 0 || triangle_count == 0 || self.size != expected_size {
            return Err(invalid_data("Invalid PLATEAU tile geometry counts"));
        }

        let mut payload = vec![0; (self.size - CHUNK_HEADER_BYTES) as usize];
        reader.read_exact(&mut payload)?;
        let (points, faces) = payload.split_at(vertex_count as usize * RECORD_BYTES as usize);
        let vertices: Vec<_> = points
            .chunks_exact(RECORD_BYTES as usize)
            .map(|record| {
                std::array::from_fn(|i| f32::from_bits(decode_u32(&record[4 * i..4 * (i + 1)])))
            })
            .collect();
        let triangles: Vec<_> = faces
            .chunks_exact(RECORD_BYTES as usize)
            .map(|record| std::array::from_fn(|i| decode_u32(&record[4 * i..4 * (i + 1)])))
            .collect();
        if vertices.iter().flatten().any(|value| !value.is_finite())
            || triangles
                .iter()
                .flatten()
                .any(|&index| index >= vertex_count)
        {
            return Err(invalid_data(
                "Invalid PLATEAU tile vertex or triangle index",
            ));
        }

        Ok(PlateauChunk {
            vertices,
            triangles,
        })
    }
}

fn decode_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(
        bytes
            .try_into()
            .expect("PLATEAU record has four-byte words"),
    )
}

fn invalid_data(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// 瓦片的碰撞和渲染沿用同一份三角形几何。
pub(super) struct PlateauChunk {
    pub(super) vertices: Vec<[f32; 3]>,
    pub(super) triangles: Vec<[u32; 3]>,
}

impl PlateauChunk {
    /// 清理导入网格的重复或退化面，并建立静态碰撞查询结构。
    pub(super) fn collider(&self) -> io::Result<Collider> {
        let flags = TrimeshFlags::FIX_INTERNAL_EDGES
            | TrimeshFlags::DELETE_DEGENERATE_TRIANGLES
            | TrimeshFlags::DELETE_DUPLICATE_TRIANGLES;
        Collider::try_trimesh_with_config(
            self.vertices
                .iter()
                .copied()
                .map(Vec3::from_array)
                .collect(),
            self.triangles.clone(),
            flags,
        )
        .map_err(|error| invalid_data(format!("PLATEAU collider construction failed: {error}")))
    }

    /// 生成用于米制网格纹理的渲染网格。
    pub(super) fn into_mesh(self, projection: GridProjection) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.vertices)
        .with_inserted_indices(Indices::U32(self.triangles.into_iter().flatten().collect()));
        if projection == GridProjection::Building {
            mesh.duplicate_vertices();
        }
        mesh.compute_normals();
        projection.insert_uvs(&mut mesh);
        mesh
    }
}

/// 会话内建筑索引、加载任务及已记录的读取失败。
#[derive(Component)]
pub(super) struct BuildingTiles {
    index: Arc<[PlateauTile]>,
    pack: Arc<Path>,
    material: Handle<StandardMaterial>,
    pending: Vec<PendingTile>,
    failed: HashSet<u32>,
}

impl BuildingTiles {
    /// 关联本地包与网格材质，暂不读取建筑几何。
    pub(super) fn new(
        tiles: Arc<[PlateauTile]>,
        pack: PathBuf,
        material: Handle<StandardMaterial>,
    ) -> Self {
        Self {
            index: tiles,
            pack: pack.into(),
            material,
            pending: Vec::new(),
            failed: HashSet::new(),
        }
    }
}

struct PendingTile {
    tile: PlateauTile,
    task: Task<io::Result<PreparedTile>>,
}

struct PreparedTile {
    mesh: Mesh,
    collider: Collider,
}

impl PreparedTile {
    fn load(pack: &Path, tile: PlateauTile) -> io::Result<Self> {
        let chunk = tile.read_chunk(&mut File::open(pack)?)?;
        let collider = chunk.collider()?;
        let mesh = chunk.into_mesh(GridProjection::Building);
        Ok(Self { mesh, collider })
    }
}

/// 已装配的瓦片。沿世界建筑根关联其生命期。
#[derive(Component)]
#[cfg_attr(feature = "acceptance-test", derive(Reflect), reflect(Component))]
pub(super) struct StreamedBuildingTile {
    pub(super) id: u32,
    bounds: [[f32; 3]; 2],
}

fn horizontal_distance_squared(bounds: [[f32; 3]; 2], point: Vec2) -> f32 {
    let [min, max] = bounds.map(|corner| Vec3::from_array(corner).xz());
    point.distance_squared(point.clamp(min, max))
}

/// 优先读取最近的瓦片，每帧至多提交一个瓦片的网格和静态碰撞。
pub(super) fn stream_buildings(
    mut commands: Commands,
    mut roots: Query<(
        Entity,
        &GlobalTransform,
        &mut BuildingTiles,
        Option<&Children>,
    )>,
    characters: Query<&Position, With<Character>>,
    mounted: Query<&StreamedBuildingTile>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut resident: Local<HashSet<u32>>,
) {
    let Ok(position) = characters.single() else {
        return;
    };

    for (root, transform, mut buildings, children) in &mut roots {
        let point = transform
            .affine()
            .inverse()
            .transform_point3(position.0)
            .xz();
        if !point.is_finite() {
            continue;
        }
        let distance = |bounds| horizontal_distance_squared(bounds, point);

        resident.clear();
        if let Some(children) = children {
            for &child in children {
                let Ok(tile) = mounted.get(child) else {
                    continue;
                };
                if distance(tile.bounds) > KEEP_RADIUS_M.powi(2) {
                    commands.entity(child).despawn();
                    debug!(target: "demo::scene", ?root, tile = tile.id, reason = "outside_keep_radius", "Building tile unloaded");
                } else {
                    resident.insert(tile.id);
                }
            }
        }
        // 脱离卸载半径的未提交任务随句柄丢弃，避免传送后提交旧位置的几何。
        buildings
            .pending
            .retain(|request| distance(request.tile.bounds) <= KEEP_RADIUS_M.powi(2));
        let finished = buildings
            .pending
            .iter_mut()
            .enumerate()
            .find_map(|(index, request)| {
                check_ready(&mut request.task).map(|result| (index, result))
            });
        if let Some((index, result)) = finished {
            let tile = buildings.pending.swap_remove(index).tile;
            match result {
                Ok(prepared) => {
                    // 瓦片在后台动态生成。关系组件让它随建筑根从会话中清理。
                    commands.spawn((
                        Name::new(format!("Shinjuku building tile {}", tile.id)),
                        StreamedBuildingTile {
                            id: tile.id,
                            bounds: tile.bounds,
                        },
                        Mesh3d(meshes.add(prepared.mesh)),
                        MeshMaterial3d(buildings.material.clone()),
                        Transform::IDENTITY,
                        RigidBody::Static,
                        prepared.collider,
                        world_collision_layers(),
                        ChildOf(root),
                    ));
                    resident.insert(tile.id);
                    debug!(target: "demo::scene", ?root, tile = tile.id, reason = "near_character", "Building tile loaded");
                }
                Err(error) => {
                    buildings.failed.insert(tile.id);
                    warn!(target: "demo::scene", ?root, tile = tile.id, path = %buildings.pack.display(), %error, "Failed to load building tile");
                }
            }
        }

        while buildings.pending.len() < MAX_PENDING_TILES {
            let nearest = buildings
                .index
                .iter()
                .filter(|tile| {
                    !resident.contains(&tile.id)
                        && !buildings.failed.contains(&tile.id)
                        && !buildings
                            .pending
                            .iter()
                            .any(|request| request.tile.id == tile.id)
                })
                .map(|tile| (*tile, distance(tile.bounds)))
                .filter(|(_, distance)| *distance <= LOAD_RADIUS_M.powi(2))
                .min_by(|(_, left), (_, right)| left.total_cmp(right));
            let Some((tile, _)) = nearest else {
                break;
            };
            let pack = buildings.pack.clone();
            // 本地读取和网格构造共用受限的后台任务，不阻塞逐帧更新。
            let task =
                AsyncComputeTaskPool::get().spawn(async move { PreparedTile::load(&pack, tile) });
            buildings.pending.push(PendingTile { tile, task });
        }
    }
}
