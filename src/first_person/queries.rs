//! 第一人称控制与鼠标捕获的查询数据。

use super::{CameraTarget, ControlsCamera, ControlsCharacter, GameplayContext, MouseLookState};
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

/// 相机关联消失后仍需释放捕获；控制者同步只读取捕获状态。
#[derive(QueryData)]
#[query_data(mutable)]
pub(super) struct CaptureCamera {
    pub entity: Entity,
    pub target: Option<&'static CameraTarget>,
    pub state: &'static mut MouseLookState,
}
