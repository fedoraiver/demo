//! 读取新宿道路中心线，为地图生成平面道路和同尺度的俯视底图。

use std::{
    fs::File,
    io::{self, BufReader},
    path::Path,
};

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use serde::Deserialize;

const ROAD_PACK_VERSION: u32 = 1;
const MIN_POINT_SEPARATION_M: f32 = 0.05;
const MAX_SAMPLE_SPACING_M: f32 = 10.0;
const ROAD_CLEARANCE_M: f32 = 0.30;
const CLASS_HEIGHT_STEP_M: f32 = 0.04;
const MAX_JOIN_WIDTH_FACTOR: f32 = 2.0;

struct RoadStyle {
    width_m: f32,
    color: [u8; 4],
    crosses_water: bool,
}

// 由支路到快速路逐级提高可读性，宽度为地图显示比例。
const ROAD_STYLES: [RoadStyle; 4] = [
    RoadStyle {
        width_m: 4.0,
        color: [206, 217, 220, 255],
        crosses_water: false,
    },
    RoadStyle {
        width_m: 7.0,
        color: [231, 228, 207, 255],
        crosses_water: false,
    },
    RoadStyle {
        width_m: 11.0,
        color: [246, 210, 156, 255],
        crosses_water: true,
    },
    RoadStyle {
        width_m: 15.0,
        color: [243, 169, 112, 255],
        crosses_water: true,
    },
];

#[derive(Deserialize)]
struct RoadPack {
    version: u32,
    roads: Vec<Road>,
}

#[derive(Deserialize)]
struct Road {
    class: usize,
    points: Vec<[f32; 2]>,
}

/// 地图使用的道路中心线，水平坐标与建筑和地形相同。
pub(super) struct RoadNetwork {
    roads: Vec<Road>,
}

impl RoadNetwork {
    /// 读取本地道路包并过滤量化后重叠的相邻点。
    pub(super) fn load(path: &Path) -> io::Result<Self> {
        let mut pack: RoadPack = serde_json::from_reader(BufReader::new(File::open(path)?))?;
        if pack.version != ROAD_PACK_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unsupported road network version",
            ));
        }
        for road in &mut pack.roads {
            if road.class >= ROAD_STYLES.len()
                || !road.points.iter().flatten().all(|value| value.is_finite())
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid road class or coordinates",
                ));
            }
            road.points.dedup_by(|a, b| {
                Vec2::from_array(*a).distance_squared(Vec2::from_array(*b))
                    < MIN_POINT_SEPARATION_M.powi(2)
            });
        }
        pack.roads.retain(|road| road.points.len() >= 2);
        if pack.roads.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Road network has no usable segments",
            ));
        }
        Ok(Self { roads: pack.roads })
    }

    /// 生成贴合地图平面的带状网格，高度偏移仅用于道路叠放。
    pub(super) fn mesh(
        &self,
        [min, max]: [Vec2; 2],
        is_water: impl Fn(Vec2) -> bool,
    ) -> Option<Mesh> {
        let outside_map = |point: &[f32; 2]| {
            let point = Vec2::from_array(*point);
            !point.cmpge(min).all() || !point.cmple(max).all()
        };
        let mut positions = Vec::new();
        let mut colors = Vec::new();
        let mut indices = Vec::new();
        let mut samples = Vec::new();

        for road in &self.roads {
            let style = &ROAD_STYLES[road.class];
            let [r, g, b, a] = style.color;
            let linear = Color::srgba_u8(r, g, b, a).to_linear();
            let color = [linear.red, linear.green, linear.blue, linear.alpha];
            // 不同层级相交时，让主要道路保留清晰的颜色。
            let lift = ROAD_CLEARANCE_M + CLASS_HEIGHT_STEP_M * road.class as f32;
            for points in road
                .points
                .split(outside_map)
                .filter(|path| path.len() >= 2)
            {
                sample_path(points, &mut samples);
                let mut previous_row = None;
                for (index, &point) in samples.iter().enumerate() {
                    let edge = join_offset(&samples, index) * (style.width_m * 0.5);
                    let left = point - edge;
                    let right = point + edge;
                    if !style.crosses_water && [left, point, right].into_iter().any(&is_water) {
                        // 手绘水域遮住街巷，保留承担跨水连接的主要道路。
                        previous_row = None;
                        continue;
                    }
                    let row = u32::try_from(positions.len() + 1).ok()? - 1;
                    positions.extend([[left.x, lift, left.y], [right.x, lift, right.y]]);
                    colors.extend([color; 2]);
                    if let Some(previous) = previous_row {
                        push_triangle([previous, previous + 1, row], &positions, &mut indices);
                        push_triangle([previous + 1, row + 1, row], &positions, &mut indices);
                    }
                    previous_row = Some(row);
                }
            }
        }

        if indices.is_empty() {
            return None;
        }
        let normals = vec![Vec3::Y.to_array(); positions.len()];
        Some(
            Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::RENDER_WORLD,
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
            .with_inserted_indices(Indices::U32(indices)),
        )
    }

    /// 用同一套层级和宽度覆盖北向底图中的地面像素，并保留建筑覆盖范围。
    pub(super) fn paint_overview(
        &self,
        pixels: &mut [u8],
        image_min: Vec2,
        image_span: f32,
        size: u32,
        building: [u8; 4],
        water: [u8; 4],
    ) {
        let meters_per_pixel = image_span / size as f32;
        let to_pixel =
            |point| (Vec2::from_array(point) - image_min) / meters_per_pixel - Vec2::splat(0.5);
        let size = size as usize;
        let mut coverage = vec![0; size * size];
        for (class, style) in ROAD_STYLES.iter().enumerate() {
            let radius_px = style.width_m / (2.0 * meters_per_pixel);
            coverage.fill(0);
            // 一类道路取同一像素的最大覆盖量，共用端点的短线不会越叠越亮。
            for road in self.roads.iter().filter(|road| road.class == class) {
                for pair in road.points.windows(2) {
                    rasterize_segment(
                        &mut coverage,
                        size,
                        to_pixel(pair[0]),
                        to_pixel(pair[1]),
                        radius_px,
                    );
                }
            }
            for (pixel, &alpha) in pixels.chunks_exact_mut(4).zip(&coverage) {
                if alpha == 0 || pixel == building || (!style.crosses_water && pixel == water) {
                    continue;
                }
                let alpha = u16::from(alpha);
                for (channel, color) in pixel.iter_mut().zip(style.color) {
                    *channel =
                        ((u16::from(*channel) * (255 - alpha) + u16::from(color) * alpha + 127)
                            / 255) as u8;
                }
            }
        }
    }
}

fn sample_path(points: &[[f32; 2]], samples: &mut Vec<Vec2>) {
    samples.clear();
    samples.push(Vec2::from_array(points[0]));
    for pair in points.windows(2) {
        let a = Vec2::from_array(pair[0]);
        let b = Vec2::from_array(pair[1]);
        let divisions = (a.distance(b) / MAX_SAMPLE_SPACING_M).ceil() as u32;
        for step in 1..divisions {
            samples.push(a.lerp(b, step as f32 / divisions as f32));
        }
        samples.push(b);
    }
}

/// 环形中心线首尾共享方向。限制尖角的斜接长度，避免产生跨街区的尖刺。
fn join_offset(samples: &[Vec2], index: usize) -> Vec2 {
    let point = samples[index];
    let last = samples.len() - 1;
    let closed = last > 2 && samples[0] == samples[last];
    let previous = if index == 0 && closed {
        samples[last - 1]
    } else {
        samples[index.saturating_sub(1)]
    };
    let next = if index == last && closed {
        samples[1]
    } else {
        samples[(index + 1).min(last)]
    };
    let incoming = (point - previous).normalize_or_zero();
    let outgoing = (next - point).normalize_or_zero();
    let reference = if incoming == Vec2::ZERO {
        outgoing
    } else {
        incoming
    };
    let normal = (incoming + outgoing)
        .try_normalize()
        .unwrap_or(reference)
        .perp();
    normal
        * normal
            .dot(reference.perp())
            .max(MAX_JOIN_WIDTH_FACTOR.recip())
            .recip()
}

fn push_triangle(triangle: [u32; 3], positions: &[[f32; 3]], indices: &mut Vec<u32>) {
    let [a, b, c] = triangle.map(|index| Vec3::from_array(positions[index as usize]));
    // 紧转弯的内侧边可能交叉，按实际投影面积纠正朝向并跳过退化面。
    let signed_area = (b - a).xz().perp_dot((c - a).xz());
    if signed_area < 0.0 {
        indices.extend(triangle);
    } else if signed_area > 0.0 {
        indices.extend([triangle[0], triangle[2], triangle[1]]);
    }
}

fn rasterize_segment(coverage: &mut [u8], size: usize, a: Vec2, b: Vec2, radius: f32) {
    let direction = b - a;
    let length_squared = direction.length_squared();
    if !length_squared.is_finite() || length_squared == 0.0 {
        return;
    }
    let reach = Vec2::splat(radius + 0.5);
    let corner_min = (a.min(b) - reach).ceil().max(Vec2::ZERO).as_ivec2();
    let corner_max = (a.max(b) + reach)
        .floor()
        .min(Vec2::splat((size - 1) as f32))
        .as_ivec2();
    for row in corner_min.y..=corner_max.y {
        for column in corner_min.x..=corner_max.x {
            let offset = Vec2::new(column as f32, row as f32) - a;
            let t = (offset.dot(direction) / length_squared).clamp(0.0, 1.0);
            let distance = (offset - t * direction).length();
            let alpha = ((reach.x - distance).clamp(0.0, 1.0) * 255.0).round() as u8;
            let pixel = &mut coverage[row as usize * size + column as usize];
            *pixel = (*pixel).max(alpha);
        }
    }
}
