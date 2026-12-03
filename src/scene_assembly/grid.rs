//! 为街区表面生成以米为单位的网格纹理与 UV。

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

const TEXELS_PER_METER: u32 = 256;
const MINOR_INTERVAL_M: f32 = 0.2;
const MAJOR_HALF_WIDTH_M: f32 = 0.018;
const MINOR_HALF_WIDTH_M: f32 = 0.006;
const MAJOR_LINE_SHADE: u8 = 80;
const MINOR_LINE_SHADE: u8 = 170;

/// 地形以整张地图的水平坐标对齐，建筑各平面沿表面轴投影。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum GridProjection {
    Ground,
    Building,
}

impl GridProjection {
    pub(super) fn insert_uvs(self, mesh: &mut Mesh) {
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|attribute| attribute.as_float3())
            .expect("Grid mesh requires float3 positions");
        let uvs: Vec<[f32; 2]> = match self {
            Self::Ground => positions.iter().map(|&[x, _, z]| [x, z]).collect(),
            Self::Building => {
                let normals = mesh
                    .attribute(Mesh::ATTRIBUTE_NORMAL)
                    .and_then(|attribute| attribute.as_float3())
                    .expect("Building grid requires float3 face normals");
                positions
                    .iter()
                    .zip(normals)
                    .map(|(&position, &normal)| building_uv(position.into(), normal.into()))
                    .collect()
            }
        };
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    }
}

fn building_uv(position: Vec3, normal: Vec3) -> [f32; 2] {
    // 水平面使用 XZ，立面和斜屋顶使用沿表面的单位轴，斜墙上的线距同样为米。
    let across = Vec3::Y.cross(normal);
    if across.length_squared() < 0.0001 {
        return [position.x, position.z];
    }
    let Some(u) = across.try_normalize() else {
        return [position.x, position.z];
    };
    let v = normal.cross(u);
    [position.dot(u), position.dot(v)]
}

/// 同一个一米图块供地面和建筑使用，远处通过预滤波层混合线条。
pub(super) fn meter_grid_texture() -> Image {
    let size = TEXELS_PER_METER;
    let mut image = Image::new_uninit(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        anisotropy_clamp: 8,
        ..ImageSamplerDescriptor::linear()
    });
    image.texture_descriptor.mip_level_count = size.ilog2() + 1;

    let axis: Vec<u8> = (0..size)
        .map(|texel| axis_shade((texel as f32 + 0.5) / size as f32))
        .collect();
    let tile: Vec<u8> = axis
        .iter()
        .flat_map(|&y| axis.iter().map(move |&x| x.min(y)))
        .collect();
    let mut data = Vec::new();
    let mut width = size as usize;
    // 从图块开始依次写入每一层，每个下层像素取上层四点的线性亮度均值。
    let mut level = tile;
    loop {
        data.extend(level.iter().flat_map(|&shade| [shade, shade, shade, 255]));
        if width == 1 {
            break;
        }
        level = level
            .chunks_exact(width * 2)
            .flat_map(|rows| {
                let (top, bottom) = rows.split_at(width);
                top.chunks_exact(2)
                    .zip(bottom.chunks_exact(2))
                    .map(|(a, b)| {
                        let sum =
                            u16::from(a[0]) + u16::from(a[1]) + u16::from(b[0]) + u16::from(b[1]);
                        ((sum + 2) / 4) as u8
                    })
            })
            .collect();
        width /= 2;
    }
    image.data = Some(data);
    image
}

fn axis_shade(position_m: f32) -> u8 {
    let major_distance_m = position_m.min(1.0 - position_m);
    let minor_cell = position_m / MINOR_INTERVAL_M;
    let minor_distance_m = (minor_cell - minor_cell.round()).abs() * MINOR_INTERVAL_M;
    if major_distance_m < MAJOR_HALF_WIDTH_M {
        MAJOR_LINE_SHADE
    } else if minor_distance_m < MINOR_HALF_WIDTH_M {
        MINOR_LINE_SHADE
    } else {
        255
    }
}
