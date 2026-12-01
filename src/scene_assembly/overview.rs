//! 使用建筑瓦片的离线投影底图，保持地图和人物坐标的米制比例。

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

pub(super) const FOOTPRINT_SIZE: u32 = 1024;
const BACKGROUND: [u8; 4] = [19, 32, 43, 255];
const GROUND: [u8; 4] = [73, 85, 79, 255];
const BUILDINGS: [u8; 4] = [200, 190, 164, 255];

/// 新宿区地图的图像和共享投影。显示范围带留白，实际越界按玩法边缘判断。
#[derive(Resource)]
pub(crate) struct MapOverview {
    pub image: Handle<Image>,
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
    ) -> Option<Self> {
        let size = FOOTPRINT_SIZE as usize;
        let play_min = min.xz();
        let play_max = max.xz();
        let building_min = building_min.xz();
        let building_span = building_max.xz() - building_min;
        if footprint.len() != size * size || !building_span.cmpgt(Vec2::ZERO).all() {
            return None;
        }
        // 用正方形范围保持东西与南北比例一致，建筑投影直接取自完整数据包。
        let image_span = (play_max - play_min).max_element();
        let image_min = (play_min + play_max - Vec2::splat(image_span)) * 0.5;
        let meters_per_pixel = image_span / FOOTPRINT_SIZE as f32;
        let mut pixels = Vec::with_capacity(size * size * 4);
        for y in 0..FOOTPRINT_SIZE {
            for x in 0..FOOTPRINT_SIZE {
                let position =
                    image_min + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * meters_per_pixel;
                let color = if position.cmpge(play_min).all() && position.cmple(play_max).all() {
                    let uv = (position - building_min) / building_span;
                    if uv.cmpge(Vec2::ZERO).all() && uv.cmplt(Vec2::ONE).all() {
                        let pixel = (uv * FOOTPRINT_SIZE as f32)
                            .as_uvec2()
                            .min(UVec2::splat(FOOTPRINT_SIZE - 1));
                        if footprint[pixel.y as usize * size + pixel.x as usize] != 0 {
                            BUILDINGS
                        } else {
                            GROUND
                        }
                    } else {
                        GROUND
                    }
                } else {
                    BACKGROUND
                };
                pixels.extend_from_slice(&color);
            }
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
            play_min,
            play_max,
            image_min,
            image_span,
        })
    }

    /// 返回东向、南向的归一化图像坐标，以及是否超出玩法范围。
    pub(crate) fn project_player(&self, position: Vec3) -> Option<(Vec2, bool)> {
        let point = position.xz();
        if !point.is_finite() {
            return None;
        }
        let clamped = point.clamp(self.play_min, self.play_max);
        Some((
            (clamped - self.image_min) / self.image_span,
            clamped != point,
        ))
    }

    /// 地图横向覆盖的实际米数，供比例尺使用。
    pub(crate) fn width_m(&self) -> f32 {
        self.image_span
    }

    /// 建筑图例沿用图中颜色。
    pub(crate) fn building_color() -> Color {
        let [r, g, b, a] = BUILDINGS;
        Color::srgba_u8(r, g, b, a)
    }
}
