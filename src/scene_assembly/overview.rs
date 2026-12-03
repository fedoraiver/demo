//! 从同一份本地数据准备街区地图的俯视底图和立体几何。

use std::{
    fs::File,
    io::{self, BufReader},
    path::PathBuf,
    sync::Arc,
};

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use super::{
    map_land_cover::{GROUND_RGBA, MapArea, MapLandCover},
    map_roads::RoadNetwork,
    plateau_tiles::PlateauTile,
};

pub(super) const FOOTPRINT_SIZE: u32 = 1024;
const BUILDINGS: [u8; 4] = [103, 127, 143, 255];

/// 新宿区地图的图像和共享投影。显示范围带留白，实际越界按玩法边缘判断。
#[derive(Resource)]
pub(crate) struct MapOverview {
    pub image: Handle<Image>,
    pub relief: MapReliefSource,
    pub road_mesh: Option<Handle<Mesh>>,
    play_min: Vec2,
    play_max: Vec2,
    image_min: Vec2,
    image_span: f32,
}

impl MapOverview {
    pub(super) fn from_footprint(
        [min, max]: [Vec3; 2],
        [building_min, building_max]: [Vec3; 2],
        footprint: &[u8],
        images: &mut Assets<Image>,
        relief: MapReliefSource,
        roads: Option<(&RoadNetwork, Handle<Mesh>)>,
        land_cover: Option<&MapLandCover>,
    ) -> Option<Self> {
        let size = FOOTPRINT_SIZE as usize;
        let play_min = min.xz();
        let play_max = max.xz();
        let building_min = building_min.xz();
        let building_span = building_max.xz() - building_min;
        if footprint.len() != size * size || !building_span.cmpgt(Vec2::ZERO).all() {
            return None;
        }
        let (image_min, image_span) = Self::image_bounds([min, max]);
        let meters_per_pixel = image_span / FOOTPRINT_SIZE as f32;
        let mut pixels = Vec::with_capacity(size * size * 4);
        for y in 0..FOOTPRINT_SIZE {
            for x in 0..FOOTPRINT_SIZE {
                let pixel_center = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let position = image_min + pixel_center * meters_per_pixel;
                let uv = (position - building_min) / building_span;
                let in_building_extent = position.cmpge(play_min).all()
                    && position.cmple(play_max).all()
                    && uv.cmpge(Vec2::ZERO).all()
                    && uv.cmplt(Vec2::ONE).all();
                let occupied = if in_building_extent {
                    let pixel = (uv * FOOTPRINT_SIZE as f32)
                        .as_uvec2()
                        .min(UVec2::splat(FOOTPRINT_SIZE - 1));
                    footprint[pixel.y as usize * size + pixel.x as usize] != 0
                } else {
                    false
                };
                let color = if occupied {
                    BUILDINGS
                } else {
                    land_cover
                        .and_then(|cover| {
                            cover.fallback_color(pixel_center / FOOTPRINT_SIZE as f32)
                        })
                        .unwrap_or(GROUND_RGBA)
                };
                pixels.extend_from_slice(&color);
            }
        }
        if let Some((network, _)) = &roads {
            network.paint_overview(
                &mut pixels,
                image_min,
                image_span,
                FOOTPRINT_SIZE,
                BUILDINGS,
                MapArea::Water.rgba(),
            );
        }
        let image = images.add(Image::new(
            Extent3d {
                width: FOOTPRINT_SIZE,
                height: FOOTPRINT_SIZE,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            pixels,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        ));
        Some(Self {
            image,
            relief,
            road_mesh: roads.map(|(_, mesh)| mesh),
            play_min,
            play_max,
            image_min,
            image_span,
        })
    }

    /// 俯视底图和地形贴图共用带留白的正方形投影范围。
    pub(super) fn image_bounds([min, max]: [Vec3; 2]) -> (Vec2, f32) {
        let span = (max.xz() - min.xz()).max_element();
        ((min.xz() + max.xz() - Vec2::splat(span)) * 0.5, span)
    }

    /// 返回东向、南向的归一化图像坐标，以及是否超出玩法范围。
    #[cfg(test)]
    pub(super) fn project_player(&self, position: Vec3) -> Option<(Vec2, bool)> {
        self.player_xz(position)
            .map(|(clamped, outside)| ((clamped - self.image_min) / self.image_span, outside))
    }

    /// 返回限制在玩法边界内的人物水平坐标，以及是否超出边界。
    pub(crate) fn player_xz(&self, position: Vec3) -> Option<(Vec2, bool)> {
        let point = position.xz();
        if !point.is_finite() {
            return None;
        }
        let clamped = point.clamp(self.play_min, self.play_max);
        Some((clamped, clamped != point))
    }

    /// 地图中心在世界坐标的东、南两轴上的位置。
    pub(crate) fn center(&self) -> Vec2 {
        self.image_min + Vec2::splat(self.image_span * 0.5)
    }

    /// 地图横向覆盖的实际米数，供比例尺使用。
    pub(crate) fn width_m(&self) -> f32 {
        self.image_span
    }

    /// 地图超出可绘制数据的区域沿用地面配色。
    pub(crate) const fn background_color() -> Color {
        Color::srgb_u8(GROUND_RGBA[0], GROUND_RGBA[1], GROUND_RGBA[2])
    }

    /// 测试使用底图的建筑颜色定位占用像素。
    #[cfg(test)]
    pub(super) fn building_color() -> Color {
        let [r, g, b, a] = BUILDINGS;
        Color::srgba_u8(r, g, b, a)
    }
}

/// 地图地形和配色贴图，以及独立读取的全区建筑几何。
#[derive(Clone)]
pub(crate) struct MapReliefSource {
    pub terrain: Handle<Mesh>,
    pub terrain_texture: Option<Handle<Image>>,
    pub(super) building_ground: avian3d::prelude::Collider,
    pub(super) building_ground_bounds: [Vec3; 2],
    pub(super) buildings_pack: PathBuf,
    pub(super) buildings_tiles: Arc<[PlateauTile]>,
}

const BUILDING_GROUND_RAY_MARGIN_M: f32 = 1.0;
const LOW_RISE_LIMIT_M: f32 = 12.0;
const MID_RISE_LIMIT_M: f32 = 35.0;
const HIGH_RISE_LIMIT_M: f32 = 75.0;
const BUILDING_HEIGHT_COLORS: [[u8; 3]; 4] =
    [[63, 82, 96], [76, 98, 122], [100, 99, 122], [123, 103, 94]];

impl MapReliefSource {
    /// 读取全部建筑瓦片并合并为保留索引的渲染网格，供后台任务调用。
    pub(crate) fn load_buildings(&self) -> io::Result<Mesh> {
        let mut reader = BufReader::new(File::open(&self.buildings_pack).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("{}: {error}", self.buildings_pack.display()),
            )
        })?);
        let mut vertices = Vec::new();
        let mut colors = Vec::new();
        let mut indices = Vec::new();
        let palette = BUILDING_HEIGHT_COLORS.map(|[r, g, b]| {
            let color = Color::srgb_u8(r, g, b).to_linear();
            [color.red, color.green, color.blue, color.alpha]
        });
        let [ground_min, ground_max] = self.building_ground_bounds;
        let ray_y = ground_max.y + BUILDING_GROUND_RAY_MARGIN_M;
        let ray_length = ray_y - ground_min.y + BUILDING_GROUND_RAY_MARGIN_M;
        let ground_height = |center: Vec2| {
            self.building_ground
                .cast_ray(
                    Vec3::ZERO,
                    Quat::IDENTITY,
                    Vec3::new(center.x, ray_y, center.y),
                    Vec3::NEG_Y,
                    ray_length,
                    false,
                )
                .map(|(distance, _)| ray_y - distance)
        };
        for tile in self.buildings_tiles.iter().copied() {
            let mut chunk = tile.read_chunk(&mut reader).map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!(
                        "{} (tile {}): {error}",
                        self.buildings_pack.display(),
                        tile.id
                    ),
                )
            })?;
            let height_bands =
                flatten_building_groups(&mut chunk.vertices, &chunk.triangles, &ground_height);
            // 同一投影方向的面共享顶点，屋顶与主要朝向不同的立面保留折角。
            let mut remapped = vec![[u32::MAX; 3]; chunk.vertices.len()];
            for triangle in chunk.triangles {
                let points = triangle.map(|index| Vec3::from_array(chunk.vertices[index as usize]));
                let side = dominant_normal_axis(points);
                for index in triangle {
                    let index = index as usize;
                    let rendered = &mut remapped[index][side];
                    if *rendered == u32::MAX {
                        *rendered = u32::try_from(vertices.len() + 1).map_err(|_| {
                            io::Error::new(
                                io::ErrorKind::InvalidData,
                                "Building overview exceeds 32-bit mesh indices",
                            )
                        })? - 1;
                        vertices.push(chunk.vertices[index]);
                        colors.push(palette[height_bands[index]]);
                    }
                    indices.push(*rendered);
                }
            }
        }
        // 全区网格只用于远景渲染。保留索引能降低合批后的内存和上传开销。
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vertices)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_indices(Indices::U32(indices));
        mesh.compute_area_weighted_normals();
        Ok(mesh)
    }
}

/// 离线网格没有地物标识。按瓦片内的连通组平移，每组保持几何与原始高度档。
fn flatten_building_groups(
    vertices: &mut [[f32; 3]],
    triangles: &[[u32; 3]],
    ground_height: &impl Fn(Vec2) -> Option<f32>,
) -> Vec<usize> {
    let mut parents: Vec<_> = (0..vertices.len()).collect();
    for triangle in triangles {
        let roots = triangle.map(|index| building_component(&mut parents, index as usize));
        let [a, b, c] = roots;
        let root = a.min(b).min(c);
        for previous_root in roots {
            parents[previous_root] = root;
        }
    }

    let mut bounds =
        vec![[Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)]; vertices.len()];
    for (index, &point) in vertices.iter().enumerate() {
        let root = building_component(&mut parents, index);
        parents[index] = root;
        let point = Vec3::from_array(point);
        let [min, max] = &mut bounds[root];
        *min = min.min(point);
        *max = max.max(point);
    }

    let mut placements = vec![None; vertices.len()];
    vertices
        .iter_mut()
        .zip(parents)
        .map(|(vertex, root)| {
            let (ground, band) = *placements[root].get_or_insert_with(|| {
                let [min, max] = bounds[root];
                // 用一处原地面高程归零；屋顶与其他分离面组仍保留相对地面的高度。
                let center = (min.xz() + max.xz()) * 0.5;
                let ground = ground_height(center).unwrap_or(min.y);
                (ground, building_height_band(max.y - min.y))
            });
            vertex[1] -= ground;
            band
        })
        .collect()
}

fn building_height_band(height: f32) -> usize {
    if height < LOW_RISE_LIMIT_M {
        0
    } else if height < MID_RISE_LIMIT_M {
        1
    } else if height < HIGH_RISE_LIMIT_M {
        2
    } else {
        3
    }
}

fn building_component(parents: &mut [usize], mut index: usize) -> usize {
    while parents[index] != index {
        let parent = parents[index];
        parents[index] = parents[parent];
        index = parents[index];
    }
    index
}

fn dominant_normal_axis([a, b, c]: [Vec3; 3]) -> usize {
    let normal = (b - a).cross(c - a).abs();
    if normal.y >= normal.x.max(normal.z) {
        1
    } else if normal.x >= normal.z {
        0
    } else {
        2
    }
}
