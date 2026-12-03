//! 街区地图用同一个视图呈现缩放、平移和倾斜。

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::{
    input::{
        InputSystems,
        mouse::{AccumulatedMouseScroll, MouseScrollPixelsPerLine},
    },
    prelude::*,
    window::PrimaryWindow,
};
use bevy_enhanced_input::prelude::ContextActivity;

use crate::{
    character::Character,
    first_person::{ControlsCharacter, GameplayContext, MouseCaptureSystems},
    game_flow::AppState,
    scene_assembly::MapOverview,
};

use super::{
    map_layout::{
        FlatMapImage, MapCanvas, MapNorthArrow, MapOrbitHint, MapPlayerLabel, MapReliefStatus,
        MapScaleBar, MapScaleLabel, ReliefMapImage, map_scene,
    },
    map_relief::{self, MapRelief},
    theme::UiTheme,
};

const ATTRIBUTION_FONT: &str = "ui/fonts/map-attribution.ttf";
const MIN_SPAN_M: f32 = 200.0;
const MAX_DISTRICT_SPAN_FACTOR: f32 = 1.5;
const ZOOM_FACTOR_PER_LINE: f32 = 1.2;
const ZOOM_RESPONSE_PER_SECOND: f32 = 14.0;
const ZOOM_SETTLE_FRACTION: f32 = 0.0005;
const TILT_START_SPAN_M: f32 = 4600.0;
const TILT_FULL_SPAN_M: f32 = 1450.0;
// 从垂直俯视起算，角度增大时建筑侧面更明显。
const MAX_TILT_RAD: f32 = 50.0_f32.to_radians();
const TILT_SETTLE_RAD: f32 = 0.0005;
const ORBIT_MIN_TILT_RAD: f32 = 2.0_f32.to_radians();
const SCALE_TARGET_PX: f32 = 124.0;

/// 地图打开时存在的界面根节点，第一人称用其存在性切换捕获。
#[derive(Component, Clone, Default)]
#[cfg_attr(feature = "acceptance-test", derive(Reflect), reflect(Component))]
pub(crate) struct MapOverlay;

#[derive(Resource)]
struct MapAttributionFont {
    handle: Handle<Font>,
}

impl FromWorld for MapAttributionFont {
    fn from_world(world: &mut World) -> Self {
        Self {
            handle: world.resource::<AssetServer>().load(ATTRIBUTION_FONT),
        }
    }
}

/// 中心使用世界东、南坐标，span 为画布纵向米数，tilt 自垂直俯视起算。
#[derive(Component, Clone, Default)]
#[cfg_attr(feature = "acceptance-test", derive(Reflect), reflect(Component))]
pub(super) struct MapView {
    pub(super) center: Vec2,
    pub(super) span: f32,
    pub(super) target_span: f32,
    pub(super) aspect: f32,
    pub(super) yaw: f32,
    pub(super) tilt: f32,
    zoom_anchor: Vec2,
}

impl MapView {
    /// 用固定旋转表达俯视时的上方，避开垂直位姿的 look-at 奇点。
    pub(super) fn camera_rotation(&self) -> Quat {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(self.tilt - FRAC_PI_2)
    }

    fn canvas_span(&self) -> Vec2 {
        self.span * Vec2::new(self.aspect, 1.0)
    }

    /// 将以画布中心为原点的偏移投到参考地平面，并补偿倾角带来的纵向缩短。
    fn ground_offset(&self, offset: Vec2) -> Vec2 {
        let rotation = self.camera_rotation();
        let right = (rotation * Vec3::X).xz();
        let up = (rotation * Vec3::Y).xz();
        let offset_m = offset * self.canvas_span();
        right * offset_m.x - up * (offset_m.y / up.length_squared())
    }
}

#[derive(Component, Clone, Default)]
pub(super) struct MapDrag {
    active: Option<(MouseButton, Vec2)>,
}

/// 人物在当前地图投影中的标记。
#[derive(Component, Clone, Default)]
#[cfg_attr(feature = "acceptance-test", derive(Reflect), reflect(Component))]
pub(super) struct MapPlayerMarker;

pub(super) fn register(app: &mut App) {
    #[cfg(feature = "acceptance-test")]
    app.register_type::<MapOverlay>()
        .register_type::<MapView>()
        .register_type::<MapPlayerMarker>();

    map_relief::register(app);
    app.init_resource::<MapAttributionFont>()
        .add_systems(
            PreUpdate,
            (
                // 首张完整底图就绪后再交出鼠标，显隐和输入归属在同帧生效。
                (toggle_map, present_map)
                    .chain()
                    .after(InputSystems)
                    .before(MouseCaptureSystems),
                (update_map_input, advance_map_view)
                    .chain()
                    .after(MouseCaptureSystems),
            )
                .run_if(resource_exists::<MapOverview>)
                .run_if(in_state(AppState::Running)),
        )
        .add_systems(
            Update,
            (
                (sync_map_display, sync_player_marker).after(map_relief::MapReliefSystems),
                sync_map_chrome,
            )
                .run_if(resource_exists::<MapOverview>)
                .run_if(in_state(AppState::Running)),
        )
        .add_systems(OnExit(AppState::Running), close_map_on_exit);
}

fn toggle_map(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    overview: Res<MapOverview>,
    theme: Res<UiTheme>,
    font: Res<MapAttributionFont>,
    windows: Query<&Window, With<PrimaryWindow>>,
    controllers: Query<(&ControlsCharacter, &ContextActivity<GameplayContext>)>,
    roots: Query<Entity, With<MapView>>,
) {
    if !keys.just_pressed(KeyCode::KeyM) || keys.any_just_pressed([KeyCode::Escape, KeyCode::F3]) {
        return;
    }
    let Some(window) = windows.single().ok().filter(|window| window.focused) else {
        return;
    };
    let controller = controllers.single().ok();
    let open = roots.is_empty();
    if open {
        // 失焦曾停用玩法时仍可用 M 关闭已打开的地图。
        if !controller.is_some_and(|(_, activity)| **activity) {
            return;
        }
        let theme = theme.for_fixed_menu(Vec2::new(window.width(), window.height()));
        let span = overview.width_m();
        let view = MapView {
            center: overview.center(),
            span,
            target_span: span,
            aspect: window_aspect(window),
            ..default()
        };
        commands.spawn_scene(map_scene(&theme, &overview, font.handle.clone(), view));
    } else {
        for root in &roots {
            commands.entity(root).despawn();
        }
    }
    let character = controller.map(|(target, _)| target.character);
    info!(target: "demo::ui", ?character, before = !open, after = open,
        reason = "map_binding", "Map opening request changed");
}

fn present_map(
    mut commands: Commands,
    relief: Res<MapRelief>,
    pending: Query<Entity, (With<MapView>, Without<MapOverlay>)>,
) {
    if (relief.is_render_ready() || relief.failed())
        && let Ok(root) = pending.single()
    {
        commands
            .entity(root)
            .insert((MapOverlay, Visibility::Inherited));
        info!(target: "demo::ui", ?root, fallback = relief.failed(),
            reason = "map_content_ready", "Map overlay presented");
    }
}

fn close_map_on_exit(mut commands: Commands, roots: Query<Entity, With<MapView>>) {
    for root in &roots {
        commands.entity(root).despawn();
        info!(target: "demo::ui", ?root, before = true, after = false,
            reason = "exit_running", "Map visibility changed");
    }
}

/// 检查器接管或失焦会结束拖动，已提交的缩放继续由独立系统完成。
fn update_map_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    scroll: Res<AccumulatedMouseScroll>,
    scroll_ratio: Res<MouseScrollPixelsPerLine>,
    overview: Res<MapOverview>,
    windows: Query<&Window, With<PrimaryWindow>>,
    controllers: Query<(&ControlsCharacter, &ContextActivity<GameplayContext>)>,
    characters: Query<&Transform, With<Character>>,
    canvases: Query<(&ComputedNode, &UiGlobalTransform), With<MapCanvas>>,
    mut views: Query<(Entity, &mut MapView, &mut MapDrag), With<MapOverlay>>,
) {
    let Ok((root, mut view, mut drag)) = views.single_mut() else {
        return;
    };
    let Some((target, _)) = controllers
        .single()
        .ok()
        .filter(|(_, activity)| ***activity)
    else {
        drag.active = None;
        return;
    };
    if keys.just_pressed(KeyCode::KeyR)
        && let Ok(pose) = characters.get(target.character)
        && let Some((point, _)) = overview.player_xz(pose.translation)
    {
        view.center = point;
        view.zoom_anchor = Vec2::ZERO;
    }

    let cursor = windows
        .single()
        .ok()
        .filter(|window| window.focused)
        .and_then(Window::physical_cursor_position);
    let (Some(cursor), Ok((canvas, transform))) = (cursor, canvases.single()) else {
        drag.active = None;
        return;
    };
    let size = canvas.size();
    if size.min_element() <= 0.0 {
        return;
    }
    let inside = canvas.contains_point(*transform, cursor);
    if let Some((button, previous)) = drag.active {
        if mouse.pressed(button) || mouse.just_released(button) {
            let delta = (cursor - previous) / size;
            if delta != Vec2::ZERO {
                match button {
                    MouseButton::Left => {
                        let shift = view.ground_offset(delta);
                        view.center -= shift;
                    }
                    MouseButton::Right if view.tilt >= ORBIT_MIN_TILT_RAD => {
                        view.yaw = (view.yaw - delta.x * TAU).rem_euclid(TAU);
                    }
                    _ => (),
                }
            }
        }
        drag.active = mouse.pressed(button).then_some((button, cursor));
    }
    if drag.active.is_none() && inside {
        if mouse.just_pressed(MouseButton::Left) && mouse.pressed(MouseButton::Left) {
            drag.active = Some((MouseButton::Left, cursor));
        } else if view.tilt >= ORBIT_MIN_TILT_RAD
            && mouse.just_pressed(MouseButton::Right)
            && mouse.pressed(MouseButton::Right)
        {
            drag.active = Some((MouseButton::Right, cursor));
        }
    }

    let lines = scroll.to_lines(&scroll_ratio).delta.y;
    if inside
        && lines.is_finite()
        && lines != 0.0
        && let Some(inverse) = transform.try_inverse()
    {
        let target_span = (view.target_span / ZOOM_FACTOR_PER_LINE.powf(lines))
            .clamp(MIN_SPAN_M, overview.width_m() * MAX_DISTRICT_SPAN_FACTOR);
        if target_span != view.target_span {
            debug!(target: "demo::ui", ?root, before = view.target_span, after = target_span,
                reason = "wheel_zoom", "Map zoom target changed");
            view.target_span = target_span;
            view.zoom_anchor = inverse.transform_point2(cursor) / size;
        }
    }
}

/// 以实际展示的缩放量计算倾角，每一步都使用同一个光标下的参考地面点。
fn advance_map_view(
    overview: Res<MapOverview>,
    relief: Res<MapRelief>,
    time: Res<Time<Real>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut views: Query<&mut MapView, With<MapOverlay>>,
) {
    let (Ok(mut view), Ok(window)) = (views.single_mut(), windows.single()) else {
        return;
    };
    let aspect = window_aspect(window);
    if view.aspect != aspect {
        view.aspect = aspect;
    }

    let elapsed = time.delta_secs();
    let blend = 1.0 - (-ZOOM_RESPONSE_PER_SECOND * elapsed).exp();
    let mut span = view.span;
    if span != view.target_span {
        span *= (view.target_span / span).powf(blend);
        if (span - view.target_span).abs() <= view.target_span * ZOOM_SETTLE_FRACTION {
            span = view.target_span;
        }
    }

    let target_tilt = if relief.is_render_ready() {
        tilt_for_span(span)
    } else {
        0.0
    };
    let mut tilt = view.tilt + (target_tilt - view.tilt) * blend;
    if (tilt - target_tilt).abs() <= TILT_SETTLE_RAD {
        tilt = target_tilt;
    }
    if view.span != span || view.tilt != tilt {
        let anchor = view.zoom_anchor;
        let before = view.ground_offset(anchor);
        view.span = span;
        view.tilt = tilt;
        let shift = before - view.ground_offset(anchor);
        view.center += shift;
    }

    let half = Vec2::splat(overview.width_m() * 0.5);
    let center = view
        .center
        .clamp(overview.center() - half, overview.center() + half);
    if view.center != center {
        view.center = center;
    }
}

/// 等比例缩放步进使用对数视域，平滑过渡的两端保持固定倾角。
fn tilt_for_span(span: f32) -> f32 {
    let progress = ((TILT_START_SPAN_M / span).ln() / (TILT_START_SPAN_M / TILT_FULL_SPAN_M).ln())
        .clamp(0.0, 1.0);
    MAX_TILT_RAD * progress * progress * (3.0 - 2.0 * progress)
}

fn window_aspect(window: &Window) -> f32 {
    window.width().max(1.0) / window.height().max(1.0)
}

/// 正常打开时直接使用完整渲染图，几何失败时用可缩放的俯视图。
fn sync_map_display(
    overview: Res<MapOverview>,
    relief: Res<MapRelief>,
    views: Query<&MapView, With<MapOverlay>>,
    mut flat: Query<(&mut Node, &mut Visibility), With<FlatMapImage>>,
    mut rendered: Query<
        (&mut ImageNode, &mut Visibility),
        (With<ReliefMapImage>, Without<FlatMapImage>),
    >,
    mut statuses: Query<
        &mut Visibility,
        (
            With<MapReliefStatus>,
            Without<FlatMapImage>,
            Without<ReliefMapImage>,
        ),
    >,
) {
    let Ok(view) = views.single() else {
        return;
    };
    let relief_image = relief.image().filter(|_| relief.is_render_ready());
    if let Ok((mut flat, mut visibility)) = flat.single_mut() {
        visibility.set_if_neq(map_visibility(relief_image.is_none()));
        if relief_image.is_none() {
            let canvas_span = view.canvas_span();
            let size = Vec2::splat(overview.width_m()) / canvas_span;
            let left_top =
                (Vec2::ONE - size) * 0.5 + (overview.center() - view.center) / canvas_span;
            let rect = (
                percent(left_top.x * 100.0),
                percent(left_top.y * 100.0),
                percent(size.x * 100.0),
                percent(size.y * 100.0),
            );
            if (flat.left, flat.top, flat.width, flat.height) != rect {
                (flat.left, flat.top, flat.width, flat.height) = rect;
            }
        }
    }
    if let Ok((mut rendered, mut visibility)) = rendered.single_mut() {
        visibility.set_if_neq(map_visibility(relief_image.is_some()));
        if let Some(image) = relief_image {
            if rendered.image != *image {
                rendered.image = image.clone();
            }
        }
    }
    if let Ok(mut visibility) = statuses.single_mut() {
        visibility.set_if_neq(map_visibility(relief.failed()));
    }
}

fn sync_player_marker(
    overview: Res<MapOverview>,
    views: Query<&MapView, With<MapOverlay>>,
    controllers: Query<&ControlsCharacter, With<GameplayContext>>,
    characters: Query<&Transform, With<Character>>,
    mut markers: Query<(&mut Node, &mut Visibility), With<MapPlayerMarker>>,
    mut labels: Query<&mut Text, With<MapPlayerLabel>>,
) {
    let (Ok(view), Ok((mut marker, mut visibility)), Ok(mut label)) =
        (views.single(), markers.single_mut(), labels.single_mut())
    else {
        return;
    };
    let pose = controllers
        .single()
        .ok()
        .and_then(|target| characters.get(target.character).ok());
    let status = if let Some((point, outside)) =
        pose.and_then(|pose| overview.player_xz(pose.translation))
    {
        let position = project_marker(view, point);
        let in_canvas = position.cmpge(Vec2::ZERO).all() && position.cmple(Vec2::ONE).all();
        if in_canvas {
            let offset = (percent(100.0 * position.x), percent(100.0 * position.y));
            if (marker.left, marker.top) != offset {
                (marker.left, marker.top) = offset;
            }
        }
        visibility.set_if_neq(map_visibility(in_canvas));
        if outside {
            "You (outside district)"
        } else if !in_canvas {
            "You (off screen)"
        } else {
            "You"
        }
    } else {
        visibility.set_if_neq(Visibility::Hidden);
        "Player unavailable"
    };
    if label.as_str() != status {
        label.0 = status.to_owned();
    }
}

fn project_marker(view: &MapView, point: Vec2) -> Vec2 {
    // 标记与道路共用平面坐标，即使人物在斜坡上或处于飞行状态。
    let horizontal = point - view.center;
    let local = view.camera_rotation().inverse() * Vec3::new(horizontal.x, 0.0, horizontal.y);
    Vec2::splat(0.5) + Vec2::new(local.x, -local.y) / view.canvas_span()
}

fn sync_map_chrome(
    views: Query<Ref<MapView>>,
    windows: Query<Ref<Window>, With<PrimaryWindow>>,
    mut scales: Query<&mut Node, (With<MapScaleBar>, Without<MapOrbitHint>)>,
    mut scale_labels: Query<&mut Text, With<MapScaleLabel>>,
    mut arrows: Query<&mut UiTransform, With<MapNorthArrow>>,
    mut hints: Query<(&mut Node, &mut Visibility), With<MapOrbitHint>>,
) {
    let (Ok(view), Ok(window)) = (views.single(), windows.single()) else {
        return;
    };
    if !view.is_changed() && !window.is_changed() {
        return;
    }
    let meters_per_pixel = view.span / window.height().max(1.0);
    let distance = scale_distance(SCALE_TARGET_PX * meters_per_pixel);
    if let Ok(mut bar) = scales.single_mut() {
        let width = px(distance / meters_per_pixel);
        if bar.width != width {
            bar.width = width;
        }
    }
    if let Ok(mut text) = scale_labels.single_mut() {
        let distance = if distance >= 1000.0 {
            format!("{} km", distance / 1000.0)
        } else {
            format!("{distance:.0} m")
        };
        if text.as_str() != distance {
            text.0 = distance;
        }
    }

    if let Ok(mut arrow) = arrows.single_mut() {
        let north = view.camera_rotation().inverse() * Vec3::NEG_Z;
        arrow.set_if_neq(UiTransform::from_rotation(Rot2::radians(
            north.x.atan2(north.y),
        )));
    }
    if let Ok((mut hint, mut visibility)) = hints.single_mut() {
        let can_orbit = view.tilt >= ORBIT_MIN_TILT_RAD;
        let display = if can_orbit {
            Display::Flex
        } else {
            Display::None
        };
        if hint.display != display {
            hint.display = display;
        }
        visibility.set_if_neq(map_visibility(can_orbit));
    }
}

/// 在目标长度内使用最接近的 1、2 或 5 档米数。
fn scale_distance(desired: f32) -> f32 {
    let order = 10.0_f32.powf(desired.log10().floor());
    if desired >= 5.0 * order {
        5.0 * order
    } else if desired >= 2.0 * order {
        2.0 * order
    } else {
        order
    }
}

fn map_visibility(visible: bool) -> Visibility {
    if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}
