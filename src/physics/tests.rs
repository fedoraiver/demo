//! 通过真实无窗口物理调度验证拾取遮挡、同批次占用和外部冲量。

use crate::character::character_body;
use crate::item_interaction::item_body;
use avian3d::prelude::*;
use bevy::{
    ecs::relationship::{Relationship, RelationshipTarget},
    prelude::*,
    time::TimeUpdateStrategy,
};
use std::time::Duration;

use crate::{
    character::{Character, CharacterIntent, CharacterMotion, CharacterPlugin},
    game_flow::{FixedGameplaySystems, configure_feature_order},
    item_interaction::{HeldBy, HeldTarget, HoldingItems, Item, ItemInteractionPlugin, Pickable},
    physics::{GamePhysicsPlugin, world_collision_layers},
    settings::PrototypeConfig,
};

/// 无窗口测试复用的有厚度地面；调用方的 Transform 表示地面顶面。
pub(crate) fn ground_body(_config: &PrototypeConfig) -> impl Bundle {
    (
        RigidBody::Static,
        Collider::compound(vec![(
            Vec3::NEG_Y * 0.5,
            Quat::IDENTITY,
            Collider::cuboid(200.0, 1.0, 200.0),
        )]),
        world_collision_layers(),
    )
}

/// 只安装时间、变换和玩法物理插件，不加载窗口、渲染器或完整场景。
fn test_app() -> App {
    let mut app = App::new();
    configure_feature_order(&mut app);
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        (GamePhysicsPlugin, CharacterPlugin, ItemInteractionPlugin),
    ))
    .insert_resource(Time::<Fixed>::from_hz(60.0))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        1.0 / 60.0,
    )));
    let config = app.world().resource::<PrototypeConfig>().clone();
    app.world_mut().spawn((
        ground_body(&config),
        Transform::from_xyz(0.0, config.ground_y, 0.0),
    ));
    // 手动 update 不经过 App::run，需先完成物理插件的资源初始化。
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn step(app: &mut App, count: usize) {
    for _ in 0..count {
        app.update();
    }
}

fn spawn_character(app: &mut App, position: Vec3) -> Entity {
    let config = app.world().resource::<PrototypeConfig>().clone();
    app.world_mut()
        .spawn((
            Character,
            CharacterIntent::default(),
            CharacterMotion::default(),
            character_body(&config),
            Transform::from_translation(position),
        ))
        .id()
}

fn spawn_item(app: &mut App, position: Vec3) -> Entity {
    let config = app.world().resource::<PrototypeConfig>().clone();
    app.world_mut()
        .spawn((
            Item,
            Pickable,
            item_body(&config),
            Transform::from_translation(position),
        ))
        .id()
}

fn request_pickup(app: &mut App, character: Entity) {
    app.world_mut()
        .get_mut::<CharacterIntent>(character)
        .unwrap()
        .interact_pending = true;
}

#[test]
fn body_wake_snapshot_requires_registered_motion_components() {
    use super::BodyWakeState;

    let mut world = World::new();
    let incomplete = world
        .spawn((
            Position(Vec3::Y),
            Rotation(Quat::IDENTITY),
            LinearVelocity(Vec3::ZERO),
            AngularVelocity(Vec3::ZERO),
        ))
        .id();
    assert!(world.try_query::<BodyWakeState>().is_none());

    let complete = world
        .spawn((
            Position(Vec3::new(2.0, 3.0, 4.0)),
            Rotation(Quat::IDENTITY),
            LinearVelocity(Vec3::X),
            AngularVelocity(Vec3::Y),
            SleepTimer::default(),
        ))
        .id();
    let mut snapshots = world.try_query::<BodyWakeState>().unwrap();
    assert!(snapshots.get(&world, incomplete).is_err());
    let body = snapshots.get(&world, complete).unwrap();
    assert_eq!(body.entity, complete);
    assert_eq!(body.position.0, Vec3::new(2.0, 3.0, 4.0));
    assert_eq!(body.linear_velocity.0, Vec3::X);
    assert_eq!(body.angular_velocity.0, Vec3::Y);
}

#[test]
fn only_gravity_edits_mark_gravity_changed() {
    let mut app = test_app();
    step(&mut app, 1);
    let initial_tick = app.world().resource_ref::<Gravity>().last_changed();

    // Avian 按资源的变更标记唤醒休眠岛，不能只比较步末的重力值。
    app.world_mut()
        .resource_mut::<PrototypeConfig>()
        .pickup_radius += 1.0;
    step(&mut app, 1);
    assert_eq!(
        app.world().resource_ref::<Gravity>().last_changed(),
        initial_tick
    );

    app.world_mut().resource_mut::<PrototypeConfig>().gravity = 5.0;
    step(&mut app, 1);
    assert_eq!(app.world().resource::<Gravity>().0, Vec3::NEG_Y * 5.0);
}

#[test]
fn wall_blocks_pickup_in_range_and_removing_wall_restores_pickup() {
    let mut app = test_app();
    let character = spawn_character(&mut app, Vec3::ZERO);
    let item = spawn_item(&mut app, Vec3::new(0.0, 0.3, -1.3));
    let wall = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(2.0, 2.0, 0.1),
            world_collision_layers(),
            Transform::from_xyz(0.0, 1.0, -0.7),
        ))
        .id();
    step(&mut app, 30);
    let distance = app
        .world()
        .get::<Position>(character)
        .unwrap()
        .0
        .distance(app.world().get::<Position>(item).unwrap().0);
    assert!(distance < app.world().resource::<PrototypeConfig>().pickup_radius);

    request_pickup(&mut app, character);
    step(&mut app, 1);
    assert!(app.world().get::<HeldBy>(item).is_none());
    assert!(app.world().get::<HeldTarget>(item).is_none());
    assert!(
        !app.world()
            .get::<CharacterIntent>(character)
            .unwrap()
            .interact_pending
    );

    // 使用相同角色、箱体和距离移除唯一阻挡，排除因范围或组件缺失造成的假通过。
    app.world_mut().despawn(wall);
    step(&mut app, 2);
    request_pickup(&mut app, character);
    step(&mut app, 1);
    assert_eq!(app.world().get::<HeldBy>(item).unwrap().get(), character);
    assert!(app.world().get::<HeldTarget>(item).is_some());
}

#[test]
fn simultaneous_pickups_reserve_nearest_box_and_use_available_alternative() {
    let mut app = test_app();
    let characters = [
        spawn_character(&mut app, Vec3::new(-0.7, 0.0, 0.0)),
        spawn_character(&mut app, Vec3::new(0.7, 0.0, 0.0)),
    ];
    let nearest = spawn_item(&mut app, Vec3::new(0.0, 0.3, -0.8));
    let alternative = spawn_item(&mut app, Vec3::new(0.0, 0.3, 0.9));
    step(&mut app, 30);

    // 两个请求在同一固定步消费，不能通过顺次帧请求绕开延迟命令的重复占用边界。
    for character in characters {
        let position = app.world().get::<Position>(character).unwrap().0;
        let nearest_distance = position.distance(app.world().get::<Position>(nearest).unwrap().0);
        let alternative_distance =
            position.distance(app.world().get::<Position>(alternative).unwrap().0);
        assert!(nearest_distance < alternative_distance);
        assert!(alternative_distance < app.world().resource::<PrototypeConfig>().pickup_radius);
        request_pickup(&mut app, character);
    }
    step(&mut app, 1);
    let nearest_holder = app.world().get::<HeldBy>(nearest).unwrap().get();
    let alternative_holder = app.world().get::<HeldBy>(alternative).unwrap().get();
    assert!(characters.contains(&nearest_holder));
    assert!(characters.contains(&alternative_holder));
    assert_ne!(nearest_holder, alternative_holder);
    let mut holding_count = 0;
    for character in characters {
        let held: Vec<_> = app
            .world()
            .get::<HoldingItems>(character)
            .map(|items| items.iter().collect())
            .unwrap_or_default();
        let expected = if character == nearest_holder {
            nearest
        } else {
            alternative
        };
        assert_eq!(held, vec![expected]);
        holding_count += held.len();
        assert!(
            !app.world()
                .get::<CharacterIntent>(character)
                .unwrap()
                .interact_pending
        );
    }
    // 只断言单箱最终有一个 HeldBy 会掩盖“先拾取再被第二个命令覆盖”；备用箱能排除该假通过。
    assert_eq!(holding_count, 2);
    for item in [nearest, alternative] {
        assert!(app.world().get::<RigidBody>(item).is_none());
        let proxy = app
            .world()
            .get::<crate::item_interaction::ItemCollider>(item)
            .and_then(crate::item_interaction::ItemCollider::get)
            .unwrap();
        assert_eq!(
            app.world().get::<ColliderOf>(proxy).unwrap().body,
            app.world().get::<HeldBy>(item).unwrap().get()
        );
        assert!(app.world().get::<ColliderDisabled>(item).is_some());
    }
}

/// 在控制施力之后施加一次外部冲量，后续步骤仍由正常刹车和碰撞处理。
fn push_once(
    config: Res<PrototypeConfig>,
    mut pushed: Local<bool>,
    mut characters: Query<Forces, With<Character>>,
) {
    if *pushed {
        return;
    }
    let mut character = characters.single_mut().unwrap();
    character.apply_linear_impulse(Vec3::X * config.character_mass * 4.0);
    *pushed = true;
}

#[test]
fn external_impulse_moves_character_before_active_braking_stops_it() {
    let mut app = test_app();
    let character = spawn_character(&mut app, Vec3::ZERO);
    step(&mut app, 30);
    assert!(
        app.world()
            .get::<CharacterMotion>(character)
            .unwrap()
            .grounded
    );
    let start = app.world().get::<Position>(character).unwrap().0;
    app.add_systems(FixedUpdate, push_once.after(FixedGameplaySystems::Target));

    step(&mut app, 1);
    let first_position = app.world().get::<Position>(character).unwrap().0;
    let first_velocity = app.world().get::<LinearVelocity>(character).unwrap().x;
    assert!(first_position.x - start.x > 0.04, "{first_position:?}");
    assert!(first_velocity > 3.0, "{first_velocity}");
    step(&mut app, 1);
    let second_position = app.world().get::<Position>(character).unwrap().0;
    let second_velocity = app.world().get::<LinearVelocity>(character).unwrap().x;
    assert!(second_position.x > first_position.x);
    assert!(second_velocity > 0.0 && second_velocity < first_velocity);

    step(&mut app, 12);
    assert!(
        app.world()
            .get::<LinearVelocity>(character)
            .unwrap()
            .0
            .xz()
            .length()
            < 0.05
    );
    let stopped = app.world().get::<Position>(character).unwrap().0;
    step(&mut app, 10);
    assert!((app.world().get::<Position>(character).unwrap().x - stopped.x).abs() < 0.01);
}

/// 浮空与零重力隔离地面刹车；推测距离仅保留 1mm，用于稳定扫掠抵达后的真实接触。
fn thin_wall_ccd_app(yaw: f32) -> (App, Entity, Vec3) {
    let mut app = test_app();
    app.world_mut().resource_mut::<PrototypeConfig>().gravity = 0.0;
    let rotation = Quat::from_rotation_y(yaw);
    let direction = rotation * Vec3::NEG_Z;
    let character = spawn_character(&mut app, Vec3::Y);
    app.world_mut()
        .get_mut::<Transform>(character)
        .unwrap()
        .rotation = rotation;
    app.world_mut()
        .entity_mut(character)
        .insert(SpeculativeCcd::new(0.001));
    step(&mut app, 1);
    assert!(
        app.world()
            .get::<Rotation>(character)
            .unwrap()
            .0
            .abs_diff_eq(rotation, 1e-4)
    );
    (app, character, direction)
}

/// 已有高速步先建立预测邻域，再加入薄墙；不手动搬动角色以免清掉扩展后的 AABB。
fn add_thin_wall_after_high_speed_step(
    app: &mut App,
    character: Entity,
    direction: Vec3,
    body: RigidBody,
) -> Vec3 {
    let before = app.world().get::<Position>(character).unwrap().0;
    step(app, 1);
    let start = app.world().get::<Position>(character).unwrap().0;
    assert!(((start - before).dot(direction) - 4.0).abs() < 0.01);
    let rotation = app.world().get::<Rotation>(character).unwrap().0;
    let wall_position = start + direction * 2.0 + Vec3::Y;
    // 纯物理 fixture 不注册 BSN 所依赖的资产服务，使用 Bundle 隔离扫掠与薄墙接触。
    app.world_mut().spawn((
        Name::new("CCD regression thin wall"),
        body,
        // 动态对照仍保持墙体原位，只改变 CCD 必须纳入的刚体类别。
        LockedAxes::ALL_LOCKED,
        Collider::cuboid(6.0, 4.0, 0.04),
        world_collision_layers(),
        SpeculativeCcd::new(0.001),
        // 新墙在高速物理步开始前已有完整模拟姿态，不依赖首次变换传播初始化它。
        Position(wall_position),
        Rotation(rotation),
        Transform::from_translation(wall_position).with_rotation(rotation),
    ));
    start
}

#[test]
fn character_ccd_blocks_high_speed_velocity_and_impulses_at_different_yaws() {
    const SPEED: f32 = 240.0;
    for yaw in [0.0, 0.45, std::f32::consts::FRAC_PI_2, -1.1, 3.0] {
        for use_impulse in [false, true] {
            let (mut app, character, direction) = thin_wall_ccd_app(yaw);
            if use_impulse {
                // 冲量在正常控制施力之后进入同一个物理步，不通过手动搬动角色模拟撞墙。
                app.add_systems(
                    FixedUpdate,
                    (move |mut pushed: Local<bool>,
                           mut characters: Query<(Forces, &ComputedMass), With<Character>>| {
                        if *pushed {
                            return;
                        }
                        let (mut character, mass) = characters.single_mut().unwrap();
                        character.apply_linear_impulse(direction * mass.value() * SPEED);
                        *pushed = true;
                    })
                    .after(FixedGameplaySystems::Target),
                );
            } else {
                app.world_mut()
                    .entity_mut(character)
                    .insert(LinearVelocity(direction * SPEED));
            }
            let start = add_thin_wall_after_high_speed_step(
                &mut app,
                character,
                direction,
                RigidBody::Static,
            );
            let radius = app.world().resource::<PrototypeConfig>().character_radius;
            for frame in 0..12 {
                step(&mut app, 1);
                let position = app.world().get::<Position>(character).unwrap().0;
                let velocity = app.world().get::<LinearVelocity>(character).unwrap().0;
                let travel = (position - start).dot(direction);
                assert!(position.is_finite() && velocity.is_finite());
                // 每帧检查胶囊前缘，而非只看最终位置，避免穿墙后被其他接触拉回的假通过。
                assert!(
                    travel + radius <= 2.0 - 0.02 + 0.03,
                    "yaw={yaw}, impulse={use_impulse}, frame={frame}, position={position:?}, velocity={velocity:?}"
                );
                if frame == 0 {
                    assert!(
                        travel > 0.5,
                        "High-speed motion must reach the wall: {position:?}"
                    );
                }
            }
            let velocity = app.world().get::<LinearVelocity>(character).unwrap().0;
            assert!(
                velocity.dot(direction).abs() < 0.2,
                "yaw={yaw}, impulse={use_impulse}, velocity={velocity:?}"
            );
        }
    }

    // 1mm 推测接触不能阻挡每步 4m 的位移；同一 fixture 禁用 CCD 后必须穿墙。
    let (mut app, character, direction) = thin_wall_ccd_app(0.0);
    app.world_mut()
        .entity_mut(character)
        .insert(LinearVelocity(direction * SPEED));
    let start =
        add_thin_wall_after_high_speed_step(&mut app, character, direction, RigidBody::Static);
    // 新版 Avian 无组件时也启用自动 CCD，必须显式清空过滤掩码才能构造无保护对照。
    app.world_mut()
        .entity_mut(character)
        .insert(SweptCcd::default().with_filter(CcdFilter::NONE));
    step(&mut app, 1);
    let position = app.world().get::<Position>(character).unwrap().0;
    assert!((position - start).dot(direction) > 2.5, "{position:?}");
}

#[test]
fn character_ccd_keeps_dynamic_body_protection_after_plugin_upgrade() {
    for dynamic_ccd in [true, false] {
        let (mut app, character, direction) = thin_wall_ccd_app(0.45);
        if !dynamic_ccd {
            // 默认扫静态几何，漏掉动态物体；此对照确保真实命中依赖动态过滤位。
            app.world_mut()
                .entity_mut(character)
                .insert(SweptCcd::default());
        }
        app.world_mut()
            .entity_mut(character)
            .insert(LinearVelocity(direction * 240.0));
        let start =
            add_thin_wall_after_high_speed_step(&mut app, character, direction, RigidBody::Dynamic);
        let radius = app.world().resource::<PrototypeConfig>().character_radius;
        for frame in 0..12 {
            step(&mut app, 1);
            let position = app.world().get::<Position>(character).unwrap().0;
            let travel = (position - start).dot(direction);
            if dynamic_ccd {
                assert!(
                    travel + radius <= 2.0 - 0.02 + 0.03,
                    "Dynamic-body CCD must block the thin wall in every frame: frame={frame}, position={position:?}"
                );
                if frame == 0 {
                    assert!(travel > 0.5, "The character must reach the wall");
                }
            } else {
                assert!(travel > 2.5, "The unprotected control must cross the wall");
                break;
            }
        }
    }
}

#[test]
fn approaching_fast_dynamic_bodies_keep_their_order_with_predictive_neighbors() {
    const SPEED: f32 = 120.0;
    for character_first in [true, false] {
        for predictive_neighbors in [true, false] {
            let mut app = test_app();
            let distance_per_step = SPEED / 60.0;
            let initial_offset = 1.9 * distance_per_step;
            app.world_mut().resource_mut::<PrototypeConfig>().gravity = 0.0;
            let config = app.world().resource::<PrototypeConfig>().clone();
            let left = if character_first {
                spawn_character(
                    &mut app,
                    Vec3::new(-initial_offset, 4.0 - config.character_height * 0.5, 0.0),
                )
            } else {
                spawn_item(&mut app, Vec3::new(-initial_offset, 4.0, 0.0))
            };
            let right = spawn_item(&mut app, Vec3::new(initial_offset, 4.0, 0.0));
            // 先初始化真实物理姿态；之后每次 app.update 返回即检查，不补跑求解器。
            step(&mut app, 1);
            if !predictive_neighbors {
                // 保留双方的动态扫掠，只移除预测邻域；交会点不落在任一对方起点的 AABB 内。
                app.world_mut().entity_mut(left).remove::<SpeculativeCcd>();
                app.world_mut().entity_mut(right).remove::<SpeculativeCcd>();
            }
            app.world_mut()
                .entity_mut(left)
                .insert(LinearVelocity(Vec3::X * SPEED));
            app.world_mut()
                .entity_mut(right)
                .insert(LinearVelocity(Vec3::NEG_X * SPEED));
            let left_extent = if character_first {
                config.character_radius
            } else {
                config.item_half_height
            };
            let minimum_separation = left_extent + config.item_half_height;
            // Avian 在物理步结束时更新下一步的预测邻域；首个高速步尚未交会，仍立即核对其位姿。
            step(&mut app, 1);
            let left_position = app.world().get::<Position>(left).unwrap().0;
            let right_position = app.world().get::<Position>(right).unwrap().0;
            assert!((left_position.x + initial_offset - distance_per_step).abs() < 0.01);
            assert!((right_position.x - initial_offset + distance_per_step).abs() < 0.01);
            assert!(right_position.x - left_position.x >= minimum_separation);
            for frame in 0..12 {
                step(&mut app, 1);
                let left_position = app.world().get::<Position>(left).unwrap().0;
                let right_position = app.world().get::<Position>(right).unwrap().0;
                let separation = right_position.x - left_position.x;
                if predictive_neighbors {
                    assert!(
                        separation >= minimum_separation - 0.03,
                        "Approaching dynamic bodies must remain separated without changing order: character={character_first}, frame={frame}, left={left_position:?}, right={right_position:?}"
                    );
                    if frame == 0 {
                        let left_velocity = app.world().get::<LinearVelocity>(left).unwrap().x;
                        let right_velocity = app.world().get::<LinearVelocity>(right).unwrap().x;
                        assert!(
                            right_velocity - left_velocity > -SPEED,
                            "Contact must change the approaching relative velocity"
                        );
                    }
                } else {
                    assert!(
                        separation < 0.0,
                        "The control must expose crossing paths without predictive neighbors: character={character_first}, left={left_position:?}, right={right_position:?}"
                    );
                    break;
                }
            }
        }
    }
}
