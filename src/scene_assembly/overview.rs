//! 从街区网格生成北向上的地图图像，并共享世界坐标投影。

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use super::helsinki::SurfaceData;

const MAP_TEXTURE_SIZE: u32 = 1024;
const BACKGROUND: [u8; 4] = [19, 32, 43, 255];
const WATER: [u8; 4] = [41, 69, 86, 255];
const GROUND: [u8; 4] = [73, 85, 79, 255];
const BUILDINGS: [u8; 4] = [200, 190, 164, 255];

/// 街区地图的共享图像与投影范围。
#[derive(Resource)]
pub(crate) struct MapOverview {
    pub image: Handle<Image>,
    min_xz: Vec2,
    span_xz: Vec2,
}

impl MapOverview {
    pub(super) fn new(
        [min, max]: [Vec3; 2],
        ground: &SurfaceData,
        water: &SurfaceData,
        buildings: &SurfaceData,
        images: &mut Assets<Image>,
    ) -> Self {
        let min_xz = min.xz();
        let span_xz = (max - min).xz();
        let pixels_per_meter = Vec2::splat(MAP_TEXTURE_SIZE as f32) / span_xz;
        let project_pixel =
            |position: [f32; 3]| (Vec3::from_array(position).xz() - min_xz) * pixels_per_meter;
        let mut pixels = BACKGROUND.repeat((MAP_TEXTURE_SIZE * MAP_TEXTURE_SIZE) as usize);
        for (surface, color) in [(ground, GROUND), (water, WATER), (buildings, BUILDINGS)] {
            rasterize(surface, project_pixel, color, &mut pixels);
        }
        let image = images.add(Image::new(
            Extent3d {
                width: MAP_TEXTURE_SIZE,
                height: MAP_TEXTURE_SIZE,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            pixels,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        ));
        Self {
            image,
            min_xz,
            span_xz,
        }
    }

    /// 返回东向、南向的归一化图像坐标，保留越界值以便界面标明玩家是否已出界。
    pub(crate) fn project(&self, world_position: Vec3) -> Vec2 {
        (world_position.xz() - self.min_xz) / self.span_xz
    }

    /// 地图横向覆盖的实际米数，供比例尺使用。
    pub(crate) fn width_m(&self) -> f32 {
        self.span_xz.x
    }

    /// 建筑图例沿用图中颜色。
    pub(crate) fn building_color() -> Color {
        let [r, g, b, a] = BUILDINGS;
        Color::srgba_u8(r, g, b, a)
    }
}

fn rasterize(
    surface: &SurfaceData,
    project_pixel: impl Fn([f32; 3]) -> Vec2,
    color: [u8; 4],
    pixels: &mut [u8],
) {
    let dimensions = UVec2::splat(MAP_TEXTURE_SIZE);
    let vertices: Vec<_> = surface
        .vertices
        .iter()
        .copied()
        .map(project_pixel)
        .collect();
    // 将投影后有面积的三角形填到像素中心，保留屋顶轮廓并跳过垂直墙面。
    for triangle in &surface.triangles {
        let [a, b, c] = triangle.map(|index| vertices[index as usize]);
        let signed_area = (b - a).perp_dot(c - a);
        if signed_area == 0.0 {
            continue;
        }
        let winding = signed_area.signum();
        let min = a.min(b).min(c).floor().as_uvec2();
        let max = a.max(b).max(c).ceil().as_uvec2().min(dimensions);
        for y in min.y..max.y {
            for x in min.x..max.x {
                let point = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                if winding * (b - a).perp_dot(point - a) >= 0.0
                    && winding * (c - b).perp_dot(point - b) >= 0.0
                    && winding * (a - c).perp_dot(point - c) >= 0.0
                {
                    let index = ((y * dimensions.x + x) * 4) as usize;
                    pixels[index..index + 4].copy_from_slice(&color);
                }
            }
        }
    }
}
