//! 每帧只消费一个菜单语义请求，集中管理草稿、保存与状态切换。

use super::{
    navigation::MenuContext,
    sensitivity::{self, SensitivityEditorReadOnly},
    *,
};
use crate::{
    audio::{SoundCue, SoundRequest},
    game_flow::AppState,
    settings::{
        DraftValidationError, GameSettings, SettingsDraft, adjust_draft, apply_draft,
        normalize_draft_sensitivity, set_draft_sensitivity_multiplier, set_draft_volume,
    },
};
use bevy::{
    input_focus::{FocusCause, InputFocus},
    prelude::*,
};
use bevy_enhanced_input::prelude::EnhancedInputSystems;

pub(super) fn register(app: &mut App) {
    // 动作应用后、状态切换及固定循环前消费，暂停在当帧生效。
    app.add_systems(
        PreUpdate,
        handle_requests
            .after(EnhancedInputSystems::Trigger)
            .after(sensitivity::apply_pending_input),
    );
}

fn open_page(menu: &mut MenuState, focus: &mut MenuFocus, page: MenuPage) {
    menu.return_page = menu.page;
    menu.page = page;
    menu.status = None;
    focus.index = 0;
}

/// 滑条采样和同帧的释放共用一次草稿更新与反馈。
struct SelectedRequest {
    action: UiAction,
    finish_after_sample: bool,
}

fn select_request(mut actions: impl Iterator<Item = UiAction>) -> Option<SelectedRequest> {
    use UiAction::*;

    let mut action = actions.next()?;
    let mut finish_after_sample = false;
    if matches!(
        action,
        SetVolume(..) | FinishVolumeEdit | SetSensitivity(_) | FinishSensitivitySlider
    ) {
        // 保留同一滑条的最后采样和释放。后续语义动作优先，以便 Esc 及时返回。
        for next in actions {
            match (action, next) {
                (SetVolume(key, _), SetVolume(next_key, _)) if key == next_key => action = next,
                (SetSensitivity(_), SetSensitivity(_)) => action = next,
                (SetVolume(..), FinishVolumeEdit)
                | (SetSensitivity(_), FinishSensitivitySlider) => {
                    finish_after_sample = true;
                }
                // 滑条上的 Enter 只产生零步调整，应保留正在编辑的初值。
                (
                    _,
                    SetVolume(..)
                    | FinishVolumeEdit
                    | SetSensitivity(_)
                    | FinishSensitivitySlider
                    | Adjust(_, 0),
                ) => {}
                (_, action) => {
                    return Some(SelectedRequest {
                        action,
                        finish_after_sample: false,
                    });
                }
            }
        }
    }
    Some(SelectedRequest {
        action,
        finish_after_sample,
    })
}

/// 保存各滑条手势的初值，释放时只有草稿相对初值有变化才反馈。
#[derive(Default)]
struct SliderEdits {
    volume: Option<(SettingKey, u8)>,
    sensitivity_text: Option<String>,
}

/// 每帧只消费一项语义请求，避免鼠标与确认键同时激活，或旧页面动作穿过页面切换。
fn handle_requests(
    mut requests: PopulatedMessageReader<UiRequest>,
    mut menu: ResMut<MenuState>,
    mut focus: ResMut<MenuFocus>,
    mut draft: ResMut<SettingsDraft>,
    mut settings: ResMut<GameSettings>,
    mut commands: Commands,
    mut app_state: ResMut<NextState<AppState>>,
    mut exits: MessageWriter<AppExit>,
    controllers: Query<Entity, With<MenuContext>>,
    mut sounds: MessageWriter<SoundRequest>,
    mut slider_edits: Local<SliderEdits>,
    mut input_focus: ResMut<InputFocus>,
    sensitivity_inputs: Query<SensitivityEditorReadOnly>,
) {
    let selected = select_request(requests.read().map(|request| request.action));
    requests.clear();
    let Some(SelectedRequest {
        action,
        finish_after_sample,
    }) = selected
    else {
        return;
    };
    let before = menu.page;
    let mut cue = SoundCue::MenuConfirm;
    match action {
        UiAction::StartGame if menu.page == MenuPage::Main => {
            app_state.set_if_different(AppState::Running)
        }
        UiAction::OpenSettings if matches!(menu.page, MenuPage::Main | MenuPage::Pause) => {
            *draft = SettingsDraft::from_settings(&settings);
            menu.tab = SettingsTab::Graphics;
            open_page(&mut menu, &mut focus, MenuPage::Settings);
        }
        UiAction::OpenHelp if matches!(menu.page, MenuPage::Main | MenuPage::Pause) => {
            open_page(&mut menu, &mut focus, MenuPage::Help)
        }
        UiAction::Quit if menu.page == MenuPage::Main => {
            exits.write(AppExit::Success);
        }
        UiAction::Resume if menu.page == MenuPage::Pause => {
            app_state.set_if_different(AppState::Running);
            cue = SoundCue::MenuCancel;
        }
        UiAction::ReturnToMenu if menu.page == MenuPage::Pause => {
            app_state.set_if_different(AppState::MainMenu);
            cue = SoundCue::MenuCancel;
        }
        UiAction::Back => match menu.page {
            MenuPage::Hidden => app_state.set_if_different(AppState::Paused),
            MenuPage::Pause => {
                app_state.set_if_different(AppState::Running);
                cue = SoundCue::MenuCancel;
            }
            MenuPage::Settings | MenuPage::Help => {
                *draft = SettingsDraft::from_settings(&settings);
                menu.page = menu.return_page;
                menu.status = None;
                focus.index = 0;
                cue = SoundCue::MenuCancel;
            }
            MenuPage::Main => return,
        },
        UiAction::SelectTab(tab) if menu.page == MenuPage::Settings => {
            if menu.tab == tab {
                return;
            }
            if menu.tab == SettingsTab::Controls
                && sensitivity::has_editor_focus(&sensitivity_inputs, input_focus.get())
            {
                normalize_draft_sensitivity(&mut draft);
            }
            menu.tab = tab;
            menu.status = None;
            focus.index = match tab {
                SettingsTab::Graphics => 0,
                SettingsTab::Audio => 1,
                SettingsTab::Controls => 2,
                SettingsTab::Accessibility => 3,
            };
        }
        UiAction::Adjust(key, direction) if menu.page == MenuPage::Settings => {
            let before = draft.clone();
            adjust_draft(&mut draft, key, direction);
            if before == *draft {
                return;
            }
            if let Some(volume_before) = before.volume(key) {
                info!(target: "demo::settings", ?key, volume_before,
                    volume_after = draft.volume(key), reason = "volume_step",
                    "Audio volume preview changed");
            }
            menu.status = None;
        }
        UiAction::EditSensitivity
            if menu.page == MenuPage::Settings && menu.tab == SettingsTab::Controls =>
        {
            if let Ok(editor) = sensitivity_inputs.single()
                && input_focus.get() != Some(editor.entity)
            {
                input_focus.set(editor.entity, FocusCause::Navigated);
            }
        }
        UiAction::FinishSensitivityEdit if menu.page == MenuPage::Settings => {
            if sensitivity_inputs
                .iter()
                .any(|editor| !sensitivity::can_commit_text(editor.text))
            {
                return;
            }
            if !normalize_draft_sensitivity(&mut draft) {
                menu.status = Some(sensitivity::INPUT_ERROR.into());
                return;
            }
            input_focus.clear();
        }
        UiAction::SetSensitivity(_) | UiAction::FinishSensitivitySlider
            if menu.page == MenuPage::Settings && menu.tab == SettingsTab::Controls =>
        {
            if let UiAction::SetSensitivity(step) = action {
                slider_edits
                    .sensitivity_text
                    .get_or_insert_with(|| draft.mouse_sensitivity_text.clone());
                if set_draft_sensitivity_multiplier(
                    &mut draft,
                    f32::from(step) / f32::from(crate::settings::MOUSE_SENSITIVITY_STEPS_PER_UNIT),
                ) {
                    menu.status = None;
                }
                if !finish_after_sample {
                    return;
                }
            }
            let Some(initial) = slider_edits.sensitivity_text.take() else {
                return;
            };
            if initial == draft.mouse_sensitivity_text {
                return;
            }
            info!(target: "demo::settings", multiplier = draft.sensitivity_multiplier(), reason = "sensitivity_drag_finished", "Mouse sensitivity draft changed");
        }
        UiAction::SetVolume(..) | UiAction::FinishVolumeEdit
            if menu.page == MenuPage::Settings && menu.tab == SettingsTab::Audio =>
        {
            if let UiAction::SetVolume(key, value) = action {
                let Some(previous) = draft.volume(key) else {
                    return;
                };
                if slider_edits
                    .volume
                    .is_none_or(|(editing, _)| editing != key)
                {
                    slider_edits.volume = Some((key, previous));
                }
                if set_draft_volume(&mut draft, key, value) {
                    menu.status = None;
                }
                if !finish_after_sample {
                    return;
                }
            }
            let Some((editing, initial)) = slider_edits.volume.take() else {
                return;
            };
            if draft.volume(editing) == Some(initial) {
                return;
            }
            info!(target: "demo::settings", ?editing, volume_before = initial,
                volume_after = draft.volume(editing), reason = "volume_drag_finished",
                "Audio volume preview changed");
        }
        UiAction::RestoreDefaults if menu.page == MenuPage::Settings => {
            *draft = SettingsDraft::default();
            menu.status = Some("Defaults restored. Choose Apply to save.".into());
        }
        UiAction::ApplySettings if menu.page == MenuPage::Settings => {
            if sensitivity_inputs
                .iter()
                .any(|editor| !sensitivity::can_commit_text(editor.text))
            {
                menu.status = Some("Finish the current text input before applying.".into());
                return;
            }
            if sensitivity::has_editor_focus(&sensitivity_inputs, input_focus.get()) {
                normalize_draft_sensitivity(&mut draft);
            }
            match apply_draft(&draft, settings.reborrow(), &mut commands) {
                Ok(()) => menu.status = Some("Settings applied.".into()),
                Err(DraftValidationError::SensitivityText) => {
                    menu.status = Some(sensitivity::INPUT_ERROR.into());
                    return;
                }
                Err(error) => {
                    menu.status = Some(format!("Could not apply settings. {error}"));
                    cue = SoundCue::MenuCancel;
                }
            }
        }
        _ => return,
    }
    if !matches!(action, UiAction::SetVolume(..) | UiAction::FinishVolumeEdit) {
        // 只在其他操作真正被接受后结束旧手势，无效确认或边界调整不破坏初值。
        slider_edits.volume = None;
    }
    if !matches!(
        action,
        UiAction::SetSensitivity(_) | UiAction::FinishSensitivitySlider
    ) {
        slider_edits.sensitivity_text = None;
    }
    // 只对本帧真正消费并接受的语义请求反馈，鼠标与确认键并存也只产生一次。
    if let Ok(source) = controllers.single() {
        sounds.write(SoundRequest::new(cue, source));
        info!(target: "demo::ui", event = cue.id(), ?source, action = ?action,
            reason = "handled_ui_request", "Menu audio cue emitted");
    }
    if before != menu.page {
        info!(target: "demo::ui", page_before = ?before, page_after = ?menu.page, reason = ?action, "Menu page changed");
    }
}
