//! 生成贴着地面几何的米制网格，为移动提供固定的距离参照。

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

const MINOR_STEP_M: f32 = 1.0;
const MAJOR_STEP_M: f32 = 5.0;
const MINOR_HALF_WIDTH_M: f32 = 0.028;
const MAJOR_HALF_WIDTH_M: f32 = 0.060;
const TILE_TEXELS: usize = 256;

pub(super) fn mesh(cuboid: Cuboid) -> Mesh {
    let mesh = Mesh::from(cuboid);
    let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap();
    let normals = mesh.attribute(Mesh::ATTRIBUTE_NORMAL).unwrap();
    // 一个 UV 单位对应实际五米，侧面的竖向刻度从地面顶面起算。
    let uvs: Vec<_> = positions
        .as_float3()
        .unwrap()
        .iter()
        .zip(normals.as_float3().unwrap())
        .map(|(&[x, y, z], &[nx, ny, _])| {
            let (u, v) = if ny != 0.0 {
                (x, z)
            } else {
                (if nx != 0.0 { z } else { x }, y - cuboid.half_size.y)
            };
            [u / MAJOR_STEP_M, v / MAJOR_STEP_M]
        })
        .collect();
    mesh.with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
}

pub(super) fn texture() -> Image {
    let axis: Vec<u32> = (0..TILE_TEXELS)
        .map(|index| {
            let position = (index as f32 + 0.5) * MAJOR_STEP_M / TILE_TEXELS as f32;
            let minor_offset = position - (position / MINOR_STEP_M).round() * MINOR_STEP_M;
            if position.min(MAJOR_STEP_M - position) < MAJOR_HALF_WIDTH_M {
                255
            } else if minor_offset.abs() < MINOR_HALF_WIDTH_M {
                174
            } else {
                82
            }
        })
        .collect();

    let mut image = Image::new_uninit(
        Extent3d {
            width: TILE_TEXELS as u32,
            height: TILE_TEXELS as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    );
    let mip_count = TILE_TEXELS.ilog2() + 1;
    image.texture_descriptor.mip_level_count = mip_count;
    let mut sampler = ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..default()
    };
    sampler.set_anisotropic_filter(8);
    image.sampler = ImageSampler::Descriptor(sampler);

    // 远处斜视时对线色取面积平均，减少移动时细线的闪烁。
    let mut pixels = Vec::new();
    for level in 0..mip_count {
        let span = 1 << level;
        for rows in axis.chunks_exact(span) {
            for columns in axis.chunks_exact(span) {
                let sum: u32 = rows
                    .iter()
                    .flat_map(|&row| columns.iter().map(move |&column| row.max(column)))
                    .sum();
                let intensity = (sum / (span * span) as u32) as u8;
                pixels.extend_from_slice(&[intensity, intensity, intensity, 255]);
            }
        }
    }
    image.data = Some(pixels);
    image
}
