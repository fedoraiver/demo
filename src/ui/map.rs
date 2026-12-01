//! M 键切换街区地图。地图接管鼠标，随角色的渲染位置更新标记。

use bevy::{
    asset::HandleTemplate, input::InputSystems, picking::Pickable, prelude::*,
    text::FontSourceTemplate, window::PrimaryWindow,
};
use bevy_enhanced_input::prelude::ContextActivity;

use crate::{
    character::Character,
    first_person::{ControlsCharacter, GameplayContext, MouseCaptureSystems},
    game_flow::AppState,
    scene_assembly::MapOverview,
};

use super::{
    theme::{CREAM, GOLD, INK, UiTheme},
    widgets::{heading, keycap, label},
};

const SCALE_BAR_LENGTH_M: f32 = 1_000.0;
const ATTRIBUTION_FONT: &str = "ui/fonts/map-attribution.ttf";
const MAP_VIEWPORT_FRACTION: f32 = 0.72;
const MAP_MAX_SIZE_PX: f32 = 720.0;
const MAP_PANEL: Color = Color::srgb_u8(26, 38, 48);
const MAP_BORDER: Color = Color::srgb_u8(88, 105, 111);
const PLAYER_LABEL: &str = "You";

/// 地图打开时存在的界面根节点。
#[derive(Component, Clone, Default)]
#[cfg_attr(feature = "acceptance-test", derive(Reflect), reflect(Component))]
pub(crate) struct MapOverlay;

/// 画在北向地图上的本地玩家位置。
#[derive(Component, Clone, Default)]
#[cfg_attr(feature = "acceptance-test", derive(Reflect), reflect(Component))]
pub(super) struct MapPlayerMarker;

#[derive(Component, Clone, Default)]
struct MapCanvas;

#[derive(Component, Clone, Default)]
struct MapPlayerLabel;

pub(super) fn register(app: &mut App) {
    #[cfg(feature = "acceptance-test")]
    app.register_type::<MapOverlay>()
        .register_type::<MapPlayerMarker>();

    app.add_systems(
        PreUpdate,
        toggle_map
            .after(InputSystems)
            // 显隐命令先提交，鼠标捕获与本帧的地图状态一致。
            .before(MouseCaptureSystems)
            .run_if(resource_exists::<MapOverview>)
            .run_if(in_state(AppState::Running)),
    )
    .add_systems(
        Update,
        (sync_map_size, sync_player_marker)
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
    assets: Res<AssetServer>,
    windows: Query<&Window, With<PrimaryWindow>>,
    controllers: Query<(&ControlsCharacter, &ContextActivity<GameplayContext>)>,
    roots: Query<Entity, With<MapOverlay>>,
) {
    if !keys.just_pressed(KeyCode::KeyM)
        || keys.any_just_pressed([KeyCode::Escape, KeyCode::F3])
        || !windows.single().is_ok_and(|window| window.focused)
    {
        return;
    }
    let controller = controllers.single().ok();
    let open = roots.is_empty();
    if open {
        // 从玩法进入地图。失焦曾停用玩法时仍可用 M 关闭已打开的地图。
        if !controller.is_some_and(|(_, activity)| **activity) {
            return;
        }
        commands.spawn_scene(map_scene(&theme, &overview, assets.load(ATTRIBUTION_FONT)));
    } else {
        for root in &roots {
            commands.entity(root).despawn();
        }
    }
    let character = controller.map(|(target, _)| target.character);
    info!(target: "demo::ui", ?character, before = !open, after = open,
        reason = "map_binding", "Map visibility changed");
}

fn close_map_on_exit(mut commands: Commands, roots: Query<Entity, With<MapOverlay>>) {
    for root in &roots {
        commands.entity(root).despawn();
        info!(target: "demo::ui", ?root, before = true, after = false,
            reason = "exit_running", "Map visibility changed");
    }
}

fn sync_map_size(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut canvases: Query<&mut Node, With<MapCanvas>>,
) {
    let (Ok(window), Ok(mut canvas)) = (windows.single(), canvases.single_mut()) else {
        return;
    };
    // 提前限制方形视口的边长，使父面板测量和画布实际尺寸一致。
    let size =
        px((window.width().min(window.height()) * MAP_VIEWPORT_FRACTION).min(MAP_MAX_SIZE_PX));
    if canvas.width != size || canvas.height != size {
        (canvas.width, canvas.height) = (size, size);
    }
}

fn sync_player_marker(
    overview: Res<MapOverview>,
    controllers: Query<&ControlsCharacter, With<GameplayContext>>,
    characters: Query<&Transform, With<Character>>,
    mut markers: Query<(&mut Node, &mut Visibility), With<MapPlayerMarker>>,
    mut labels: Query<&mut Text, With<MapPlayerLabel>>,
) {
    let Ok((mut marker, mut visibility)) = markers.single_mut() else {
        return;
    };
    let Ok(mut label) = labels.single_mut() else {
        return;
    };
    let position = controllers
        .single()
        .ok()
        .and_then(|target| characters.get(target.character).ok())
        .and_then(|pose| overview.project_player(pose.translation));
    let status = if let Some((position, outside)) = position {
        // 幽灵可以飞出街区，保留边缘方向并显示出界状态。
        let offset = (percent(100.0 * position.x), percent(100.0 * position.y));
        if (marker.left, marker.top) != offset {
            (marker.left, marker.top) = offset;
        }
        visibility.set_if_neq(Visibility::Inherited);
        if outside {
            "You (outside map)"
        } else {
            PLAYER_LABEL
        }
    } else {
        visibility.set_if_neq(Visibility::Hidden);
        "Player unavailable"
    };
    if label.as_str() != status {
        label.0 = status.to_owned();
    }
}

fn map_scene(
    theme: &UiTheme,
    overview: &MapOverview,
    attribution_font: Handle<Font>,
) -> impl Scene + use<> {
    let image = HandleTemplate::Handle(overview.image.clone());
    let scale_percent = 100.0 * SCALE_BAR_LENGTH_M / overview.width_m();
    let building_color = MapOverview::building_color();
    bsn! {
        Name("Map overlay")
        MapOverlay
        Pickable::IGNORE
        Node {
            position_type: PositionType::Absolute,
            width: percent(100), height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
        }
        BackgroundColor(Color::srgba(0.03, 0.07, 0.10, 0.52))
        Children [
            Name("Shinjuku map panel")
            Node {
                flex_direction: FlexDirection::Column,
                padding: px(14), row_gap: px(10), border: px(1),
                border_radius: BorderRadius::all(px(8)),
            }
            BackgroundColor(MAP_PANEL)
            BorderColor::all(MAP_BORDER)
            Children [
                Name("Map header")
                Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center }
                Children [
                    @heading(theme, "SHINJUKU MAP", 22.0, CREAM)
                    --
                    Name("Map close shortcut")
                    Node { align_items: AlignItems::Center, column_gap: px(8) }
                    Children [
                        @keycap(theme, "M", true)
                        --
                        @label(theme, "Close", 15.0, CREAM)
                    ]
                ]
                --
                Name("Shinjuku map image")
                MapCanvas
                ImageNode { image }
                Children [
                    @label(theme, "North", 15.0, CREAM)
                    Name("Map north indicator")
                    Node {
                        position_type: PositionType::Absolute,
                        right: px(10), top: px(10), padding: UiRect::axes(px(7), px(4)),
                        border_radius: BorderRadius::all(px(4)),
                    }
                    BackgroundColor(MAP_PANEL)
                    --
                    Name("Map scale")
                    Node {
                        position_type: PositionType::Absolute, left: px(10), bottom: px(10),
                        width: percent(scale_percent), flex_direction: FlexDirection::Column,
                    }
                    BackgroundColor(MAP_PANEL)
                    Children [
                        @label(theme, "1 km", 14.0, CREAM)
                        Node { align_self: AlignSelf::Center }
                        --
                        Name("Map scale bar")
                        Node { width: percent(100), height: px(3) }
                        BackgroundColor(CREAM)
                    ]
                    --
                    Name("Map player marker")
                    MapPlayerMarker
                    Node {
                        position_type: PositionType::Absolute, width: px(13), height: px(13),
                        border: px(2), border_radius: BorderRadius::all(percent(50)),
                    }
                    UiTransform::from_translation(Val2::percent(-50, -50))
                    BackgroundColor(GOLD)
                    BorderColor::all(INK)
                ]
                --
                Name("Map legend")
                Node { column_gap: px(8), align_items: AlignItems::Center }
                Children [
                    @legend_swatch(building_color, px(2))
                    --
                    @label(theme, "Buildings", 15.0, CREAM)
                    Node { margin: UiRect::right(px(10)) }
                    --
                    @legend_swatch(GOLD, percent(50))
                    --
                    @label(theme, PLAYER_LABEL, 15.0, CREAM)
                    MapPlayerLabel
                    --
                    Name("Map data attribution")
                    Text::new("PLATEAU | 国土地理院")
                    TextFont {
                        font: {FontSourceTemplate::Handle(attribution_font.into())},
                        font_size: px(12),
                    }
                    TextColor(CREAM)
                    Node { margin: UiRect::left(Val::Auto) }
                ]
            ]
        ]
    }
}

fn legend_swatch(color: Color, radius: Val) -> impl Scene + use<> {
    bsn! {
        Name("Map legend swatch")
        Node { width: px(9), height: px(9), border_radius: BorderRadius::all(radius) }
        BackgroundColor(color)
    }
}
