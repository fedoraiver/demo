//! 联机入口、回合状态和本机覆盖页，网络命令由躲猫猫插件处理。

use bevy::{
    clipboard::Clipboard,
    input_focus::{InputFocusSystems, tab_navigation::TabIndex},
    prelude::*,
    text::{EditableText, FontCx, FontSourceTemplate, LayoutCx, TextCursorStyle},
    ui_widgets::{ImeSystems, SelectAllOnFocus, TextInput},
};

use crate::{
    game_flow::AppState,
    hide_and_seek::{PvpMenuCommand, PvpPhase, PvpRole, PvpStatus},
};

use super::{
    MenuButton, MenuFocus, MenuPage, MenuState, UiAction, UiSystems, theme::*, widgets::*,
};

/// 在页面因窗口尺寸重建时保留已录入的连接地址。
#[derive(Resource)]
pub(super) struct AddressDraft {
    pub value: String,
}

impl Default for AddressDraft {
    fn default() -> Self {
        Self {
            value: "127.0.0.1".into(),
        }
    }
}

#[derive(Component, Clone, Default)]
pub(super) struct AddressInput;

#[derive(Component, Clone, Copy, Default)]
enum PvpText {
    #[default]
    Lobby,
    Result,
    Round,
}

#[derive(Component, Clone, Default)]
struct RoundHud;

/// 只有按钮集合改变才重建联机页面，状态提示原位更新。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum LobbyControls {
    #[default]
    Entry,
    Waiting,
    Host,
    Guest,
}

impl LobbyControls {
    pub fn for_page(page: MenuPage, status: Option<&PvpStatus>) -> Self {
        let Some(status) = status else {
            return Self::Entry;
        };
        match page {
            MenuPage::Multiplayer if !status.active => Self::Entry,
            MenuPage::Multiplayer if !status.connected => Self::Waiting,
            MenuPage::Multiplayer | MenuPage::MultiplayerResult if status.is_host => Self::Host,
            MenuPage::Multiplayer | MenuPage::MultiplayerResult => Self::Guest,
            _ => Self::Entry,
        }
    }
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<AddressDraft>()
        .add_message::<PvpMenuCommand>()
        .add_systems(
            PreUpdate,
            apply_pending_address
                .after(InputFocusSystems::Dispatch)
                .after(ImeSystems::HandleEvents),
        )
        .add_systems(Update, sync_result_page.before(UiSystems::Build))
        .add_systems(
            Update,
            (sync_round_hud, update_text)
                .chain()
                .in_set(UiSystems::Style),
        );
}

/// 提交前应用已派发的原生编辑，鼠标点击加入也能取得该帧输入。
pub(super) fn apply_pending_address(
    mut inputs: Query<&mut EditableText, With<AddressInput>>,
    mut fonts: Option<ResMut<FontCx>>,
    mut layout: Option<ResMut<LayoutCx>>,
    mut clipboard: Option<ResMut<Clipboard>>,
    mut draft: ResMut<AddressDraft>,
    mut menu: ResMut<MenuState>,
) {
    let (Some(fonts), Some(layout), Some(clipboard), Ok(mut text)) = (
        fonts.as_mut(),
        layout.as_mut(),
        clipboard.as_mut(),
        inputs.single_mut(),
    ) else {
        return;
    };
    if !text.pending_edits.is_empty() || text.pending_paste.is_some() {
        text.apply_pending_edits(fonts, &mut layout.0, clipboard, &|_| true);
    }
    let value = text.value().to_string();
    if value != draft.value {
        draft.value = value;
        menu.status = None;
    }
}

pub(super) fn lobby_page(
    theme: &UiTheme,
    controls: LobbyControls,
    address: &str,
) -> impl Scene + use<> {
    let actions: Box<dyn SceneList> = match controls {
        LobbyControls::Entry => Box::new(bsn_list! {
            @fixed_menu_button(theme, "Host on LAN", "+", UiAction::HostMultiplayer, 0)
            --
            @label(theme, "Host IP address", 17.0, INK)
            --
            @address_input(theme, address)
            --
            @fixed_menu_button(theme, "Join", ">", UiAction::JoinMultiplayer, 2)
            --
            @small_button(theme, "Back", UiAction::Back, 3)
        }),
        LobbyControls::Host => Box::new(bsn_list! {
            @fixed_menu_button(theme, "Start Round", ">", UiAction::StartMultiplayerRound, 0)
            --
            @fixed_menu_button(theme, "Swap Roles", "~", UiAction::SwapMultiplayerRoles, 1)
            --
            @small_button(theme, "Leave", UiAction::LeaveMultiplayer, 2)
        }),
        LobbyControls::Waiting | LobbyControls::Guest => Box::new(bsn_list! {
            @small_button(theme, "Leave", UiAction::LeaveMultiplayer, 0)
        }),
    };
    multiplayer_panel(theme, "LAN Multiplayer", Some(PvpText::Lobby), "", actions)
}

fn address_input(theme: &UiTheme, address: &str) -> impl Scene + use<> {
    let mut editable = EditableText::new(address);
    editable.max_characters = Some(64);
    bsn! {
        Name("Multiplayer address input")
        AddressInput
        TextInput
        editable
        SelectAllOnFocus
        TabIndex(-1)
        TextCursorStyle { color: INK }
        TextFont {
            font: {FontSourceTemplate::Handle(theme.body.clone().into())},
            font_size: px(theme.size(22.0).max(MIN_FONT_SIZE_PX)),
        }
        TextColor(INK)
        MenuButton { action: UiAction::EditMultiplayerAddress, index: 1 }
        Node {
            width: percent(100), min_height: px(theme.size(47.0)), padding: px(theme.size(9.0)),
            border: px(2), border_radius: BorderRadius::all(px(7)), overflow: Overflow::clip(),
        }
        BackgroundColor(PAPER)
        BorderColor::all(CREAM)
    }
}

pub(super) fn pause_page(theme: &UiTheme) -> impl Scene + use<> {
    let actions = bsn_list! {
        @fixed_menu_button(theme, "Resume", ">", UiAction::Resume, 0)
        --
        @small_button(theme, "Leave Round", UiAction::LeaveMultiplayer, 1)
    };
    multiplayer_panel(
        theme,
        "Round Menu",
        None,
        "The round continues.",
        Box::new(actions),
    )
}

pub(super) fn result_page(theme: &UiTheme, controls: LobbyControls) -> impl Scene + use<> {
    let actions: Box<dyn SceneList> = if controls == LobbyControls::Host {
        Box::new(bsn_list! {
            @fixed_menu_button(theme, "Play Again", ">", UiAction::StartMultiplayerRound, 0)
            --
            @fixed_menu_button(theme, "Swap Roles", "~", UiAction::SwapMultiplayerRoles, 1)
            --
            @small_button(theme, "Leave", UiAction::LeaveMultiplayer, 2)
        })
    } else {
        Box::new(bsn_list! {
            @small_button(theme, "Leave", UiAction::LeaveMultiplayer, 0)
        })
    };
    multiplayer_panel(theme, "Round Over", Some(PvpText::Result), "", actions)
}

fn multiplayer_panel(
    theme: &UiTheme,
    title: &'static str,
    status: Option<PvpText>,
    description: &'static str,
    actions: Box<dyn SceneList>,
) -> impl Scene + use<> {
    let panel_width = theme.size(520.0);
    let actions_column = column(theme.size(8.0));
    let status: Box<dyn Scene> = match status {
        Some(status) => Box::new(bsn! {
            @label(theme, description, 19.0, INK)
            status
        }),
        None => Box::new(label(theme, description, 19.0, INK)),
    };
    bsn! {
        Name("Multiplayer page content")
        Node { flex_grow: 1.0, min_height: px(0.0), justify_content: JustifyContent::Center,
               align_items: AlignItems::Center }
        Children [
            @paper_panel(theme)
            Node { width: percent(68), max_width: px(panel_width) }
            Children [
                @heading(theme, title, 34.0, INK)
                --
                @{status}
                --
                Name("Multiplayer actions")
                actions_column
                Children [ {actions} ]
            ]
        ]
    }
}

fn sync_result_page(
    status: Option<Res<PvpStatus>>,
    state: Res<State<AppState>>,
    mut menu: ResMut<MenuState>,
    mut focus: ResMut<MenuFocus>,
) {
    let Some(status) = status else {
        return;
    };
    if *state.get() != AppState::Running || !status.active {
        return;
    }
    if status.phase == PvpPhase::Finished && menu.page != MenuPage::MultiplayerResult {
        menu.page = MenuPage::MultiplayerResult;
        focus.index = 0;
    } else if matches!(status.phase, PvpPhase::Preparing | PvpPhase::Chasing)
        && menu.page == MenuPage::MultiplayerResult
    {
        menu.page = MenuPage::Hidden;
    }
}

/// 抓方准备时覆盖整幅画面。这个 HUD 不参与命中，下面的菜单继续独立处理交互。
fn sync_round_hud(
    mut commands: Commands,
    status: Option<Res<PvpStatus>>,
    state: Res<State<AppState>>,
    menu: Res<MenuState>,
    theme: Res<UiTheme>,
    roots: Query<Entity, With<RoundHud>>,
    mut previous: Local<Option<(bool, bool)>>,
) {
    let layout = status.as_deref().and_then(|status| {
        (*state.get() == AppState::Running
            && status.active
            && matches!(status.phase, PvpPhase::Preparing | PvpPhase::Chasing))
        .then(|| {
            let blinded =
                status.role == Some(PvpRole::Catcher) && status.phase == PvpPhase::Preparing;
            (blinded, !blinded && menu.page == MenuPage::Hidden)
        })
    });
    if *previous == layout {
        return;
    }
    *previous = layout;
    for root in &roots {
        commands.entity(root).despawn();
    }
    let Some((blinded, crosshair)) = layout else {
        return;
    };
    let reticle: Box<dyn SceneList> = if crosshair {
        Box::new(bsn_list! {
            Name("Round crosshair")
            Node { position_type: PositionType::Absolute, align_self: AlignSelf::Center,
                   top: percent(50), width: px(5.0), height: px(5.0), margin: UiRect::top(px(-2.5)),
                   border_radius: BorderRadius::MAX }
            BackgroundColor(CREAM)
            Pickable::IGNORE
        })
    } else {
        Box::new(bsn_list! {})
    };
    let round_text = PvpText::Round;
    commands.spawn_scene(bsn! {
        Name("Hide and seek round HUD")
        RoundHud
        GlobalZIndex(90)
        Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100),
               align_items: AlignItems::Center, flex_direction: FlexDirection::Column,
               padding: UiRect::top(px(20.0)),
               justify_content: {if blinded { JustifyContent::Center } else { JustifyContent::FlexStart }} }
        BackgroundColor({if blinded { INK } else { Color::NONE }})
        Pickable::IGNORE
        Children [
            Name("Round status panel")
            Node { padding: UiRect::axes(px(16.0), px(8.0)), border_radius: BorderRadius::all(px(7.0)) }
            BackgroundColor(Color::srgba(0.04, 0.09, 0.13, 0.83))
            Pickable::IGNORE
            Children [
                @label(&theme, "", 24.0, CREAM)
                round_text
                Pickable::IGNORE
            ]
            --
            {reticle}
        ]
    });
}

fn update_text(
    status: Option<Res<PvpStatus>>,
    menu: Res<MenuState>,
    mut texts: Query<(&mut Text, &PvpText)>,
) {
    let Some(status) = status else {
        return;
    };
    for (mut text, field) in &mut texts {
        let value = match field {
            PvpText::Lobby => menu
                .status
                .as_ref()
                .or(status.notice.as_ref())
                .cloned()
                .unwrap_or_else(|| {
                    if status.connected {
                        let role = status.role.map_or("Unassigned", role_name);
                        if status.is_host {
                            format!("Your role: {role}")
                        } else {
                            format!("Your role: {role}. Waiting for the host to start.")
                        }
                    } else if status.active && status.is_host {
                        "Waiting for another player to join.".into()
                    } else if status.active {
                        "Connecting…".into()
                    } else {
                        "Host a room or join using the host's IP address.".into()
                    }
                }),
            PvpText::Result => status.winner.map_or_else(
                || "Round ended.".into(),
                |winner| {
                    let outcome = if winner == PvpRole::Catcher {
                        "The catcher caught the hider."
                    } else {
                        "The hider escaped."
                    };
                    if status.is_host {
                        let role = status.role.map_or("Unassigned", role_name);
                        format!("{outcome} Next round: {role}.")
                    } else {
                        format!("{outcome} Waiting for the host.")
                    }
                },
            ),
            PvpText::Round => {
                let minutes = status.seconds_left / 60;
                let seconds = status.seconds_left % 60;
                if status.phase == PvpPhase::Preparing && status.role == Some(PvpRole::Catcher) {
                    format!("Chase starts in {seconds}")
                } else {
                    let role = status.role.map_or("", role_name);
                    let phase = if status.phase == PvpPhase::Preparing {
                        "Prepare"
                    } else {
                        "Chase"
                    };
                    let time = format!("{role}  ·  {phase} {minutes}:{seconds:02}");
                    if status.role == Some(PvpRole::Hider) {
                        format!("{time}  ·  Glue [Q] {}", status.glue_left)
                    } else {
                        time
                    }
                }
            }
        };
        if text.0 != value {
            text.0 = value;
        }
    }
}

fn role_name(role: PvpRole) -> &'static str {
    match role {
        PvpRole::Hider => "Hider",
        PvpRole::Catcher => "Catcher",
    }
}
