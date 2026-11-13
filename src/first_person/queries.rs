//! 朝向、可见性及鼠标捕获所需的控制者数据。

use super::{ControlsCamera, ControlsCharacter, GameplayContext};
use bevy::{ecs::query::QueryData, prelude::Entity};
use bevy_enhanced_input::prelude::ContextActivity;

#[derive(QueryData)]
pub(super) struct ControllerTargets {
    pub character: &'static ControlsCharacter,
    pub camera: &'static ControlsCamera,
}

/// 控制关系缺失时也要检查控制者，清除仍然有效的玩法输入。
#[derive(QueryData)]
pub(super) struct CaptureController {
    pub entity: Entity,
    pub character: Option<&'static ControlsCharacter>,
    pub camera: Option<&'static ControlsCamera>,
    pub activity: &'static ContextActivity<GameplayContext>,
}
