//! 通过两个无窗口应用验证真实 UDP 联机、输入、物理与回合生命周期。

use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

use avian3d::prelude::{LinearVelocity, Position, RigidBody};
use bevy::{
    asset::AssetPlugin,
    ecs::system::RunSystemOnce,
    gltf::GltfPlugin,
    input::{
        ButtonState, InputPlugin,
        keyboard::{Key, KeyboardInput},
        mouse::MouseMotion,
    },
    prelude::*,
    scene::ScenePlugin,
    state::app::StatesPlugin,
    time::TimeUpdateStrategy,
    window::{CursorOptions, PrimaryWindow},
    world_serialization::WorldSerializationPlugin,
};
use bevy_enhanced_input::prelude::EnhancedInputPlugin;
use bevy_replicon::prelude::*;
use bevy_replicon_renet::{RenetClient, RenetServer, netcode::NetcodeClientTransport};

use crate::{
    character::{Character, CharacterPlugin, CharacterSpeedScale},
    first_person::{FirstPersonPlugin, MouseLookState},
    game_flow::{AppState, FIXED_SIMULATION_HZ, GameFlowPlugin},
    item_interaction::ItemInteractionPlugin,
    physics::GamePhysicsPlugin,
    scene_assembly::SceneAssemblyPlugin,
};

use super::{
    CHASE_SECONDS, GLUE_USES, GluePose, HideAndSeekPlugin, PREPARE_SECONDS, PvpMenuCommand,
    PvpPhase, PvpRole, PvpStatus, RoundSnapshot, network,
    session::{RoundClock, Seat, Session},
};

fn headless_app() -> (App, Entity) {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        ScenePlugin,
        WorldSerializationPlugin,
        GltfPlugin::default(),
        TransformPlugin,
        InputPlugin,
        EnhancedInputPlugin,
        StatesPlugin,
    ))
    .init_asset::<Image>()
    .init_asset::<Mesh>()
    .init_asset::<StandardMaterial>()
    .insert_resource(Time::<Fixed>::from_hz(FIXED_SIMULATION_HZ))
    .add_plugins((
        GameFlowPlugin,
        GamePhysicsPlugin,
        CharacterPlugin,
        ItemInteractionPlugin,
        FirstPersonPlugin,
        SceneAssemblyPlugin,
        HideAndSeekPlugin,
    ));
    let window = app
        .world_mut()
        .spawn((
            Name::new("PvP test input window"),
            Window {
                focused: true,
                ..default()
            },
            CursorOptions::default(),
            PrimaryWindow,
        ))
        .id();
    app.finish();
    app.cleanup();
    app.update();
    (app, window)
}

struct LanPlay {
    host: App,
    host_window: Entity,
    guest: App,
    guest_window: Entity,
}

impl LanPlay {
    fn connected() -> Self {
        let (mut host, host_window) = headless_app();
        let (mut guest, guest_window) = headless_app();
        // 只替换创建房间时的监听端口，避免测试争用正在使用的默认游戏端口。
        let endpoint = host
            .world_mut()
            .run_system_once(|mut commands: Commands, channels: Res<RepliconChannels>| {
                let loopback = SocketAddr::from(([127, 0, 0, 1], 0));
                network::host_at(&mut commands, &channels, loopback).unwrap()
            })
            .unwrap();
        host.world_mut().resource_mut::<Session>().seat = Seat::Host;
        host.world_mut().spawn((
            Name::new("PvP test host room"),
            Replicated,
            RoundSnapshot::default(),
            RoundClock::default(),
        ));
        guest
            .world_mut()
            .write_message(PvpMenuCommand::Join(endpoint.to_string()));
        let mut pair = Self {
            host,
            host_window,
            guest,
            guest_window,
        };
        // 握手使用真实时间，给 UDP 线程调度和 Renet 的重发间隔留足时间。对局再切换到固定步。
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            pair.update();
            if status(&pair.host).connected && status(&pair.guest).connected {
                for app in [&mut pair.host, &mut pair.guest] {
                    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
                }
                return pair;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        let host = pair.host.world();
        let guest = pair.guest.world();
        let host_peers = host
            .get_resource::<RenetServer>()
            .map(|server| server.clients_id().len());
        let guest_connected = guest
            .get_resource::<RenetClient>()
            .map(|client| client.is_connected());
        let guest_disconnect = guest
            .get_resource::<NetcodeClientTransport>()
            .and_then(|transport| transport.disconnect_reason());
        panic!(
            "LAN handshake stalled. Host ({:?}, Renet peers {host_peers:?}), guest ({:?}, Renet connected {guest_connected:?}, disconnect reason {guest_disconnect:?})",
            host.resource::<State<ServerState>>().get(),
            guest.resource::<State<ClientState>>().get(),
        );
    }

    fn update(&mut self) {
        self.host.update();
        self.guest.update();
    }

    fn steps(&mut self, count: usize) {
        for _ in 0..count {
            self.update();
        }
    }

    fn until(&mut self, observation: &str, mut reached: impl FnMut(&mut Self) -> bool) {
        for _ in 0..120 {
            self.update();
            if reached(self) {
                return;
            }
            // UDP 由操作系统调度，应用时间依然只推进一个固定步。
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!(
            "Timed out waiting for {observation}. Host {:?}, guest {:?}",
            status(&self.host),
            status(&self.guest)
        );
    }

    fn start(&mut self) {
        self.host
            .world_mut()
            .write_message(PvpMenuCommand::StartRound);
        self.until("both players entered preparation", |pair| {
            status(&pair.host).phase == PvpPhase::Preparing
                && status(&pair.guest).phase == PvpPhase::Preparing
                && app_state(&pair.host) == AppState::Running
                && app_state(&pair.guest) == AppState::Running
        });
    }

    fn expire_clock(&mut self) {
        let world = self.host.world_mut();
        world
            .query::<&mut RoundClock>()
            .single_mut(world)
            .unwrap()
            .seconds = 0.001;
    }
}

fn status(app: &App) -> &PvpStatus {
    app.world().resource::<PvpStatus>()
}

fn app_state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn snapshot(app: &mut App) -> RoundSnapshot {
    let world = app.world_mut();
    world
        .query::<&RoundSnapshot>()
        .single(world)
        .unwrap()
        .clone()
}

fn player(app: &mut App, role: PvpRole) -> Entity {
    let world = app.world_mut();
    world
        .query::<(Entity, &PvpRole)>()
        .iter(world)
        .find_map(|(entity, current)| (*current == role).then_some(entity))
        .unwrap()
}

fn captured(app: &mut App) -> bool {
    let world = app.world_mut();
    world
        .query::<&MouseLookState>()
        .single(world)
        .is_ok_and(MouseLookState::is_captured)
}

fn building_visible(app: &mut App) -> bool {
    let world = app.world_mut();
    world
        .query::<(&Name, &Children)>()
        .iter(world)
        .any(|(name, children)| {
            name.as_str() == "3 / floor slab"
                && children
                    .iter()
                    .any(|child| world.get::<Mesh3d>(child).is_some())
        })
}

fn speed_scale(app: &App, entity: Entity) -> f32 {
    app.world()
        .get::<CharacterSpeedScale>(entity)
        .unwrap()
        .factor
}

fn key(
    app: &mut App,
    window: Entity,
    key_code: KeyCode,
    logical: &'static str,
    state: ButtonState,
) {
    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key: Key::Character(logical.into()),
        state,
        text: None,
        repeat: false,
        window,
    });
}

fn teleport(app: &mut App, entity: Entity, feet: Vec3) {
    app.world_mut().entity_mut(entity).insert((
        Position(feet),
        Transform::from_translation(feet),
        LinearVelocity::ZERO,
    ));
}

#[test]
fn lan_round_replicates_preparation_movement_glue_result_and_replay() {
    let mut pair = LanPlay::connected();
    assert_eq!(status(&pair.host).role, Some(PvpRole::Catcher));
    assert_eq!(status(&pair.guest).role, Some(PvpRole::Hider));
    // 只有房主能开局。
    pair.guest
        .world_mut()
        .write_message(PvpMenuCommand::StartRound);
    pair.steps(3);
    assert_eq!(status(&pair.host).phase, PvpPhase::Lobby);

    pair.start();
    pair.until("only the hider captured input during preparation", |pair| {
        captured(&mut pair.guest) && !captured(&mut pair.host)
    });
    assert_eq!(status(&pair.host).seconds_left, PREPARE_SECONDS);
    assert_eq!(status(&pair.guest).glue_left, GLUE_USES as u8);
    let initial = snapshot(&mut pair.host);
    let catcher = player(&mut pair.host, PvpRole::Catcher);
    let hider = player(&mut pair.host, PvpRole::Hider);
    assert_eq!(
        pair.host.world().get::<RigidBody>(catcher),
        Some(&RigidBody::Kinematic)
    );
    key(
        &mut pair.host,
        pair.host_window,
        KeyCode::KeyW,
        "w",
        ButtonState::Pressed,
    );
    key(
        &mut pair.guest,
        pair.guest_window,
        KeyCode::KeyW,
        "w",
        ButtonState::Pressed,
    );
    pair.until(
        "the guest's W input moved the authoritative hider",
        |pair| {
            let current = snapshot(&mut pair.host);
            let index = PvpRole::Hider.index();
            current.poses[index].feet[2] < initial.poses[index].feet[2] - 0.10
        },
    );
    let stayed = snapshot(&mut pair.host).poses[PvpRole::Catcher.index()];
    assert_eq!(stayed.feet, initial.poses[PvpRole::Catcher.index()].feet);
    key(
        &mut pair.host,
        pair.host_window,
        KeyCode::KeyW,
        "w",
        ButtonState::Released,
    );
    key(
        &mut pair.guest,
        pair.guest_window,
        KeyCode::KeyW,
        "w",
        ButtonState::Released,
    );
    pair.steps(25);

    // 朝脚边投掷，验证真实键鼠、远端指令、建筑地面命中与本人的减速。
    pair.guest.world_mut().write_message(MouseMotion {
        delta: Vec2::Y * 800.0,
    });
    pair.steps(2);
    key(
        &mut pair.guest,
        pair.guest_window,
        KeyCode::KeyQ,
        "q",
        ButtonState::Pressed,
    );
    pair.until("the landed glue was replicated to the guest", |pair| {
        matches!(snapshot(&mut pair.guest).glue[0], GluePose::Patch { .. })
            && speed_scale(&pair.host, hider) < 1.0
    });
    assert_eq!(status(&pair.guest).glue_left, GLUE_USES as u8 - 1);
    let slowed = speed_scale(&pair.host, hider);
    let GluePose::Patch { point, .. } = snapshot(&mut pair.host).glue[0] else {
        panic!("The host must retain the replicated patch");
    };
    let old_catcher = catcher;
    key(
        &mut pair.guest,
        pair.guest_window,
        KeyCode::KeyQ,
        "q",
        ButtonState::Released,
    );

    pair.expire_clock();
    pair.until(
        "both players entered the chase and catcher captured input",
        |pair| {
            status(&pair.host).phase == PvpPhase::Chasing
                && status(&pair.guest).phase == PvpPhase::Chasing
                && captured(&mut pair.host)
        },
    );
    assert_eq!(status(&pair.host).seconds_left, CHASE_SECONDS);
    assert_eq!(
        pair.host.world().get::<RigidBody>(catcher),
        Some(&RigidBody::Dynamic)
    );
    // 让躲方离开落点，再让抓方踩入同一片胶水，避免两者在接触检验前相遇。
    teleport(
        &mut pair.host,
        hider,
        PvpRole::Hider.spawn() + Vec3::Z * 2.0,
    );
    teleport(
        &mut pair.host,
        catcher,
        Vec3::from_array(point) + Vec3::Y * 0.03,
    );
    pair.until(
        "hider recovered and catcher was slowed by the same patch",
        |pair| speed_scale(&pair.host, hider) == 1.0 && speed_scale(&pair.host, catcher) == slowed,
    );
    teleport(&mut pair.host, catcher, PvpRole::Catcher.spawn());
    pair.until("catcher recovered after leaving the patch", |pair| {
        speed_scale(&pair.host, catcher) == 1.0
    });
    pair.expire_clock();
    pair.until(
        "both applications declared the hider the timeout winner",
        |pair| {
            status(&pair.host).winner == Some(PvpRole::Hider)
                && status(&pair.guest).winner == Some(PvpRole::Hider)
        },
    );

    pair.host
        .world_mut()
        .write_message(PvpMenuCommand::SwapRoles);
    pair.until(
        "both players saw the selected roles for the rematch",
        |pair| {
            status(&pair.host).role == Some(PvpRole::Hider)
                && status(&pair.guest).role == Some(PvpRole::Catcher)
        },
    );
    pair.start();
    assert!(
        snapshot(&mut pair.guest)
            .glue
            .iter()
            .all(|glue| *glue == GluePose::Empty)
    );
    assert_eq!(status(&pair.guest).glue_left, GLUE_USES as u8);
    assert!(pair.host.world().get::<PvpRole>(old_catcher).is_none());

    pair.expire_clock();
    pair.until("the rematch enabled the guest catcher's input", |pair| {
        status(&pair.guest).phase == PvpPhase::Chasing && captured(&mut pair.guest)
    });
    let catcher = player(&mut pair.host, PvpRole::Catcher);
    let hider = player(&mut pair.host, PvpRole::Hider);
    let contact_point = PvpRole::Catcher.spawn();
    // 准备一个轻微重叠的物理接触，由正式碰撞管线而非距离探针判定抓到。
    teleport(&mut pair.host, catcher, contact_point);
    teleport(&mut pair.host, hider, contact_point - Vec3::Z * 0.45);
    pair.until("both applications declared the physical catch", |pair| {
        status(&pair.host).winner == Some(PvpRole::Catcher)
            && status(&pair.guest).winner == Some(PvpRole::Catcher)
    });
    pair.until(
        "the Blender building's upper-floor geometry spawned on both clients",
        |pair| building_visible(&mut pair.host) && building_visible(&mut pair.guest),
    );
}

#[test]
fn guest_walks_up_a_ramp_in_each_stairwell() {
    let mut pair = LanPlay::connected();
    pair.start();
    pair.until("the guest hider captured input", |pair| {
        captured(&mut pair.guest)
    });
    let hider = player(&mut pair.host, PvpRole::Hider);

    // 从一层坡脚开始，后续位移由远端步行输入和主机碰撞求解产生。
    for (stair, x, approach_z, target_z) in [
        ("the open stairs", -1.12, 3.55, -1.80),
        ("the enclosed stairs", 7.07, -0.85, -5.35),
    ] {
        teleport(&mut pair.host, hider, Vec3::new(x, 0.03, approach_z));
        pair.steps(10);
        key(
            &mut pair.guest,
            pair.guest_window,
            KeyCode::KeyW,
            "w",
            ButtonState::Pressed,
        );
        pair.until(stair, |pair| {
            let feet = pair.host.world().get::<Position>(hider).unwrap().0;
            feet.y > 1.55 && feet.z < target_z
        });
        key(
            &mut pair.guest,
            pair.guest_window,
            KeyCode::KeyW,
            "w",
            ButtonState::Released,
        );
        pair.steps(16);
    }
}

#[test]
fn guest_leave_interrupts_round_and_clears_gameplay_on_both_sides() {
    let mut pair = LanPlay::connected();
    pair.start();
    pair.guest.world_mut().write_message(PvpMenuCommand::Leave);
    pair.until(
        "host returned to its waiting room and guest returned to the menu",
        |pair| {
            app_state(&pair.host) == AppState::MainMenu
                && app_state(&pair.guest) == AppState::MainMenu
                && !status(&pair.host).connected
                && !status(&pair.guest).active
        },
    );
    let host = status(&pair.host);
    assert!(host.active && host.is_host);
    assert_eq!(host.phase, PvpPhase::Lobby);
    assert!(
        host.notice
            .as_deref()
            .is_some_and(|notice| notice.contains("disconnected"))
    );
    for app in [&mut pair.host, &mut pair.guest] {
        let world = app.world_mut();
        assert_eq!(world.query::<&Character>().iter(world).count(), 0);
    }
    let world = pair.guest.world_mut();
    assert_eq!(world.query::<&RoundSnapshot>().iter(world).count(), 0);
}
