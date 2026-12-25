//! 用 Replicon 同步回合，用 Renet 管理局域网直连和主动断开。

use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    time::{Duration, SystemTime},
};

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use bevy_replicon_renet::{
    RenetChannelsExt, RenetClient, RenetServer, RepliconRenetPlugins,
    netcode::{
        ClientAuthentication, NetcodeClientTransport, NetcodeServerTransport, ServerAuthentication,
        ServerConfig,
    },
    renet::ConnectionConfig,
};

use super::{PlayerInput, RoundSnapshot};

/// 直接输入地址时使用的 UDP 端口。
pub(super) const DEFAULT_PORT: u16 = 15759;
const PROTOCOL_ID: u64 = u64::from_be_bytes(*b"DMOPVP01");

/// 两端共用同一套消息和组件注册，接入底层传输后才开始收发。
pub(super) fn register(app: &mut App) {
    app.add_plugins((RepliconPlugins, RepliconRenetPlugins))
        .replicate::<RoundSnapshot>()
        // 每帧输入包含持续状态与离散动作序号，后到的完整状态可补上丢失的数据包。
        .add_client_message::<PlayerInput>(Channel::Unreliable)
        .add_systems(OnExit(ClientState::Connected), clear_remote_snapshots);
}

fn clear_remote_snapshots(
    mut commands: Commands,
    snapshots: Query<Entity, (With<Remote>, With<RoundSnapshot>)>,
) {
    // Replicon 断线时清空实体映射，游戏负责清除上一房间的回合视图。
    for snapshot in &snapshots {
        commands.entity(snapshot).despawn();
    }
}

/// 打开房主监听端口，只接收一个远端玩家。
pub(super) fn host(commands: &mut Commands, channels: &RepliconChannels) -> Result<(), String> {
    host_at(
        commands,
        channels,
        (Ipv4Addr::UNSPECIFIED, DEFAULT_PORT).into(),
    )
    .map(|_| ())
}

// 返回实际绑定地址，便于双应用测试用临时端口验证连接。
pub(super) fn host_at(
    commands: &mut Commands,
    channels: &RepliconChannels,
    bind: SocketAddr,
) -> Result<SocketAddr, String> {
    let socket =
        UdpSocket::bind(bind).map_err(|error| format!("Cannot host on {bind}: {error}"))?;
    let bound = socket
        .local_addr()
        .map_err(|error| format!("Cannot read the host address: {error}"))?;
    let config = ServerConfig {
        current_time: current_time()?,
        max_clients: 1,
        protocol_id: PROTOCOL_ID,
        authentication: ServerAuthentication::Unsecure,
        public_addresses: Vec::new(),
    };
    let transport = NetcodeServerTransport::new(config, socket)
        .map_err(|error| format!("Cannot start the host on {bound}: {error}"))?;
    commands.insert_resource(RenetServer::new(connection_config(channels)));
    commands.insert_resource(transport);
    info!(target: "demo::multiplayer", address = %bound, reason = "host_opened", "LAN server listening");
    Ok(bound)
}

/// 连接到局域网房主，可附带 UDP 端口。
pub(super) fn join(
    commands: &mut Commands,
    channels: &RepliconChannels,
    address: &str,
) -> Result<(), String> {
    let server_addr = server_address(address)?;
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .map_err(|error| format!("Cannot open the client socket: {error}"))?;
    let authentication = ClientAuthentication::Unsecure {
        client_id: uuid::Uuid::new_v4().as_u128() as u64,
        protocol_id: PROTOCOL_ID,
        server_addr,
        user_data: None,
    };
    let transport = NetcodeClientTransport::new(current_time()?, authentication, socket)
        .map_err(|error| format!("Cannot connect to {server_addr}: {error}"))?;
    commands.insert_resource(RenetClient::new(connection_config(channels)));
    commands.insert_resource(transport);
    info!(target: "demo::multiplayer", address = %server_addr, reason = "join_requested", "LAN connection requested");
    Ok(())
}

/// 发出断开通知后释放两层传输资源，退出房间时不会留下监听端口。
pub(super) fn stop(commands: &mut Commands) {
    commands.queue(|world: &mut World| {
        // 两个传输资源随底层连接一起销毁，所以在释放 socket 前立即发送通知。
        let server_transport = world.remove_resource::<NetcodeServerTransport>();
        let server = world.remove_resource::<RenetServer>();
        if let (Some(mut transport), Some(mut server)) = (server_transport, server) {
            transport.disconnect_all(&mut server);
            info!(target: "demo::multiplayer", reason = "host_closed", "LAN server stopped");
        }
        if let Some(mut transport) = world.remove_resource::<NetcodeClientTransport>() {
            transport.disconnect();
            info!(target: "demo::multiplayer", reason = "client_closed", "LAN client stopped");
        }
        world.remove_resource::<RenetClient>();
    });
}

fn current_time() -> Result<Duration, String> {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|error| format!("The system clock is invalid: {error}"))
}

fn connection_config(channels: &RepliconChannels) -> ConnectionConfig {
    ConnectionConfig {
        server_channels_config: channels.server_configs(),
        client_channels_config: channels.client_configs(),
        ..default()
    }
}

fn server_address(address: &str) -> Result<SocketAddr, String> {
    let address = address.trim();
    let endpoint = address.parse::<SocketAddr>().or_else(|_| {
        address
            .parse::<Ipv4Addr>()
            .map(|ip| (ip, DEFAULT_PORT).into())
    });
    match endpoint {
        Ok(SocketAddr::V4(endpoint))
            if endpoint.port() != 0
                && !endpoint.ip().is_unspecified()
                && !endpoint.ip().is_multicast()
                && !endpoint.ip().is_broadcast() =>
        {
            Ok(endpoint.into())
        }
        _ => Err("Enter the host's IPv4 address or IPv4 address:port.".into()),
    }
}
