//! 将手绘区域描边烘焙为地图专用的地表配色。

use std::{
    fs::File,
    io::{self, BufReader},
    path::Path,
};

use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use serde::Deserialize;

const LAND_COVER_VERSION: u32 = 1;
const MASK_SIZE: usize = 3072;
pub(super) const GROUND_RGBA: [u8; 4] = [154, 174, 184, 255];

/// 地图的手绘区域类别，底图和图例共用显示色。
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MapArea {
    Park,
    Woods,
    Water,
}

impl MapArea {
    /// 返回与地图地表一致的图例颜色。
    pub(crate) const fn legend_color(self) -> Color {
        let [r, g, b, a] = self.rgba();
        Color::srgba_u8(r, g, b, a)
    }

    pub(super) const fn rgba(self) -> [u8; 4] {
        match self {
            Self::Park => [147, 190, 151, 255],
            Self::Woods => [117, 163, 133, 255],
            Self::Water => [104, 166, 195, 255],
        }
    }
}

#[derive(Deserialize)]
struct LandCoverPack {
    version: u32,
    areas: Vec<AreaOutline>,
}

#[derive(Deserialize)]
struct AreaOutline {
    name: String,
    class: MapArea,
    outline: Vec<[f32; 2]>,
}

impl AreaOutline {
    fn edges(&self) -> impl Iterator<Item = (&[f32; 2], &[f32; 2])> {
        self.outline.iter().zip(self.outline.iter().cycle().skip(1))
    }

    fn is_valid(&self) -> bool {
        if self.name.trim().is_empty()
            || self.outline.len() < 3
            || !self
                .outline
                .iter()
                .flatten()
                .all(|coordinate| (0.0..=1.0).contains(coordinate))
            || self.edges().any(|(a, b)| a == b)
        {
            return false;
        }
        let twice_area = self
            .edges()
            .map(|(a, b)| f64::from(a[0]) * f64::from(b[1]) - f64::from(a[1]) * f64::from(b[0]))
            .sum::<f64>();
        twice_area.abs() > f64::EPSILON
    }
}

/// 从北向俯视坐标烘焙的地表类别，横向为东，纵向为南。
pub(super) struct MapLandCover {
    mask: Vec<Option<MapArea>>,
}

impl MapLandCover {
    /// 读取手绘区域并按资产中的顺序覆盖，相交处后绘制的区域生效。
    pub(super) fn load(path: &Path) -> io::Result<Self> {
        let pack: LandCoverPack = serde_json::from_reader(BufReader::new(File::open(path)?))?;
        if pack.version != LAND_COVER_VERSION || pack.areas.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unsupported or empty map land cover file",
            ));
        }
        for area in &pack.areas {
            if !area.is_valid() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Invalid map area outline: {:?}", area.name),
                ));
            }
        }

        let mut land_cover = Self {
            mask: vec![None; MASK_SIZE * MASK_SIZE],
        };
        for area in &pack.areas {
            land_cover.rasterize(area);
        }
        Ok(land_cover)
    }

    /// 在与地形贴图相同的归一化坐标采样，用于载入时的俯视底图。
    pub(super) fn fallback_color(&self, uv: Vec2) -> Option<[u8; 4]> {
        self.area_at(uv).map(MapArea::rgba)
    }

    /// 查询同一地表区域，供地图道路遮挡使用。
    pub(super) fn area_at(&self, uv: Vec2) -> Option<MapArea> {
        if !uv.cmpge(Vec2::ZERO).all() || !uv.cmplt(Vec2::ONE).all() {
            return None;
        }
        let texel = (uv * MASK_SIZE as f32).as_uvec2();
        self.mask[texel.y as usize * MASK_SIZE + texel.x as usize]
    }

    /// 生成独立地图相机使用的地表贴图，线性采样过渡区域边缘。
    pub(super) fn relief_image(&self) -> Image {
        let mut data = Vec::with_capacity(self.mask.len() * 4);
        for &area in &self.mask {
            data.extend_from_slice(&area.map_or(GROUND_RGBA, MapArea::rgba));
        }
        let mut image = Image::new(
            Extent3d {
                width: MASK_SIZE as u32,
                height: MASK_SIZE as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::linear();
        image
    }

    fn rasterize(&mut self, area: &AreaOutline) {
        let [top, bottom] = area.outline.iter().fold([1.0_f32, 0.0_f32], |[lo, hi], p| {
            [lo.min(p[1]), hi.max(p[1])]
        });
        let mut crossings = Vec::with_capacity(area.outline.len());
        for row in first_texel(top)..first_texel(bottom) {
            let v = (row as f32 + 0.5) / MASK_SIZE as f32;
            crossings.clear();
            // 半开区间使顶点恰好落在扫描线上时只被一条相邻边计入。
            for (&[a_u, a_v], &[b_u, b_v]) in area.edges() {
                if (a_v > v) != (b_v > v) {
                    crossings.push(a_u + (b_u - a_u) * ((v - a_v) / (b_v - a_v)));
                }
            }
            crossings.sort_unstable_by(f32::total_cmp);
            let row_base = row * MASK_SIZE;
            for pair in crossings.chunks_exact(2) {
                let start = row_base + first_texel(pair[0]);
                let end = row_base + first_texel(pair[1]);
                self.mask[start..end].fill(Some(area.class));
            }
        }
    }
}

/// 取中心落在边界处或其后的第一个纹素，四周预留一圈未着色纹素供边缘采样。
fn first_texel(uv: f32) -> usize {
    ((uv * MASK_SIZE as f32 - 0.5).ceil() as usize).clamp(1, MASK_SIZE - 1)
}
