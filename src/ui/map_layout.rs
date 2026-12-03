//! 街区地图的全屏画布与浮层控件。几何、输入与显示状态由地图系统更新。

use std::f32::consts::FRAC_PI_4;

use bevy::{asset::HandleTemplate, picking::Pickable, prelude::*, text::FontSourceTemplate};

use crate::scene_assembly::{MapArea, MapOverview};

use super::{
    map::{MapDrag, MapPlayerMarker, MapView},
    theme::UiTheme,
    widgets::label,
};

const FRAME_INSET_VW: f32 = 2.0;
const FRAME_INSET_VH: f32 = 3.0;
const CARD_RADIUS_PX: f32 = 11.0;
const MAP_CARD: Color = Color::srgba(0.045, 0.085, 0.145, 0.86);
const MAP_CARD_EDGE: Color = Color::srgba(0.86, 0.95, 1.0, 0.25);
const MAP_TEXT: Color = Color::srgb_u8(238, 247, 251);
const MAP_SECONDARY: Color = Color::srgb_u8(188, 207, 218);
const MAP_ACCENT: Color = Color::srgb_u8(141, 234, 218);
const MARKER_OUTLINE: Color = Color::srgb_u8(13, 40, 50);

#[derive(Component, Clone, Default)]
pub(super) struct MapCanvas;

#[derive(Component, Clone, Default)]
pub(super) struct FlatMapImage;

#[derive(Component, Clone, Default)]
pub(super) struct ReliefMapImage;

#[derive(Component, Clone, Default)]
pub(super) struct MapReliefStatus;

#[derive(Component, Clone, Default)]
pub(super) struct MapPlayerLabel;

#[derive(Component, Clone, Default)]
pub(super) struct MapScaleBar;

#[derive(Component, Clone, Default)]
pub(super) struct MapScaleLabel;

#[derive(Component, Clone, Default)]
pub(super) struct MapNorthArrow;

#[derive(Component, Clone, Default)]
pub(super) struct MapOrbitHint;

/// 画布和地图浮层共享整个视口，控制栏的尺寸不影响地图坐标。
pub(super) fn map_scene(
    theme: &UiTheme,
    overview: &MapOverview,
    attribution_font: Handle<Font>,
    initial: MapView,
) -> impl Scene + use<> {
    let image = HandleTemplate::Handle(overview.image.clone());
    let show_areas = overview.relief.terrain_texture.is_some();
    bsn! {
        Name("Map overlay")
        initial
        MapDrag
        Transform::IDENTITY
        Visibility::Hidden
        Pickable::IGNORE
        Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100) }
        Children [
            Name("Map canvas")
            MapCanvas
            Node {
                position_type: PositionType::Absolute, width: percent(100), height: percent(100),
                overflow: Overflow::clip(), justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
            }
            BackgroundColor({MapOverview::background_color()})
            Children [
                Name("Map building footprint")
                FlatMapImage
                Node { position_type: PositionType::Absolute, width: vh(100), height: percent(100) }
                ImageNode { image }
                --
                Name("Map terrain and buildings")
                ReliefMapImage
                Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100) }
                ImageNode
                Visibility::Hidden
                --
                Name("Map player marker")
                MapPlayerMarker
                Node {
                    position_type: PositionType::Absolute, width: px(20), height: px(20),
                    border: px(3), border_radius: BorderRadius::all(percent(50)),
                }
                UiTransform::from_translation(Val2::percent(-50, -50))
                BackgroundColor(MAP_ACCENT)
                BorderColor::all(MARKER_OUTLINE)
                Outline { width: px(1), offset: px(1), color: MAP_TEXT }
                Visibility::Hidden
            ]
            --
            @map_header(theme, show_areas)
            --
            @map_footer(theme, attribution_font)
        ]
    }
}

fn map_header(theme: &UiTheme, show_areas: bool) -> impl Scene + use<> {
    bsn! {
        Name("Map header")
        Node {
            position_type: PositionType::Absolute,
            left: vw(FRAME_INSET_VW), right: vw(FRAME_INSET_VW), top: vh(FRAME_INSET_VH),
            justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::FlexStart,
        }
        Children [
            Name("Map location and loading status")
            Node { flex_direction: FlexDirection::Column, align_items: AlignItems::FlexStart, row_gap: px(8) }
            Children [
                Name("Map location")
                Node {
                    flex_direction: FlexDirection::Column, row_gap: px(1),
                    padding: UiRect::axes(px(18), px(11)), border: px(1),
                    border_radius: BorderRadius::all(px(CARD_RADIUS_PX)),
                }
                @card_surface()
                Children [
                    @label(theme, "TOKYO, JAPAN", 14.0, MAP_ACCENT)
                    --
                    @label(theme, "Shinjuku", 34.0, MAP_TEXT)
                ]
                --
                @map_area_legend(theme, show_areas)
                --
                @label(theme, "Terrain detail unavailable", 14.0, MAP_TEXT)
                Name("Map geometry status")
                MapReliefStatus
                Visibility::Hidden
                Node {
                    padding: UiRect::axes(px(10), px(6)), border: px(1),
                    border_radius: BorderRadius::all(px(CARD_RADIUS_PX)),
                }
                @card_surface()
            ]
            --
            Name("Map upper controls")
            Node { column_gap: px(8), align_items: AlignItems::Stretch }
            Children [
                Name("Map compass")
                Node {
                    align_items: AlignItems::Center, column_gap: px(7),
                    padding: UiRect::axes(px(10), px(7)), border: px(1),
                    border_radius: BorderRadius::all(px(CARD_RADIUS_PX)),
                }
                @card_surface()
                Children [
                    Name("Map compass ring")
                    Node {
                        width: px(24), height: px(24), border: px(1),
                        border_radius: BorderRadius::all(percent(50)),
                        justify_content: JustifyContent::Center, align_items: AlignItems::Center,
                    }
                    BorderColor::all(MAP_CARD_EDGE)
                    Children [@north_arrow()]
                    --
                    @label(theme, "N", 14.0, MAP_TEXT)
                ]
                --
                Name("Map close hint")
                Node {
                    align_items: AlignItems::Center, padding: UiRect::axes(px(10), px(7)),
                    border: px(1), border_radius: BorderRadius::all(px(CARD_RADIUS_PX)),
                }
                @card_surface()
                Children [@control_hint(theme, "M", "Close")]
            ]
        ]
    }
}

/// 用同一调色表说明地表区域，地图使用纯色回退时隐藏图例。
fn map_area_legend(theme: &UiTheme, show_areas: bool) -> impl Scene + use<> {
    let display = if show_areas {
        Display::Flex
    } else {
        Display::None
    };
    bsn! {
        Name("Map land cover legend")
        Node {
            display, column_gap: px(11), align_items: AlignItems::Center,
            padding: UiRect::axes(px(10), px(7)), border: px(1),
            border_radius: BorderRadius::all(px(CARD_RADIUS_PX)),
        }
        @card_surface()
        Children [
            @map_area_key(theme, MapArea::Park, "Park")
            --
            @map_area_key(theme, MapArea::Woods, "Woods")
            --
            @map_area_key(theme, MapArea::Water, "Water")
        ]
    }
}

fn map_area_key(theme: &UiTheme, area: MapArea, title: &'static str) -> impl Scene + use<> {
    bsn! {
        Name({format!("Map legend: {title}")})
        Node { column_gap: px(5), align_items: AlignItems::Center, flex_shrink: 0.0 }
        Children [
            Name("Map legend swatch")
            Node { width: px(9), height: px(9), border_radius: BorderRadius::all(px(2)) }
            BackgroundColor({area.legend_color()})
            --
            @label(theme, title, 14.0, MAP_TEXT)
        ]
    }
}

fn map_footer(theme: &UiTheme, attribution_font: Handle<Font>) -> impl Scene + use<> {
    bsn! {
        Name("Map footer")
        Node {
            position_type: PositionType::Absolute,
            left: vw(FRAME_INSET_VW), right: vw(FRAME_INSET_VW), bottom: vh(FRAME_INSET_VH),
            justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::FlexEnd,
            column_gap: px(12),
        }
        Children [
            Name("Map player status and scale")
            Node {
                flex_direction: FlexDirection::Column, row_gap: px(9),
                align_items: AlignItems::FlexStart, padding: UiRect::axes(px(12), px(9)),
                min_width: px(120), border: px(1), border_radius: BorderRadius::all(px(CARD_RADIUS_PX)),
            }
            @card_surface()
            Children [
                Name("Map player status row")
                Node { align_items: AlignItems::Center, column_gap: px(6) }
                Children [
                    Name("Map player legend marker")
                    Node { width: px(7), height: px(7), border_radius: BorderRadius::all(percent(50)) }
                    BackgroundColor(MAP_ACCENT)
                    --
                    @label(theme, "You", 14.0, MAP_TEXT)
                    Name("Map player status")
                    MapPlayerLabel
                ]
                --
                Name("Map scale")
                Node { flex_direction: FlexDirection::Column, row_gap: px(5) }
                Children [
                    @label(theme, "", 14.0, MAP_SECONDARY)
                    Name("Map scale label")
                    MapScaleLabel
                    --
                    Name("Map scale bar")
                    MapScaleBar
                    Node {
                        height: px(5), width: px(64),
                        border: UiRect { top: px(1), left: px(1), right: px(1), ..UiRect::ZERO },
                    }
                    BorderColor::all(MAP_SECONDARY)
                ]
            ]
            --
            Name("Map controls")
            Node {
                flex_wrap: FlexWrap::Wrap, align_items: AlignItems::Center,
                justify_content: JustifyContent::Center, column_gap: px(14), row_gap: px(7),
                padding: UiRect::axes(px(12), px(8)), border: px(1),
                border_radius: BorderRadius::all(px(CARD_RADIUS_PX)),
            }
            @card_surface()
            Children [
                @control_hint(theme, "LMB", "Pan")
                --
                @control_hint(theme, "Wheel", "Zoom")
                --
                Name("Map orbit hint")
                MapOrbitHint
                Node { display: Display::None }
                Visibility::Hidden
                Children [@control_hint(theme, "RMB", "Rotate")]
                --
                @control_hint(theme, "R", "Center")
            ]
            --
            Name("Map data attribution")
            Text::new("PLATEAU | 国土地理院")
            TextFont {
                font: {FontSourceTemplate::Handle(attribution_font.into())}, font_size: px(13),
            }
            TextColor(MAP_SECONDARY)
            Node {
                padding: UiRect::axes(px(10), px(6)), border: px(1),
                border_radius: BorderRadius::all(px(CARD_RADIUS_PX)), flex_shrink: 0.0,
            }
            @card_surface()
        ]
    }
}

/// 地图卡片保留地图底色透过，阴影让边缘在高对比建筑上也可分辨。
fn card_surface() -> impl Scene {
    bsn! {
        BackgroundColor(MAP_CARD)
        BorderColor::all(MAP_CARD_EDGE)
        BoxShadow(vec![ShadowStyle {
            color: Color::srgba(0.025, 0.055, 0.09, 0.27),
            x_offset: px(0), y_offset: px(5), spread_radius: px(0), blur_radius: px(14),
        }])
    }
}

fn control_hint(theme: &UiTheme, key: &'static str, action: &'static str) -> impl Scene + use<> {
    bsn! {
        Name({format!("Map {action} control hint")})
        Node { align_items: AlignItems::Center, column_gap: px(7), flex_shrink: 0.0 }
        Children [
            Name({format!("Map keycap: {key}")})
            Node {
                min_width: px(25), min_height: px(24), padding: UiRect::axes(px(6), px(3)),
                justify_content: JustifyContent::Center, align_items: AlignItems::Center,
                border: px(1), border_radius: BorderRadius::all(px(5)),
            }
            BackgroundColor(Color::srgba(0.73, 0.91, 0.93, 0.09))
            BorderColor::all(MAP_CARD_EDGE)
            Children [@label(theme, key, 14.0, MAP_ACCENT)]
            --
            @label(theme, action, 14.0, MAP_TEXT)
        ]
    }
}

/// 旋转的是居中的箭头几何，标记不受字体基线和字形支持影响。
fn north_arrow() -> impl Scene {
    bsn! {
        Name("Map north arrow")
        MapNorthArrow
        Node { width: px(14), height: px(14) }
        Children [
            Name("Map compass shaft")
            Node { position_type: PositionType::Absolute, left: px(6), top: px(3), width: px(2), height: px(10) }
            BackgroundColor(MAP_ACCENT)
            --
            Name("Map compass tip")
            Node {
                position_type: PositionType::Absolute, left: px(3), top: px(3), width: px(8), height: px(8),
                border: UiRect { left: px(2), top: px(2), ..UiRect::ZERO },
            }
            BorderColor::all(MAP_ACCENT)
            UiTransform::from_rotation(Rot2::radians(FRAC_PI_4))
        ]
    }
}
