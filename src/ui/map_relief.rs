//! 街区地图用离屏相机连续浏览全区地形和建筑，沿用玩法场景的本地坐标。

use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use bevy::{
    asset::UntypedAssetId,
    camera::{
        RenderTarget, ScalingMode,
        visibility::{NoFrustumCulling, RenderLayers},
    },
    core_pipeline::core_3d::Opaque3d,
    light::NotShadowCaster,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        render_phase::ViewBinnedRenderPhases,
        render_resource::{PipelineCache, TextureFormat},
        renderer::render_system,
        view::{ExtractedView, NoIndirectDrawing, ViewTarget},
    },
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};

use crate::scene_assembly::MapOverview;

use super::map::MapView;

const RELIEF_LAYER: usize = 1;
const RELIEF_IMAGE_WIDTH_PX: u32 = 1_536;
const RELIEF_IMAGE_HEIGHT_PX: u32 = 864;

/// 启动后后台准备全区几何，每次打开时复用缓存生成离屏画面。
#[derive(Resource, Default)]
pub(super) struct MapRelief {
    state: ReliefState,
    render_ready: Option<Arc<AtomicBool>>,
}

#[derive(Default)]
enum ReliefState {
    #[default]
    Unrequested,
    Loading(Task<io::Result<Mesh>>),
    Ready(ReliefAssets),
    Failed,
}

struct ReliefAssets {
    image: Handle<Image>,
    buildings: Handle<Mesh>,
    terrain_material: Handle<StandardMaterial>,
    buildings_material: Handle<StandardMaterial>,
    road_material: Option<Handle<StandardMaterial>>,
}

impl MapRelief {
    /// 立体地图相机渲染的底图，资源就绪前为空。
    pub(super) fn image(&self) -> Option<&Handle<Image>> {
        match &self.state {
            ReliefState::Ready(assets) => Some(&assets.image),
            _ => None,
        }
    }

    /// 当前地图相机已提交包含地形、建筑和可用道路的完整离屏画面。
    pub(super) fn is_render_ready(&self) -> bool {
        self.render_ready
            .as_ref()
            .is_some_and(|ready| ready.load(Ordering::Acquire))
    }

    /// 判断全区建筑网格是否加载失败。
    pub(super) fn failed(&self) -> bool {
        matches!(self.state, ReliefState::Failed)
    }
}

/// 投影地图几何的独立相机。验收用该标记观察地图场景生命周期。
#[derive(Component, Clone, Default)]
#[cfg_attr(feature = "acceptance-test", derive(Reflect), reflect(Component))]
struct MapReliefCamera;

/// 渲染世界按离屏相机和地图网格确认本次打开的第一帧。
#[derive(Component, Clone, ExtractComponent)]
#[extract_app(RenderApp)]
struct MapReliefFrame {
    ready: Arc<AtomicBool>,
    terrain: UntypedAssetId,
    buildings: UntypedAssetId,
    roads: Option<UntypedAssetId>,
}

/// 先准备立体资源并同步相机，地图画布再选择本帧内容。
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct MapReliefSystems;

pub(super) fn register(app: &mut App) {
    #[cfg(feature = "acceptance-test")]
    app.register_type::<MapReliefCamera>();

    app.init_resource::<MapRelief>().add_systems(
        Update,
        (prepare_relief, sync_relief_scene)
            .chain()
            .in_set(MapReliefSystems)
            .run_if(resource_exists::<MapOverview>),
    );

    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app.add_systems(
            Render,
            publish_rendered_map
                .in_set(RenderSystems::Render)
                .after(render_system),
        );
        app.add_plugins(ExtractComponentPlugin::<MapReliefFrame>::default());
    }
}

fn prepare_relief(
    overview: Res<MapOverview>,
    mut relief: ResMut<MapRelief>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    match &mut relief.state {
        ReliefState::Unrequested => {
            let source = overview.relief.clone();
            let task = AsyncComputeTaskPool::get().spawn(async move { source.load_buildings() });
            relief.state = ReliefState::Loading(task);
            info!(target: "demo::ui", before = "unrequested", after = "loading",
                reason = "map_preload", "District map relief changed");
        }
        ReliefState::Loading(task) => match check_ready(task) {
            Some(Ok(buildings)) => {
                let image = images.add(Image::new_target_texture(
                    RELIEF_IMAGE_WIDTH_PX,
                    RELIEF_IMAGE_HEIGHT_PX,
                    TextureFormat::Rgba8Unorm,
                    Some(TextureFormat::Rgba8UnormSrgb),
                ));
                let terrain_color = if overview.relief.terrain_texture.is_some() {
                    Color::WHITE
                } else {
                    MapOverview::background_color()
                };
                let terrain_material = materials.add(StandardMaterial {
                    base_color: terrain_color,
                    base_color_texture: overview.relief.terrain_texture.clone(),
                    unlit: true,
                    ..default()
                });
                // 建筑网格根据高度分档写入顶点色，保留光照对屋顶和立面的区分。
                let buildings_material = materials.add(relief_material(Color::WHITE));
                let road_material = overview.road_mesh.as_ref().map(|_| {
                    materials.add(StandardMaterial {
                        base_color: Color::WHITE,
                        unlit: true,
                        ..default()
                    })
                });
                relief.state = ReliefState::Ready(ReliefAssets {
                    image,
                    buildings: meshes.add(buildings),
                    terrain_material,
                    buildings_material,
                    road_material,
                });
                info!(target: "demo::ui", before = "loading", after = "geometry_ready",
                    reason = "geometry_loaded", "District map relief changed");
            }
            Some(Err(error)) => {
                relief.state = ReliefState::Failed;
                warn!(target: "demo::ui", before = "loading", after = "failed", %error,
                    reason = "geometry_unavailable", "Could not load district map relief");
            }
            None => {}
        },
        ReliefState::Ready(_) | ReliefState::Failed => {}
    }
}

fn relief_material(base_color: Color) -> StandardMaterial {
    StandardMaterial {
        base_color,
        perceptual_roughness: 1.0,
        reflectance: 0.0,
        ..default()
    }
}

fn sync_relief_scene(
    mut commands: Commands,
    overview: Res<MapOverview>,
    mut relief: ResMut<MapRelief>,
    views: Query<(Entity, &MapView)>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<MapReliefCamera>>,
) {
    let Ok((overlay, view)) = views.single() else {
        // 关闭地图时 ECS 删除地图根和全部子实体，包括渲染场景。
        if relief.render_ready.is_some() {
            relief.render_ready = None;
        }
        return;
    };
    let ReliefState::Ready(assets) = &relief.state else {
        return;
    };
    let transform = camera_transform(&overview, view);
    // 纹理尺寸固定。投影随画布宽高比变化，画布采样时恢复正确的世界米制比例。
    let scaling_mode = ScalingMode::Fixed {
        width: view.aspect,
        height: 1.0,
    };
    if let Ok((mut current, mut projection)) = cameras.single_mut() {
        current.set_if_neq(transform);
        if let Projection::Orthographic(ortho) = projection.bypass_change_detection()
            && (ortho.scale != view.span
                || !matches!(ortho.scaling_mode, ScalingMode::Fixed { width, .. } if width == view.aspect))
        {
            ortho.scale = view.span;
            ortho.scaling_mode = scaling_mode;
            projection.set_changed();
        }
        return;
    }
    let projection = Projection::Orthographic(OrthographicProjection {
        scaling_mode,
        scale: view.span,
        far: 2.0 * overview.width_m(),
        ..OrthographicProjection::default_3d()
    });
    let scene = commands
        .spawn_scene(relief_scene(&overview, assets))
        .insert(ChildOf(overlay))
        .id();
    let roads = overview
        .road_mesh
        .as_ref()
        .zip(assets.road_material.as_ref());
    if let Some((mesh, material)) = roads {
        let road_layer = RenderLayers::layer(RELIEF_LAYER);
        // 道路数据缺失时场景可继续浏览，不额外创建道路实体。
        commands
            .spawn_scene(bsn! {
                Name("Shinjuku relief roads")
                Mesh3d({mesh.clone()})
                MeshMaterial3d::<StandardMaterial>({material.clone()})
                NoFrustumCulling
                NotShadowCaster
                road_layer
            })
            .insert(ChildOf(scene));
    }
    let layer = RenderLayers::layer(RELIEF_LAYER);
    let clear_color = ClearColorConfig::Custom(MapOverview::background_color());
    let ready = Arc::new(AtomicBool::new(false));
    let frame = MapReliefFrame {
        ready: ready.clone(),
        terrain: overview.relief.terrain.id().untyped(),
        buildings: assets.buildings.id().untyped(),
        roads: roads.map(|(mesh, _)| mesh.id().untyped()),
    };
    // 渲染目标和直接绘制标记不支持 BSN 模板，随相机关系一同插入。
    commands
        .spawn_scene(bsn! {
            Name("Shinjuku relief camera")
            MapReliefCamera
            Camera3d
            Camera { order: -1, clear_color: {clear_color} }
            AmbientLight { brightness: 250.0 }
            projection
            transform
            layer
        })
        .insert((
            ChildOf(scene),
            RenderTarget::Image(assets.image.clone().into()),
            NoIndirectDrawing,
            frame,
        ));
    relief.render_ready = Some(ready);
}

fn publish_rendered_map(
    views: Query<(&MapReliefFrame, &ExtractedView, &ViewTarget)>,
    phases: Res<ViewBinnedRenderPhases<Opaque3d>>,
    pipelines: Res<PipelineCache>,
) {
    for (frame, view, target) in &views {
        if frame.ready.load(Ordering::Relaxed) || !target.needs_present() {
            continue;
        }
        let Some(phase) = phases.get(&view.retained_view_entity) else {
            continue;
        };
        let drawable = |asset_id| {
            phase
                .batchable_meshes
                .keys()
                .chain(phase.unbatchable_meshes.keys())
                .any(|(batch, bin)| {
                    bin.asset_id == asset_id
                        && pipelines.get_render_pipeline(batch.pipeline).is_some()
                })
        };
        if drawable(frame.terrain) && drawable(frame.buildings) && frame.roads.is_none_or(drawable)
        {
            // 离屏相机使用 LDR，Bevy 阻塞等待输出拷贝管线。此处在图形命令提交之后发布。
            frame.ready.store(true, Ordering::Release);
            info!(target: "demo::ui", before = "geometry_ready", after = "render_ready",
                reason = "first_complete_frame", "District map relief changed");
        }
    }
}

/// 地图相机对准平面上的浏览中心。
fn camera_transform(overview: &MapOverview, view: &MapView) -> Transform {
    let target = Vec3::new(view.center.x, 0.0, view.center.y);
    let rotation = view.camera_rotation();
    let offset = rotation * Vec3::Z * overview.width_m();
    Transform::from_translation(target + offset).with_rotation(rotation)
}

fn relief_scene(overview: &MapOverview, assets: &ReliefAssets) -> impl Scene + use<> {
    let light_layer = RenderLayers::layer(RELIEF_LAYER);
    let terrain_layer = light_layer.clone();
    let buildings_layer = light_layer.clone();
    bsn! {
        Name("Shinjuku relief scene")
        Transform::IDENTITY
        // 地图界面等待首张底图期间保持隐藏，离屏几何独立参与可见性计算。
        Visibility::Visible
        Children [
            Name("Shinjuku relief terrain")
            Mesh3d({overview.relief.terrain.clone()})
            MeshMaterial3d::<StandardMaterial>({assets.terrain_material.clone()})
            NoFrustumCulling
            terrain_layer
            --
            Name("Shinjuku relief buildings")
            Mesh3d({assets.buildings.clone()})
            MeshMaterial3d::<StandardMaterial>({assets.buildings_material.clone()})
            NoFrustumCulling
            buildings_layer
            --
            Name("Shinjuku relief light")
            DirectionalLight { illuminance: 15_000.0 }
            Transform::from_xyz(-4.0, 5.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y)
            light_layer
        ]
    }
}
