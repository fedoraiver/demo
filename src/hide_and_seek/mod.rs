//! 局域网躲猫猫的会话、主机模拟与双方呈现。

mod building;
mod network;
mod round;
mod session;
#[cfg(test)]
mod tests;
mod view;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::ui::{MenuPage, MenuState};

const GLUE_USES: usize = 3;
const PREPARE_SECONDS: u16 = 10;
const CHASE_SECONDS: u16 = 90;

/// 同一回合的两个可操控角色。
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect, Component,
)]
pub(crate) enum PvpRole {
    #[default]
    Catcher,
    Hider,
}

impl PvpRole {
    fn other(self) -> Self {
        match self {
            Self::Catcher => Self::Hider,
            Self::Hider => Self::Catcher,
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Catcher => 0,
            Self::Hider => 1,
        }
    }

    fn spawn(self) -> Vec3 {
        match self {
            Self::Catcher => building::CATCHER_SPAWN,
            Self::Hider => building::HIDER_SPAWN,
        }
    }
}

/// 两端共用的回合阶段。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
pub(crate) enum PvpPhase {
    #[default]
    Lobby,
    Preparing,
    Chasing,
    Finished,
}

impl PvpPhase {
    fn allows_input(self, role: PvpRole) -> bool {
        self == Self::Chasing || (self == Self::Preparing && role == PvpRole::Hider)
    }
}

/// 本机菜单和镜头使用的联机状态。
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Resource)]
pub(crate) struct PvpStatus {
    pub active: bool,
    pub connected: bool,
    pub is_host: bool,
    pub role: Option<PvpRole>,
    pub phase: PvpPhase,
    pub seconds_left: u16,
    pub glue_left: u8,
    pub winner: Option<PvpRole>,
    pub notice: Option<String>,
}

impl PvpStatus {
    /// 菜单只停止本机输入，主机继续推进共享模拟。
    pub(crate) fn blocks_input(&self, menu: Option<&MenuState>) -> bool {
        self.active
            && (menu.is_some_and(|menu| menu.page != MenuPage::Hidden)
                || self.role.is_none_or(|role| !self.phase.allows_input(role)))
    }
}

/// 菜单提交的联机操作。
#[derive(Message)]
pub(crate) enum PvpMenuCommand {
    Host,
    Join(String),
    SwapRoles,
    StartRound,
    Leave,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct PlayerPose {
    feet: [f32; 3],
    yaw: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum GluePose {
    #[default]
    Empty,
    Flight {
        point: [f32; 3],
    },
    Patch {
        point: [f32; 3],
        normal: [f32; 3],
    },
}

/// 主机发布的完整回合视图。位置、胶水和结果在同一次更新中到达。
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct RoundSnapshot {
    id: u32,
    host_role: PvpRole,
    next_host_role: PvpRole,
    phase: PvpPhase,
    seconds_left: u16,
    glue_left: u8,
    winner: Option<PvpRole>,
    poses: [PlayerPose; 2],
    glue: [GluePose; GLUE_USES],
}

impl RoundSnapshot {
    fn start(&mut self) {
        *self = Self {
            id: self.id.wrapping_add(1),
            host_role: self.next_host_role,
            next_host_role: self.next_host_role,
            phase: PvpPhase::Preparing,
            seconds_left: PREPARE_SECONDS,
            glue_left: GLUE_USES as u8,
            poses: [
                PlayerPose {
                    feet: PvpRole::Catcher.spawn().to_array(),
                    yaw: 0.0,
                },
                PlayerPose {
                    feet: PvpRole::Hider.spawn().to_array(),
                    yaw: 0.0,
                },
            ],
            ..default()
        };
    }

    fn local_role(&self, is_host: bool) -> PvpRole {
        if is_host {
            self.host_role
        } else {
            self.host_role.other()
        }
    }
}

/// 客户端发送完整的输入状态，计数器让单次动作能跨过丢失的包。
#[derive(Message, Clone, Copy, Default, Serialize, Deserialize)]
struct PlayerInput {
    round: u32,
    sequence: u32,
    movement: [f32; 2],
    yaw: f32,
    pitch: f32,
    jumps: u32,
    throws: u32,
}

/// 安装联机会话、本地呈现和主机回合模拟。
pub(crate) struct HideAndSeekPlugin;

impl Plugin for HideAndSeekPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PvpStatus>()
            .add_message::<PvpMenuCommand>()
            .register_type::<PvpStatus>();
        network::register(app);
        session::register(app);
        view::register(app);
        round::register(app);
    }
}
