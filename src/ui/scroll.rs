//! 设置面板的滚动条、指针滚动与键盘焦点滚入；固定区域不参与滚动。

use super::{theme::*, *};
use bevy::{
    camera::visibility::VisibilitySystems,
    ecs::{
        lifecycle::HookContext, observer::IntoEntityObserver, query::QueryData,
        relationship::Relationship, template::template, world::DeferredWorld,
    },
    input::mouse::MouseScrollUnit,
    picking::{Pickable, hover::Hovered},
    prelude::*,
    scene::{EmptySceneEffect, SceneFunction},
    ui_widgets::{ControlOrientation, Scrollbar, ScrollbarDragState, ScrollbarThumb},
};

// 滚动条尺寸为逻辑像素；缩放后的最小预算保证窄窗口仍可命中和拖动。
const SCROLLBAR_GUTTER_PX: f32 = 24.0;
const SCROLLBAR_MIN_GUTTER_PX: f32 = 20.0;
const SCROLLBAR_THUMB_LENGTH_PX: f32 = 28.0;
const SCROLLBAR_MIN_THUMB_LENGTH_PX: f32 = 22.0;
const SCROLLBAR_RIGHT_INSET_PX: f32 = 7.0;
const SCROLLBAR_MIN_RIGHT_INSET_PX: f32 = 5.0;
const SCROLLBAR_WIDTH_PX: f32 = 10.0;
const SCROLLBAR_MIN_WIDTH_PX: f32 = 10.0;
const WHEEL_LINE_SCROLL_PX: f32 = 32.0;

/// 可滚动区域的标记；用于键盘导航时把当前按钮滚入视野。
#[derive(Component, Default, Clone)]
pub(super) struct MenuScroll;

/// 轨道和滚动区域为同一 BSN 容器的子实体，绑定系统只为设置控件建立原生 target。
#[derive(Component, Clone, Default)]
pub(super) struct SettingsScrollbar {
    min_thumb_length: f32,
}

/// 轨道控制的滚动区域；原生 Scrollbar 的 target 仅作为此关系的接口适配。
#[derive(Component)]
#[relationship(relationship_target = ScrolledBy)]
#[component(on_insert = insert_native_scrollbar, on_discard = clear_native_scrollbar)]
pub(super) struct Scrolls {
    pub target: Entity,
}

/// Bevy 维护的区域反向索引，轨道与区域保留各自的页面生命周期。
#[derive(Component)]
#[relationship_target(relationship = Scrolls)]
pub(super) struct ScrolledBy {
    scrollbars: Vec<Entity>,
}

fn insert_native_scrollbar(mut world: DeferredWorld, context: HookContext) {
    let target = world.get::<Scrolls>(context.entity).unwrap().get();
    let Some(style) = world.get::<SettingsScrollbar>(context.entity) else {
        return;
    };
    let scrollbar = Scrollbar::new(target, ControlOrientation::Vertical, style.min_thumb_length);
    world
        .commands()
        .entity(context.entity)
        .try_insert(scrollbar);
}

/// 改绑或解绑先结束旧拖动，目标销毁也沿关系钩子进入同一清理。
fn clear_native_scrollbar(mut world: DeferredWorld, context: HookContext) {
    if let Some(mut visibility) = world.get_mut::<Visibility>(context.entity) {
        *visibility = Visibility::Hidden;
    }
    if let Some(mut pickable) = world.get_mut::<Pickable>(context.entity) {
        *pickable = Pickable::IGNORE;
    }
    let children = world
        .get::<Children>(context.entity)
        .map(|children| children.to_vec())
        .unwrap_or_default();
    for child in children {
        if let Some(mut drag) = world.get_mut::<ScrollbarDragState>(child) {
            drag.dragging = false;
        }
        if let Some(mut pickable) = world.get_mut::<Pickable>(child) {
            *pickable = Pickable::IGNORE;
        }
    }
    world
        .commands()
        .entity(context.entity)
        .try_remove::<Scrollbar>();
}

/// 滑块无按钮动作或导航序号，拖拽生命周期由 Bevy 原生 ScrollbarPlugin 管理。
#[derive(Component, Clone, Default)]
struct SettingsScrollbarThumb;

pub(super) fn register(app: &mut App) {
    app.init_resource::<MenuInputSource>()
        // BSN 子树先生成并应用延迟命令，之后再用真实 sibling 实体绑定原生滚动条。
        .add_systems(
            Update,
            bind_settings_scrollbars
                .after(UiSystems::Build)
                .before(UiSystems::Style),
        )
        .add_systems(
            PostUpdate,
            // 原生滑块在 Layout 内已根据本帧几何定位；源偏移按相同范围夹取不会改变其结果。
            // 显隐先于可见性传播，同帧裁切和下一帧命中均能得到一致状态。
            sync_settings_scrollbars
                .after(bevy::ui::UiSystems::Layout)
                .before(VisibilitySystems::VisibilityPropagate),
        );
}

/// 随 BSN 创建具名实体 Observer，保持原生 `on` 的注册时机及目标销毁后的清理。
fn named_observer<M: 'static>(
    name: &'static str,
    observer: impl IntoEntityObserver<M> + Clone + Sync,
) -> impl Scene {
    SceneFunction(move |_, scene| {
        scene.push_template(template(move |context| {
            let target = context.entity.id();
            context.entity.world_scope(|world| {
                world.spawn((
                    Name::new(name),
                    observer.clone().into_observer_for_entity(target),
                ));
            });
            Ok(EmptySceneEffect)
        }));
    })
}

/// 纸色面板内的内容与轨道共用剩余高度，外层负责固定分类和操作行。
/// 保留窄 gutter，显隐不改变正文宽度或触发溢出振荡；内边距由纸色面板提供。
pub(super) fn settings_scroll_frame<Content: Scene>(
    theme: &UiTheme,
    content: Content,
) -> impl Scene + use<Content> {
    bsn! {
        Name("Settings scroll frame")
        Node {
            width: percent(100),
            min_width: px(0),
            min_height: px(0),
            flex_grow: 1.0,
            flex_basis: px(0),
            padding: UiRect::right(px(theme.size(SCROLLBAR_GUTTER_PX).max(SCROLLBAR_MIN_GUTTER_PX))),
        }
        Children [
            @scroll_area(theme)
            Node {
                padding: UiRect::ZERO,
            }
            Children [
                @{content}
            ]
            --
            @settings_scrollbar(theme)
        ]
    }
}

fn settings_scrollbar(theme: &UiTheme) -> impl Scene + use<> {
    let min_thumb_length = theme
        .size(SCROLLBAR_THUMB_LENGTH_PX)
        .max(SCROLLBAR_MIN_THUMB_LENGTH_PX);
    bsn! {
        Name("Settings scrollbar track")
        SettingsScrollbar { min_thumb_length }
        Node {
            position_type: PositionType::Absolute,
            right: px(theme.size(SCROLLBAR_RIGHT_INSET_PX).max(SCROLLBAR_MIN_RIGHT_INSET_PX)),
            top: px(0),
            bottom: px(0),
            width: px(theme.size(SCROLLBAR_WIDTH_PX).max(SCROLLBAR_MIN_WIDTH_PX)),
            border_radius: BorderRadius::MAX,
        }
        BackgroundColor(Color::srgba(0.06, 0.10, 0.15, 0.45))
        Visibility::Hidden
        Pickable::IGNORE
        // Enhanced Input 负责菜单语义，控件的命中坐标、拖拽和轨道分页复用 Bevy 指针事件。
        @named_observer("Settings scrollbar track press observer", scrollbar_pointer_source)
        @named_observer("Settings scrollbar wheel observer", scroll_over_settings_scrollbar)
        Children [
            Name("Settings scrollbar thumb")
            SettingsScrollbarThumb
            ScrollbarThumb {
                border_radius: BorderRadius::MAX,
                border: UiRect::all(px(1)),
            }
            // 原生滑块不带 Node，避免 UI layout 与 ScrollbarPlugin 两次写入几何。
            Hovered::default()
            Pickable::IGNORE
            BackgroundColor(CREAM)
            BorderColor::all(INK)
            @named_observer("Settings scrollbar thumb press observer", scrollbar_pointer_source)
        ]
    }
}

fn bind_settings_scrollbars(
    mut commands: Commands,
    tracks: Query<(Entity, &ChildOf), (Added<SettingsScrollbar>, Without<Scrolls>)>,
    children: Query<&Children>,
    areas: Query<(), With<MenuScroll>>,
) {
    for (entity, parent) in &tracks {
        let Ok(siblings) = children.get(parent.parent()) else {
            continue;
        };
        let Some(target) = siblings.iter().find(|sibling| areas.contains(*sibling)) else {
            continue;
        };
        commands.entity(entity).insert(Scrolls { target });
    }
}

#[derive(QueryData)]
#[query_data(mutable)]
struct ScrollViewport {
    node: &'static ComputedNode,
    position: &'static mut ScrollPosition,
}

#[derive(QueryData)]
#[query_data(mutable)]
struct ScrollbarTrackState {
    scrolls: &'static Scrolls,
    children: &'static Children,
    visibility: &'static mut Visibility,
    pickable: &'static mut Pickable,
}

#[derive(QueryData)]
#[query_data(mutable)]
struct ScrollbarThumbState {
    hovered: &'static Hovered,
    drag: &'static mut ScrollbarDragState,
    background: &'static mut BackgroundColor,
    pickable: &'static mut Pickable,
}

fn sync_settings_scrollbars(
    state: Option<Res<MenuState>>,
    source: Res<MenuInputSource>,
    mut areas: Query<ScrollViewport, With<MenuScroll>>,
    mut tracks: Query<
        ScrollbarTrackState,
        (With<SettingsScrollbar>, Without<SettingsScrollbarThumb>),
    >,
    mut thumbs: Query<
        ScrollbarThumbState,
        (With<SettingsScrollbarThumb>, Without<SettingsScrollbar>),
    >,
) {
    let settings_active = state.is_none_or(|state| state.page == MenuPage::Settings);
    for mut track in &mut tracks {
        let Ok(mut area) = areas.get_mut(track.scrolls.get()) else {
            continue;
        };
        let node = area.node;
        let range = vertical_scroll_range(node);
        let shown = settings_active && node.size().y > 0.0 && range > 0.0;
        let normalized = Vec2::new(
            0.0,
            if settings_active {
                area.position.y.clamp(0.0, range)
            } else {
                0.0
            },
        );
        if area.position.0 != normalized {
            area.position.0 = normalized;
        }
        let next_visibility = if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *track.visibility != next_visibility {
            *track.visibility = next_visibility;
            debug!(
                target: "demo::ui::widgets",
                scroll_area = ?track.scrolls.get(),
                visible = shown,
                content_height = node.content_size().y * node.inverse_scale_factor(),
                viewport_height = (node.size().y - node.scrollbar_size.y) * node.inverse_scale_factor(),
                reason = "layout_overflow",
                "Settings scrollbar visibility changed"
            );
        }
        track.pickable.set_if_neq(if shown {
            Pickable::default()
        } else {
            Pickable::IGNORE
        });
        for child in track.children {
            let Ok(mut thumb) = thumbs.get_mut(*child) else {
                continue;
            };
            if !shown && thumb.drag.dragging {
                thumb.drag.dragging = false;
            }
            thumb.pickable.set_if_neq(if shown {
                Pickable::default()
            } else {
                Pickable::IGNORE
            });
            let highlighted =
                thumb.drag.dragging || (*source == MenuInputSource::Pointer && thumb.hovered.0);
            let color = if highlighted { GOLD } else { CREAM };
            if thumb.background.0 != color {
                thumb.background.0 = color;
            }
        }
    }
}

fn scrollbar_pointer_source(_: On<PointerPress>, mut source: ResMut<MenuInputSource>) {
    *source = MenuInputSource::Pointer;
}

/// 滚轮落在右侧轨道或滑块时仍控制其目标区域，不另行消费底层 MouseWheel。
fn scroll_over_settings_scrollbar(
    event: On<PointerScroll>,
    state: Option<Res<MenuState>>,
    tracks: Query<&Scrolls, With<SettingsScrollbar>>,
    mut areas: Query<ScrollViewport, With<MenuScroll>>,
) {
    if state.is_some_and(|state| state.page != MenuPage::Settings) {
        return;
    }
    let Ok(scrolls) = tracks.get(event.entity) else {
        return;
    };
    let Ok(mut area) = areas.get_mut(scrolls.get()) else {
        return;
    };
    consume_settings_wheel(event, &mut area.position, area.node);
}

/// 根据实际内容和轨道占用计算逻辑纵向滚动范围。
pub(super) fn vertical_scroll_range(node: &ComputedNode) -> f32 {
    (node.content_size().y - (node.size().y - node.scrollbar_size.y)).max(0.0)
        * node.inverse_scale_factor()
}

/// 有效设置滚动区消费滚轮事件，即使已经滚到边界。
fn consume_settings_wheel(
    mut event: On<PointerScroll>,
    position: &mut ScrollPosition,
    node: &ComputedNode,
) {
    let delta = match event.unit {
        MouseScrollUnit::Line => event.y * WHEEL_LINE_SCROLL_PX,
        MouseScrollUnit::Pixel => event.y,
    };
    position.y = (position.y - delta).clamp(0.0, vertical_scroll_range(node));
    event.propagate(false);
}

/// 鼠标滚轮使用 Bevy UI 的指针事件；不另行读取底层滚轮，避免重复滚动。
pub(super) fn scroll_area(theme: &UiTheme) -> impl Scene + use<> {
    bsn! {
        Name("Settings scroll viewport")
        MenuScroll
        Node {
            flex_direction: FlexDirection::Column,
            width: percent(100),
            min_height: px(0),
            flex_grow: 1.0,
            // 在页面根的纵向布局中只占剩余高度，页脚始终留在可视区域。
            flex_basis: px(0),
            overflow: Overflow::scroll_y(),
            row_gap: px(theme.size(18.0)),
            padding: px(theme.size(5.0)),
        }
        ScrollPosition(Vec2::ZERO)
        @named_observer("Settings viewport wheel observer", scroll_menu)
    }
}

fn scroll_menu(
    event: On<PointerScroll>,
    state: Option<Res<MenuState>>,
    mut areas: Query<ScrollViewport, With<MenuScroll>>,
) {
    if state.is_some_and(|state| state.page != MenuPage::Settings) {
        return;
    }
    let Ok(mut area) = areas.get_mut(event.entity) else {
        return;
    };
    consume_settings_wheel(event, &mut area.position, area.node);
}

/// 短窗口中键盘仍能访问所有按钮；新页面先等布局完成，再滚到焦点所在区域。
pub(super) fn scroll_focused_button(
    focus: Res<MenuFocus>,
    buttons: Query<(Entity, &MenuButton, &ComputedNode, &UiGlobalTransform)>,
    parents: Query<&ChildOf>,
    mut scrolls: Query<(&ComputedNode, &UiGlobalTransform, &mut ScrollPosition), With<MenuScroll>>,
    mut previous: Local<Option<Entity>>,
) {
    let Some((entity, _, button_node, button_transform)) = buttons
        .iter()
        .find(|(_, button, _, _)| button.index == focus.index)
    else {
        return;
    };
    if *previous == Some(entity) || button_node.size().y == 0.0 {
        return;
    }
    for ancestor in parents.iter_ancestors(entity) {
        let Ok((node, transform, mut scroll)) = scrolls.get_mut(ancestor) else {
            continue;
        };
        if node.size().y == 0.0 {
            return;
        }
        let top = transform.affine().translation.y - node.size().y / 2.0;
        let bottom = top + node.size().y;
        let button_top = button_transform.affine().translation.y - button_node.size().y / 2.0;
        let button_bottom = button_top + button_node.size().y;
        let delta = if button_top < top {
            button_top - top
        } else if button_bottom > bottom {
            button_bottom - bottom
        } else {
            0.0
        };
        let range = (node.content_size().y - node.size().y).max(0.0) * node.inverse_scale_factor();
        scroll.y = (scroll.y + delta * node.inverse_scale_factor()).clamp(0.0, range);
        break;
    }
    *previous = Some(entity);
}
