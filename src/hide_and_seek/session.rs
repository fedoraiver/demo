//! 房间的建立、加入、退出及回合发起权。

use bevy::prelude::*;
use bevy_replicon::prelude::*;

use crate::game_flow::AppState;

use super::{PREPARE_SECONDS, PvpMenuCommand, PvpPhase, PvpStatus, RoundSnapshot, network};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Seat {
    #[default]
    Offline,
    Host,
    Guest,
}

/// 本机在联机房间中的身份，与本轮的抓躲角色独立。
#[derive(Resource, Default)]
pub(super) struct Session {
    pub seat: Seat,
    had_peer: bool,
    join_deadline: f64,
}

/// 主机的精确时间保留在本机，界面同步取整后的秒数。
#[derive(Component, Default)]
pub(super) struct RoundClock {
    pub seconds: f32,
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<Session>().add_systems(
        PreUpdate,
        (handle_commands, sync_status)
            .chain()
            .after(ClientSystems::Receive)
            .after(ServerSystems::Receive),
    );
}

fn handle_commands(
    mut commands: Commands,
    mut requests: MessageReader<PvpMenuCommand>,
    time: Res<Time<Real>>,
    channels: Res<RepliconChannels>,
    mut session: ResMut<Session>,
    mut status: ResMut<PvpStatus>,
    mut rounds: Query<(Entity, &mut RoundSnapshot, &mut RoundClock)>,
    peers: Query<Entity, With<AuthorizedClient>>,
    mut next_app_state: ResMut<NextState<AppState>>,
) {
    for request in requests.read() {
        match request {
            PvpMenuCommand::Host | PvpMenuCommand::Join(_) if session.seat == Seat::Offline => {
                let result = match request {
                    PvpMenuCommand::Host => {
                        network::host(&mut commands, &channels).map(|()| Seat::Host)
                    }
                    PvpMenuCommand::Join(address) => {
                        network::join(&mut commands, &channels, address).map(|()| Seat::Guest)
                    }
                    _ => unreachable!(),
                };
                match result {
                    Ok(seat) => {
                        *session = Session {
                            seat,
                            had_peer: false,
                            join_deadline: time.elapsed_secs_f64() + 12.0,
                        };
                        status.notice = None;
                        if seat == Seat::Host {
                            // 先同步房间的角色选择，再在同一实体上发布回合。
                            commands.spawn((
                                Name::new("Hide-and-seek session"),
                                Replicated,
                                RoundSnapshot::default(),
                                RoundClock::default(),
                            ));
                        }
                    }
                    Err(error) => {
                        warn!(target: "demo::multiplayer", %error, reason = "session_open_failed", "Could not open the multiplayer session");
                        status.notice = Some(error);
                    }
                }
            }
            PvpMenuCommand::SwapRoles if session.seat == Seat::Host => {
                if let Ok((_, mut round, _)) = rounds.single_mut()
                    && matches!(round.phase, PvpPhase::Lobby | PvpPhase::Finished)
                {
                    round.next_host_role = round.next_host_role.other();
                    info!(target: "demo::multiplayer", host_role = ?round.next_host_role, reason = "role_swap", "Selected roles changed");
                }
            }
            PvpMenuCommand::StartRound if session.seat == Seat::Host && peers.single().is_ok() => {
                if let Ok((_, mut round, mut clock)) = rounds.single_mut()
                    && matches!(round.phase, PvpPhase::Lobby | PvpPhase::Finished)
                {
                    round.start();
                    clock.seconds = f32::from(PREPARE_SECONDS);
                    info!(target: "demo::multiplayer", round = round.id, host_role = ?round.host_role,
                        reason = "round_started", "PvP preparation started");
                }
            }
            PvpMenuCommand::Leave => {
                if session.seat != Seat::Offline {
                    network::stop(&mut commands);
                    if let Ok((entity, _, _)) = rounds.single() {
                        commands.entity(entity).despawn();
                    }
                    next_app_state.set_if_different(AppState::MainMenu);
                    *session = Session::default();
                }
                *status = PvpStatus::default();
            }
            _ => {}
        }
    }
}

fn sync_status(
    mut commands: Commands,
    time: Res<Time<Real>>,
    app_state: Res<State<AppState>>,
    mut next_app_state: ResMut<NextState<AppState>>,
    client: Res<State<ClientState>>,
    peers: Query<Entity, With<AuthorizedClient>>,
    mut session: ResMut<Session>,
    mut status: ResMut<PvpStatus>,
    mut rounds: Query<&mut RoundSnapshot>,
) {
    let mut next = PvpStatus {
        notice: status.notice.clone(),
        ..default()
    };
    match session.seat {
        Seat::Offline => return,
        Seat::Host => {
            next.active = true;
            next.is_host = true;
            next.connected = peers.single().is_ok();
            if session.had_peer && !next.connected {
                if let Ok(mut round) = rounds.single_mut() {
                    round.phase = PvpPhase::Lobby;
                    round.winner = None;
                    round.seconds_left = 0;
                }
                next.notice = Some("The other player disconnected. Waiting for a player.".into());
                next_app_state.set_if_different(AppState::MainMenu);
                info!(target: "demo::multiplayer", reason = "peer_left", "PvP round interrupted");
            }
        }
        Seat::Guest => {
            next.active = true;
            next.connected = *client.get() == ClientState::Connected && rounds.single().is_ok();
            let disconnected = *client.get() == ClientState::Disconnected;
            if (session.had_peer && disconnected)
                || (!next.connected && time.elapsed_secs_f64() >= session.join_deadline)
            {
                next = PvpStatus {
                    notice: Some(
                        if session.had_peer {
                            "The host disconnected."
                        } else {
                            "Connection timed out. Check the host IP and try again."
                        }
                        .into(),
                    ),
                    ..default()
                };
                *session = Session::default();
                network::stop(&mut commands);
                next_app_state.set_if_different(AppState::MainMenu);
                info!(target: "demo::multiplayer", reason = "host_unavailable", "PvP connection ended");
            }
        }
    }
    if next.connected && !session.had_peer {
        next.notice = None;
        info!(target: "demo::multiplayer", is_host = next.is_host, reason = "peer_connected", "Both players are connected");
    }
    if session.seat == Seat::Host || next.connected {
        session.had_peer = next.connected;
    }
    if next.active
        && let Ok(round) = rounds.single()
    {
        next.phase = round.phase;
        next.seconds_left = round.seconds_left;
        next.glue_left = round.glue_left;
        next.winner = round.winner;
        let host_role = if matches!(round.phase, PvpPhase::Lobby | PvpPhase::Finished) {
            round.next_host_role
        } else {
            round.host_role
        };
        next.role = Some(if next.is_host {
            host_role
        } else {
            host_role.other()
        });
        if next.connected && next.phase != PvpPhase::Lobby && *app_state.get() == AppState::MainMenu
        {
            next_app_state.set_if_different(AppState::Running);
        }
    }
    status.set_if_neq(next);
}
