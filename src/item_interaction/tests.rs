//! 物品交互、共享刚体持握、连续转向与音效反馈的无窗口回归。

use super::*;

fn capture_carry_logs(run: impl FnOnce()) -> String {
    use bevy::log::{tracing, tracing_subscriber};
    use std::{fs, path::PathBuf};

    let directory = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("../../tmp/carry-log-tests");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join(format!("{}.log", uuid::Uuid::new_v4()));
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .with_writer(fs::File::create_new(&path).unwrap())
        .finish();
    tracing::subscriber::with_default(subscriber, run);
    let logs = fs::read_to_string(&path).unwrap();
    fs::remove_file(path).unwrap();
    logs
}

mod attachment_tests {
    //! 通过真实交互和无窗口物理步检查组合持握的装卸、质量与异常关系生命周期。

    use super::*;
    use crate::character::character_body;
    use crate::item_interaction::{item_body, lifecycle::ReleaseHeldItem};
    use crate::{
        character::{Character, CharacterIntent, CharacterMotion, CharacterPlugin},
        game_flow::configure_feature_order,
        physics::{GamePhysicsPlugin, ground_body, item_collision_layers, world_collision_layers},
        settings::PrototypeConfig,
    };
    use avian3d::prelude::*;
    use bevy::{
        ecs::{relationship::Relationship, system::RunSystemOnce},
        time::TimeUpdateStrategy,
    };

    fn app() -> App {
        let mut app = App::new();
        configure_feature_order(&mut app);
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            (GamePhysicsPlugin, CharacterPlugin, ItemInteractionPlugin),
        ))
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
        let config = app.world().resource::<PrototypeConfig>().clone();
        app.world_mut()
            .spawn((ground_body(&config), Transform::IDENTITY));
        app.finish();
        app.cleanup();
        app.update();
        app
    }

    fn actors(app: &mut App) -> (Entity, Entity) {
        let config = app.world().resource::<PrototypeConfig>().clone();
        let holder = app
            .world_mut()
            .spawn((
                Character,
                CharacterIntent::default(),
                CharacterMotion::default(),
                Transform::IDENTITY,
                character_body(&config),
            ))
            .id();
        let item = app
            .world_mut()
            .spawn((
                Item,
                Pickable,
                CarryGrip {
                    offset: Vec3::new(0.0, 1.3, -0.48),
                },
                Transform::from_xyz(0.0, 0.3, -1.1),
                item_body(&config),
            ))
            .id();
        (holder, item)
    }

    fn steps(app: &mut App, count: usize) {
        for _ in 0..count {
            app.update();
        }
    }

    fn pick_up(app: &mut App, holder: Entity) {
        app.world_mut()
            .get_mut::<CharacterIntent>(holder)
            .unwrap()
            .interact_pending = true;
        app.update();
    }

    #[test]
    fn pickup_aligns_without_teleporting_and_release_restores_the_original_mass() {
        let mut app = app();
        #[derive(Resource)]
        struct ReservedProxy {
            entity: Entity,
        }
        app.world_mut().spawn((
            Name::new("Record reserved held item proxy"),
            Observer::new(
                |event: On<Add<HeldAttachment>>,
                 attachments: Query<(&HeldAttachment, &ItemCollider)>,
                 names: Query<&Name>,
                 mut commands: Commands| {
                    let (attachment, item_collider) = attachments.get(event.entity).unwrap();
                    let proxy = item_collider.get().unwrap();
                    assert!(attachment.pending);
                    assert_eq!(
                        names.get(proxy).unwrap().as_str(),
                        "Held item collision proxy"
                    );
                    commands.insert_resource(ReservedProxy { entity: proxy });
                },
            ),
        ));
        let (holder, item) = actors(&mut app);
        steps(&mut app, 30);
        let before = app.world().get::<Position>(item).unwrap().0;
        let mass_before = app.world().get::<ComputedMass>(holder).unwrap().value();
        pick_up(&mut app, holder);
        let after = app.world().get::<Position>(item).unwrap().0;
        assert!(
            before.distance(after) < 0.12,
            "Pickup skipped its alignment path"
        );
        assert!(app.world().get::<RigidBody>(item).is_none());
        let proxy = app
            .world()
            .get::<ItemCollider>(item)
            .and_then(ItemCollider::get)
            .unwrap();
        assert_eq!(app.world().resource::<ReservedProxy>().entity, proxy);
        assert_eq!(
            app.world().get::<Name>(proxy).unwrap().as_str(),
            "Held item collision proxy"
        );
        assert_eq!(app.world().get::<ColliderOf>(proxy).unwrap().body, holder);
        assert!(app.world().get::<ColliderDisabled>(item).is_some());
        assert!(app.world().get::<ChildOf>(item).is_none());
        assert!(
            (app.world().get::<ComputedMass>(holder).unwrap().value() - mass_before - 3.0).abs()
                < 0.001
        );

        steps(&mut app, 60);
        let relative = app.world().get::<Rotation>(holder).unwrap().0.inverse()
            * (app.world().get::<Position>(item).unwrap().0
                - app.world().get::<Position>(holder).unwrap().0);
        assert!(relative.abs_diff_eq(Vec3::new(0.0, 1.3, -0.48), 0.001));
        pick_up(&mut app, holder);
        assert!(app.world().get::<HeldBy>(item).is_none());
        assert!(app.world().get_entity(proxy).is_err());
        assert!(app.world().get::<ColliderDisabled>(item).is_none());
        assert_eq!(
            app.world().get::<RigidBody>(item),
            Some(&RigidBody::Dynamic)
        );
        assert_eq!(app.world().get::<ColliderOf>(item).unwrap().body, item);
        assert!(
            (app.world().get::<ComputedMass>(holder).unwrap().value() - mass_before).abs() < 0.001
        );
    }

    #[test]
    fn ceiling_blocking_grip_alignment_releases_the_box_after_waiting() {
        let mut app = app();
        let (holder, item) = actors(&mut app);
        let ceiling = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(2.0, 0.1, 1.2),
                world_collision_layers(),
                Transform::from_xyz(0.0, 0.88, -1.15),
            ))
            .id();
        steps(&mut app, 30);
        let mass_before = app.world().get::<Mass>(holder).unwrap().0;
        let height_before = app.world().get::<Position>(item).unwrap().0.y;

        // 天花板在拾取视线上方，只阻挡箱体向上对齐的路径。
        pick_up(&mut app, holder);
        let proxy = app
            .world()
            .get::<ItemCollider>(item)
            .unwrap()
            .get()
            .unwrap();
        steps(&mut app, 8);
        let world = app.world();
        assert_eq!(world.get::<HeldBy>(item).unwrap().get(), holder);
        let box_height = world.get::<Position>(item).unwrap().0.y;
        assert!(box_height > height_before + 0.05);
        assert!(
            box_height < 0.55,
            "The box entered the ceiling: {box_height}"
        );

        steps(&mut app, 30);
        let world = app.world();
        assert!(world.get::<HeldBy>(item).is_none());
        assert!(world.get::<HeldTarget>(item).is_none());
        assert!(world.get_entity(proxy).is_err());
        assert_eq!(world.get::<RigidBody>(item), Some(&RigidBody::Dynamic));
        assert_eq!(world.get::<ColliderOf>(item).unwrap().body, item);
        assert_eq!(world.get::<Mass>(holder).unwrap().0, mass_before);

        app.world_mut().despawn(ceiling);
        steps(&mut app, 2);
        pick_up(&mut app, holder);
        steps(&mut app, 60);
        let world = app.world();
        assert_eq!(world.get::<HeldBy>(item).unwrap().get(), holder);
        let relative_height =
            world.get::<Position>(item).unwrap().0.y - world.get::<Position>(holder).unwrap().0.y;
        assert!((relative_height - 1.3).abs() < 0.01);
    }

    #[test]
    fn removing_the_character_role_releases_the_box_from_a_live_holder() {
        let mut app = app();
        let (holder, item) = actors(&mut app);
        steps(&mut app, 30);
        let mass_before = app.world().get::<Mass>(holder).unwrap().0;
        pick_up(&mut app, holder);
        steps(&mut app, 60);
        let proxy = app
            .world()
            .get::<ItemCollider>(item)
            .unwrap()
            .get()
            .unwrap();
        assert_eq!(app.world().get::<HeldBy>(item).unwrap().get(), holder);

        // 只移除角色标记，保留实体和已有关系，让固定步负责清理失效持有者。
        app.world_mut().entity_mut(holder).remove::<Character>();
        assert_eq!(app.world().get::<HeldBy>(item).unwrap().get(), holder);
        steps(&mut app, 1);

        let world = app.world();
        assert!(world.get::<HeldBy>(item).is_none());
        assert!(world.get::<HeldTarget>(item).is_none());
        assert!(world.get::<HoldingItems>(holder).is_none());
        assert!(world.get_entity(proxy).is_err());
        assert_eq!(world.get::<RigidBody>(item), Some(&RigidBody::Dynamic));
        assert_eq!(world.get::<ColliderOf>(item).unwrap().body, item);
        assert_eq!(world.get::<Mass>(holder).unwrap().0, mass_before);
    }

    #[test]
    fn attachment_waits_for_the_holder_mass_before_registering_shared_collision() {
        let mut app = app();
        let (holder, item) = actors(&mut app);
        steps(&mut app, 30);
        let base_mass = *app.world().get::<Mass>(holder).unwrap();
        app.world_mut().entity_mut(holder).remove::<Mass>();

        // 持有关系先建立，缺少人物质量时暂不向共享刚体登记碰撞代理。
        pick_up(&mut app, holder);
        let world = app.world();
        assert_eq!(world.get::<HeldBy>(item).unwrap().get(), holder);
        let proxy = world.get::<ItemCollider>(item).unwrap().get().unwrap();
        assert!(world.get::<ColliderOf>(proxy).is_none());
        assert!(world.get::<ColliderDisabled>(item).is_some());

        app.world_mut().entity_mut(holder).insert(base_mass);
        app.update();
        let world = app.world();
        assert_eq!(world.get::<ColliderOf>(proxy).unwrap().body, holder);
        assert_eq!(world.get::<Mass>(holder).unwrap().0, base_mass.0 + 3.0);
        pick_up(&mut app, holder);
        let world = app.world();
        assert_eq!(world.get::<Mass>(holder).unwrap().0, base_mass.0);
        assert!(world.get_entity(proxy).is_err());
        assert_eq!(world.get::<ColliderOf>(item).unwrap().body, item);
    }

    #[test]
    fn incomplete_holder_pose_defers_held_alignment_and_physics_sync() {
        let mut app = app();
        let (holder, item) = actors(&mut app);
        steps(&mut app, 30);
        pick_up(&mut app, holder);
        steps(&mut app, 60);

        let world = app.world_mut();
        let holder_position = *world.get::<Position>(holder).unwrap();
        let held_position = *world.get::<Position>(item).unwrap();
        let held_pose = world.get::<HeldAttachment>(item).unwrap().local_pose;
        let proxy = world.get::<ItemCollider>(item).unwrap().get().unwrap();
        world.get_mut::<CarryGrip>(item).unwrap().offset.y += 0.25;
        world.entity_mut(holder).remove::<Position>();

        // 持有者姿态暂缺时，两项同步保留箱体和代理的最后有效位置。
        world.run_system_once(align_attachments).unwrap();
        world.run_system_once(sync_held_physics).unwrap();
        assert_eq!(
            world.get::<HeldAttachment>(item).unwrap().local_pose,
            held_pose
        );
        assert_eq!(world.get::<Position>(item), Some(&held_position));
        assert_eq!(world.get::<Position>(proxy), Some(&held_position));

        world.entity_mut(holder).insert(holder_position);
        app.update();
        let world = app.world();
        let aligned = world.get::<HeldAttachment>(item).unwrap().local_pose;
        assert!(aligned.translation.y > held_pose.translation.y);
        assert_eq!(world.get::<Position>(item), world.get::<Position>(proxy));
    }

    #[test]
    fn physics_sync_skips_a_proxy_that_has_lost_its_carry_marker() {
        let mut app = app();
        let (holder, item) = actors(&mut app);
        steps(&mut app, 30);
        pick_up(&mut app, holder);
        steps(&mut app, 60);

        let world = app.world_mut();
        let proxy = world.get::<ItemCollider>(item).unwrap().get().unwrap();
        let before = *world.get::<Position>(proxy).unwrap();
        world.entity_mut(proxy).remove::<HeldCollisionProxy>();
        let movement = Vec3::X * 0.25;
        world.get_mut::<Position>(holder).unwrap().0 += movement;
        // 零固定步呈现仍可同步业务箱，已失去代理身份的碰撞体留给固定步清理。
        world.run_system_once(sync_held_physics).unwrap();
        assert_eq!(world.get::<Position>(proxy), Some(&before));
        assert!(
            world
                .get::<Position>(item)
                .unwrap()
                .0
                .abs_diff_eq(before.0 + movement, 0.0001)
        );

        app.update();
        let world = app.world();
        assert!(world.get::<HeldBy>(item).is_none());
        assert!(world.get_entity(proxy).is_err());
        assert_eq!(world.get::<ColliderOf>(item).unwrap().body, item);
    }

    #[test]
    fn release_request_is_consumed_when_the_held_body_has_no_motion_snapshot() {
        let mut app = app();
        let (holder, item) = actors(&mut app);
        steps(&mut app, 30);
        pick_up(&mut app, holder);
        steps(&mut app, 60);

        let world = app.world_mut();
        let proxy = world.get::<ItemCollider>(item).unwrap().get().unwrap();
        let velocity = *world.get::<LinearVelocity>(item).unwrap();
        world.entity_mut(item).remove::<LinearVelocity>();
        world
            .get_mut::<CharacterIntent>(holder)
            .unwrap()
            .interact_pending = true;
        world.run_system_once(handle_interaction).unwrap();
        assert!(
            !world
                .get::<CharacterIntent>(holder)
                .unwrap()
                .interact_pending
        );
        assert_eq!(world.get::<HeldBy>(item).unwrap().get(), holder);
        assert_eq!(world.get::<ColliderOf>(proxy).unwrap().body, holder);

        world.entity_mut(item).insert(velocity);
        app.update();
        assert!(app.world().get::<HeldBy>(item).is_some());
        pick_up(&mut app, holder);
        assert!(app.world().get::<HeldBy>(item).is_none());
        assert!(app.world().get_entity(proxy).is_err());
    }

    #[test]
    fn unloading_preserves_the_supplied_safe_world_pose_and_motion() {
        let mut app = app();
        let (holder, item) = actors(&mut app);
        steps(&mut app, 30);
        pick_up(&mut app, holder);
        steps(&mut app, 60);
        let pose = Transform::from_translation(app.world().get::<Position>(item).unwrap().0)
            .with_rotation(app.world().get::<Rotation>(item).unwrap().0);
        let linear = Vec3::new(2.0, -0.25, 1.0);
        let angular = Vec3::new(0.0, 0.8, 0.0);
        // 只执行卸载命令核对瞬间快照。重复请求不能用较晚的值覆盖首次释放。
        let mut schedule = Schedule::default();
        schedule.add_systems(move |mut commands: Commands| {
            commands.queue(ReleaseHeldItem {
                item,
                pose,
                linear_velocity: linear,
                angular_velocity: angular,
                reason: "turn_collision",
            });
            commands.queue(ReleaseHeldItem {
                item,
                pose: Transform::IDENTITY,
                linear_velocity: Vec3::ZERO,
                angular_velocity: Vec3::ZERO,
                reason: "interact_action_release",
            });
        });
        schedule.run(app.world_mut());
        let world = app.world();
        assert_eq!(world.get::<Position>(item).unwrap().0, pose.translation);
        assert_eq!(world.get::<Rotation>(item).unwrap().0, pose.rotation);
        assert_eq!(*world.get::<Transform>(item).unwrap(), pose);
        assert_eq!(world.get::<LinearVelocity>(item).unwrap().0, linear);
        assert_eq!(world.get::<AngularVelocity>(item).unwrap().0, angular);
        assert_eq!(world.get::<Mass>(holder).unwrap().0, 75.0);
        assert_eq!(
            world.get::<CollisionLayers>(item),
            Some(&item_collision_layers())
        );
        assert!(world.get::<HeldAttachment>(item).is_none());
        assert_eq!(world.get::<RigidBody>(item), Some(&RigidBody::Dynamic));
        assert_eq!(world.get::<ColliderOf>(item).unwrap().body, item);
    }

    #[test]
    fn detached_relationship_and_holder_destruction_leave_a_free_independent_box() {
        for despawn_holder in [false, true] {
            let mut app = app();
            let (holder, item) = actors(&mut app);
            steps(&mut app, 30);
            pick_up(&mut app, holder);
            steps(&mut app, 60);
            let proxy = app
                .world()
                .get::<ItemCollider>(item)
                .and_then(ItemCollider::get)
                .unwrap();
            let unrelated_character = app.world_mut().spawn(Character).id();
            app.world_mut().despawn(unrelated_character);
            assert_eq!(app.world().get::<ColliderOf>(proxy).unwrap().body, holder);
            if despawn_holder {
                app.world_mut().despawn(holder);
            } else {
                app.world_mut().entity_mut(item).remove::<HeldBy>();
            }
            app.update();
            let world = app.world();
            assert!(
                world.get_entity(item).is_ok(),
                "A business box must outlive its holder"
            );
            assert!(world.get::<HeldAttachment>(item).is_none());
            assert!(world.get::<HeldTarget>(item).is_none());
            assert!(world.get_entity(proxy).is_err());
            assert_eq!(world.get::<RigidBody>(item), Some(&RigidBody::Dynamic));
            assert_eq!(world.get::<ColliderOf>(item).unwrap().body, item);
            if !despawn_holder {
                assert_eq!(world.get::<Mass>(holder).unwrap().0, 75.0);
            }
            let before = world.get::<Position>(item).unwrap().0;
            steps(&mut app, 30);
            assert!(app.world().get::<Position>(item).unwrap().y < before.y - 0.5);
        }
    }

    #[test]
    fn held_item_destruction_restores_holder_mass_and_collider_inventory() {
        let mut app = app();
        app.edit_schedule(FixedUpdate, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        let (holder, item) = actors(&mut app);
        steps(&mut app, 30);
        let pickup = capture_carry_logs(|| pick_up(&mut app, holder));
        assert!(
            pickup.contains("reason=\"interact_action_pickup\""),
            "{pickup}"
        );
        assert!(
            pickup.contains("reason=\"carry_attachment_ready\""),
            "{pickup}"
        );
        assert!(pickup.contains("body_mass=78"), "{pickup}");
        steps(&mut app, 60);
        assert_eq!(app.world().get::<Mass>(holder).unwrap().0, 78.0);
        let proxy = app
            .world()
            .get::<ItemCollider>(item)
            .and_then(ItemCollider::get)
            .unwrap();
        // 释放排队后，若箱体先被销毁，旧请求不得重新建立刚体或妨碍清理。
        let mut schedule = Schedule::default();
        schedule.add_systems(move |mut commands: Commands| {
            commands.entity(item).despawn();
            commands.queue(ReleaseHeldItem {
                item,
                pose: Transform::IDENTITY,
                linear_velocity: Vec3::ZERO,
                angular_velocity: Vec3::ZERO,
                reason: "interact_action_release",
            });
        });
        schedule.run(app.world_mut());
        let cleanup = capture_carry_logs(|| app.update());
        assert!(
            cleanup.contains("reason=\"held_item_missing\""),
            "{cleanup}"
        );
        let world = app.world();
        assert!(world.get_entity(item).is_err());
        assert!(world.get_entity(proxy).is_err());
        assert_eq!(world.get::<Mass>(holder).unwrap().0, 75.0);
        assert!((world.get::<ComputedMass>(holder).unwrap().value() - 75.0).abs() < 0.001);
        assert!(
            !world
                .get::<RigidBodyColliders>(holder)
                .unwrap()
                .iter()
                .any(|entity| entity == proxy)
        );
        app.update();
        assert_eq!(app.world().get::<Mass>(holder).unwrap().0, 75.0);
    }

    #[test]
    fn replacement_pickup_in_the_same_step_does_not_retain_the_destroyed_item_mass() {
        let mut app = app();
        let (holder, first) = actors(&mut app);
        steps(&mut app, 30);
        let base = app.world().get::<Mass>(holder).unwrap().0;
        pick_up(&mut app, holder);
        steps(&mut app, 60);
        let old_proxy = app
            .world()
            .get::<ItemCollider>(first)
            .unwrap()
            .get()
            .unwrap();

        let mut config = app.world().resource::<PrototypeConfig>().clone();
        config.item_mass = 5.0;
        let replacement = app
            .world_mut()
            .spawn((
                Item,
                Pickable,
                Transform::from_xyz(1.1, 0.3, 0.0),
                item_body(&config),
            ))
            .id();
        steps(&mut app, 30);
        let replacement_mass = app.world().get::<Mass>(replacement).unwrap().0;

        // 原箱销毁和新拾取之间没有固定步，旧代理回收与新挂接在同一步提交。
        app.world_mut().despawn(first);
        pick_up(&mut app, holder);
        let world = app.world();
        assert_eq!(world.get::<HeldBy>(replacement).unwrap().get(), holder);
        assert!(world.get_entity(old_proxy).is_err());
        assert_eq!(
            world.get::<Mass>(holder).unwrap().0,
            base + replacement_mass
        );
        assert!(
            (world.get::<ComputedMass>(holder).unwrap().value() - base - replacement_mass).abs()
                < 0.001
        );
        let new_proxy = world
            .get::<ItemCollider>(replacement)
            .unwrap()
            .get()
            .unwrap();
        assert_eq!(world.get::<ColliderOf>(new_proxy).unwrap().body, holder);

        pick_up(&mut app, holder);
        let world = app.world();
        assert_eq!(world.get::<Mass>(holder).unwrap().0, base);
        assert!(world.get_entity(new_proxy).is_err());
        assert_eq!(
            world.get::<ColliderOf>(replacement).unwrap().body,
            replacement
        );
    }

    #[test]
    fn orphaned_target_without_an_attachment_restores_a_free_body() {
        let mut app = app();
        let (holder, item) = actors(&mut app);
        steps(&mut app, 30);
        pick_up(&mut app, holder);
        assert!(app.world().get::<ColliderDisabled>(item).is_some());
        // 外部移除挂接记录后，残留目标仍须解除，不能使原物品继续失去碰撞。
        app.world_mut()
            .entity_mut(item)
            .remove::<(HeldBy, HeldAttachment)>();
        assert!(app.world().get::<HeldTarget>(item).is_some());
        app.update();
        let world = app.world();
        assert!(world.get::<HeldTarget>(item).is_none());
        assert!(world.get::<ColliderDisabled>(item).is_none());
        assert_eq!(world.get::<RigidBody>(item), Some(&RigidBody::Dynamic));
        assert_eq!(world.get::<ColliderOf>(item).unwrap().body, item);
    }

    #[test]
    fn collision_relation_rebinding_updates_both_endpoints_and_replaces_the_previous_proxy() {
        let mut world = World::new();
        let first_item = world.spawn_empty().id();
        let second_item = world.spawn_empty().id();
        let first_proxy = world
            .spawn((HeldCollisionProxy, HeldCollider { item: first_item }))
            .id();
        assert_eq!(
            world.get::<ItemCollider>(first_item).unwrap().get(),
            Some(first_proxy)
        );

        world
            .entity_mut(first_proxy)
            .insert(HeldCollider { item: second_item });
        assert!(world.get::<ItemCollider>(first_item).is_none());
        assert_eq!(
            world.get::<ItemCollider>(second_item).unwrap().get(),
            Some(first_proxy)
        );

        let second_proxy = world
            .spawn((HeldCollisionProxy, HeldCollider { item: second_item }))
            .id();
        assert!(world.get::<HeldCollider>(first_proxy).is_none());
        assert!(world.get::<HeldCollisionProxy>(first_proxy).is_some());
        assert_eq!(
            world.get::<ItemCollider>(second_item).unwrap().get(),
            Some(second_proxy)
        );
        assert_eq!(
            world.get::<HeldCollider>(second_proxy).unwrap().get(),
            second_item
        );
    }

    #[test]
    fn collision_relation_endpoint_destruction_never_despawns_the_other_endpoint() {
        for despawn_item in [false, true] {
            let mut world = World::new();
            let item = world.spawn_empty().id();
            let proxy = world
                .spawn((HeldCollisionProxy, HeldCollider { item }))
                .id();
            world.despawn(if despawn_item { item } else { proxy });
            if despawn_item {
                assert!(world.get_entity(proxy).is_ok());
                assert!(world.get::<HeldCollider>(proxy).is_none());
                assert!(world.get::<HeldCollisionProxy>(proxy).is_some());
            } else {
                assert!(world.get_entity(item).is_ok());
                assert!(world.get::<ItemCollider>(item).is_none());
            }
        }
    }

    #[test]
    fn lost_or_detached_proxy_restores_the_box_and_cleans_the_physics_inventory() {
        for failure in [
            "proxy_despawned",
            "source_removed",
            "target_removed",
            "source_rebound",
            "proxy_replaced",
        ] {
            let mut app = app();
            let (holder, item) = actors(&mut app);
            steps(&mut app, 30);
            pick_up(&mut app, holder);
            let proxy = app
                .world()
                .get::<ItemCollider>(item)
                .and_then(ItemCollider::get)
                .unwrap();
            let other_item = app.world_mut().spawn(Item).id();
            let replacement = match failure {
                "proxy_despawned" => {
                    app.world_mut().despawn(proxy);
                    None
                }
                "source_removed" => {
                    app.world_mut().entity_mut(proxy).remove::<HeldCollider>();
                    None
                }
                "target_removed" => {
                    app.world_mut().entity_mut(item).remove::<ItemCollider>();
                    None
                }
                "source_rebound" => {
                    app.world_mut()
                        .entity_mut(proxy)
                        .insert(HeldCollider { item: other_item });
                    None
                }
                "proxy_replaced" => Some(
                    app.world_mut()
                        .spawn((HeldCollisionProxy, HeldCollider { item }))
                        .id(),
                ),
                _ => unreachable!(),
            };
            app.update();
            let world = app.world();
            assert!(world.get_entity(item).is_ok(), "{failure}");
            assert!(world.get_entity(other_item).is_ok(), "{failure}");
            assert!(world.get_entity(proxy).is_err(), "{failure}");
            assert!(
                replacement.is_none_or(|replacement| world.get_entity(replacement).is_err()),
                "{failure}"
            );
            assert!(world.get::<HeldAttachment>(item).is_none(), "{failure}");
            assert!(world.get::<HeldBy>(item).is_none(), "{failure}");
            assert!(world.get::<ItemCollider>(item).is_none(), "{failure}");
            assert!(world.get::<ItemCollider>(other_item).is_none(), "{failure}");
            assert_eq!(
                world.get::<RigidBody>(item),
                Some(&RigidBody::Dynamic),
                "{failure}"
            );
            assert_eq!(
                world.get::<ColliderOf>(item).unwrap().body,
                item,
                "{failure}"
            );
            assert_eq!(world.get::<Mass>(holder).unwrap().0, 75.0, "{failure}");
            assert!(
                !world
                    .get::<RigidBodyColliders>(holder)
                    .unwrap()
                    .iter()
                    .any(|entity| entity == proxy),
                "{failure}"
            );
        }
    }

    #[test]
    fn proxy_removed_before_attachment_finishes_restores_the_independent_box() {
        let mut app = app();
        app.world_mut().spawn((
            Name::new("Despawn proxy before completing held item attachment"),
            Observer::new(
                |event: On<Add<HeldAttachment>>,
                 colliders: Query<&ItemCollider>,
                 mut commands: Commands| {
                    let proxy = colliders.get(event.entity).unwrap().get().unwrap();
                    commands.entity(proxy).despawn();
                },
            ),
        ));
        let (holder, item) = actors(&mut app);
        steps(&mut app, 30);
        pick_up(&mut app, holder);
        assert!(app.world().get::<HeldAttachment>(item).is_none());
        assert!(app.world().get::<HeldBy>(item).is_none());
        assert!(app.world().get::<ItemCollider>(item).is_none());
        assert_eq!(
            app.world().get::<RigidBody>(item),
            Some(&RigidBody::Dynamic)
        );
        assert_eq!(app.world().get::<Mass>(holder).unwrap().0, 75.0);
    }

    #[test]
    fn scaled_collider_and_preexisting_pause_and_disable_flags_survive_carrying() {
        for collider_disabled in [false, true] {
            let mut app = app();
            let (holder, item) = actors(&mut app);
            let scale = Vec3::splat(1.2);
            app.world_mut().get_mut::<Transform>(item).unwrap().scale = scale;
            steps(&mut app, 30);
            app.world_mut()
                .entity_mut(item)
                .insert((NoTranslationEasing, NoRotationEasing));
            if collider_disabled {
                app.world_mut().entity_mut(item).insert(ColliderDisabled);
            }
            pick_up(&mut app, holder);
            steps(&mut app, 60);
            let proxy = app
                .world()
                .get::<ItemCollider>(item)
                .and_then(ItemCollider::get)
                .unwrap();
            assert!(
                app.world()
                    .get::<Collider>(proxy)
                    .unwrap()
                    .scale()
                    .abs_diff_eq(scale, 0.001)
            );
            assert_eq!(
                app.world().get::<ColliderDisabled>(proxy).is_some(),
                collider_disabled
            );
            pick_up(&mut app, holder);
            app.update();
            let world = app.world();
            assert_eq!(world.get::<Transform>(item).unwrap().scale, scale);
            assert_eq!(
                world.get::<ColliderDisabled>(item).is_some(),
                collider_disabled
            );
            assert!(world.get::<NoTranslationEasing>(item).is_some());
            assert!(world.get::<NoRotationEasing>(item).is_some());
            assert!(world.get_entity(proxy).is_err());
            assert_eq!(world.get::<RigidBody>(item), Some(&RigidBody::Dynamic));
        }
    }
}

mod frame_tests {
    //! 在实际帧末核对整体持箱与释放，不安装窗口后端、渲染器或完整游戏。

    use super::{HeldAttachment, capture_carry_logs};
    use crate::character::character_body;
    use crate::item_interaction::item_body;
    use std::time::Duration;

    use avian3d::prelude::*;
    use bevy::{
        camera::visibility::VisibilityPlugin,
        ecs::relationship::Relationship,
        input::{
            ButtonState, InputPlugin,
            keyboard::{Key, KeyboardInput},
            mouse::MouseMotion,
        },
        mesh::skinning::SkinnedMeshInverseBindposes,
        prelude::*,
        scene::ScenePlugin,
        time::TimeUpdateStrategy,
        window::{CursorOptions, PrimaryWindow},
    };

    use crate::{
        character::{Character, CharacterIntent, CharacterMotion, CharacterPlugin},
        first_person::{
            CameraTarget, ControlsCamera, FirstPersonCamera, FirstPersonPlugin, MouseLookState,
            PlayerId, spawn_keyboard_controller,
        },
        game_flow::configure_feature_order,
        item_interaction::{
            CarryGrip, HeldBy, HeldTarget, Item, ItemCollider, ItemInteractionPlugin, Pickable,
        },
        physics::{GamePhysicsPlugin, ground_body, world_collision_layers},
        settings::{GameSettings, PrototypeConfig},
    };
    use bevy_enhanced_input::prelude::EnhancedInputPlugin;

    struct CarryFixture {
        app: App,
        window: Entity,
        character: Entity,
        camera: Entity,
        item: Entity,
        visual: Entity,
        grip: Vec3,
        visual_offset: Vec3,
    }

    #[test]
    fn open_mesh_ground_turn_keeps_actual_held_item_in_zero_step_frame() {
        for exact_ground_pose in [false, true] {
            let mut fixture = carry_fixture(Some(Vec3::new(0.0, 1.3, -0.48)));
            let world = fixture.app.world_mut();
            let ground = world
                .query_filtered::<Entity, (With<RigidBody>, Without<Character>, Without<Pickable>)>(
                )
                .single(world)
                .unwrap();
            // 保留原地面高度和碰撞层，只改为平坦三角网格，复现真实地形上的旋转查询。
            world.entity_mut(ground).insert(Collider::trimesh(
                vec![
                    Vec3::new(-20.0, 0.0, -20.0),
                    Vec3::new(20.0, 0.0, -20.0),
                    Vec3::new(20.0, 0.0, 20.0),
                    Vec3::new(-20.0, 0.0, 20.0),
                ],
                vec![[0, 2, 1], [0, 3, 2]],
            ));
            fixture
                .app
                .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
            fixture.app.update();
            assert_held_pose(&fixture);
            // 覆盖脚底精确位于地面平面的姿态，避免只测试求解器微小穿入后的单一浮点取值。
            if exact_ground_pose {
                fixture
                    .app
                    .world_mut()
                    .entity_mut(fixture.character)
                    .insert((
                        Position(Vec3::ZERO),
                        Transform::IDENTITY,
                        NoTranslationEasing,
                    ));
            }
            fixture
                .app
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
            let sensitivity = fixture
                .app
                .world()
                .resource::<GameSettings>()
                .camera
                .mouse_sensitivity;
            let before = fixture.app.world().resource::<Time<Fixed>>().elapsed();
            let camera_before = fixture
                .app
                .world()
                .get::<Transform>(fixture.camera)
                .unwrap()
                .rotation;
            fixture.app.world_mut().write_message(MouseMotion {
                delta: Vec2::X * (-0.001 / sensitivity),
            });
            fixture.app.update();
            let world = fixture.app.world();
            assert_eq!(world.resource::<Time<Fixed>>().elapsed(), before);
            assert!(
                !world
                    .get::<Transform>(fixture.camera)
                    .unwrap()
                    .rotation
                    .abs_diff_eq(camera_before, 0.000001)
            );
            assert_eq!(
                world.get::<HeldBy>(fixture.item).map(Relationship::get),
                Some(fixture.character),
                "An unobstructed turn above the ground must keep the item held"
            );
            assert_held_pose(&fixture);
        }
    }

    /// Window 仅作为 Enhanced Input 所需的 ECS 数据；真实 E 绑定负责建立持握关系。
    fn carry_fixture(grip: Option<Vec3>) -> CarryFixture {
        let mut app = App::new();
        configure_feature_order(&mut app);
        app.add_plugins((
            MinimalPlugins,
            // 真实输入上下文使用 BSN；仅启用无窗口资产与场景服务来应用声明式绑定。
            AssetPlugin::default(),
            ScenePlugin,
            InputPlugin,
            TransformPlugin,
            VisibilityPlugin,
            GamePhysicsPlugin,
            CharacterPlugin,
            ItemInteractionPlugin,
            EnhancedInputPlugin,
            FirstPersonPlugin,
        ))
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>();
        app.finish();
        app.cleanup();
        let config = app.world().resource::<PrototypeConfig>().clone();
        app.world_mut()
            .spawn((ground_body(&config), Transform::IDENTITY));
        let window = app
            .world_mut()
            .spawn((
                Window {
                    focused: true,
                    ..default()
                },
                CursorOptions::default(),
                PrimaryWindow,
            ))
            .id();
        let character = app
            .world_mut()
            .spawn((
                Character,
                CharacterIntent::default(),
                CharacterMotion { grounded: true },
                character_body(&config),
                Transform::IDENTITY,
            ))
            .id();
        let camera_state = FirstPersonCamera::default();
        let camera_pose = camera_state.transform(Vec3::ZERO);
        let camera = app
            .world_mut()
            .spawn((
                camera_state,
                CameraTarget { character },
                MouseLookState::default(),
                camera_pose,
            ))
            .id();
        let mut commands = app.world_mut().commands();
        let controller = spawn_keyboard_controller(&mut commands, PlayerId { id: 1 }, character);
        commands
            .entity(controller)
            .insert(ControlsCamera { camera });
        app.world_mut().flush();
        let item = app
            .world_mut()
            .spawn((
                Item,
                Pickable,
                item_body(&config),
                Transform::from_xyz(0.0, 0.35, -1.0),
            ))
            .id();
        if let Some(grip) = grip {
            app.world_mut()
                .entity_mut(item)
                .insert(CarryGrip { offset: grip });
        }
        let grip = grip.unwrap_or(config.hold_offset);
        let visual_offset = Vec3::new(0.0, 0.18, 0.0);
        let visual = app
            .world_mut()
            .spawn((Transform::from_translation(visual_offset), ChildOf(item)))
            .id();
        // 捕获初始化及端点建立只发生在发出待验证输入之前。
        app.update();
        app.update();
        app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
        for _ in 0..20 {
            app.update();
        }
        interaction_key(&mut app, window, ButtonState::Pressed);
        app.update();
        assert_eq!(app.world().get::<HeldBy>(item).unwrap().get(), character);
        interaction_key(&mut app, window, ButtonState::Released);
        app.update();
        // 拾取允许短暂对齐，先完成这段初始化；随后输入后的帧末断言绝不补跑模拟。
        for _ in 0..30 {
            app.update();
        }
        CarryFixture {
            app,
            window,
            character,
            camera,
            item,
            visual,
            grip,
            visual_offset,
        }
    }

    fn interaction_key(app: &mut App, window: Entity, state: ButtonState) {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::KeyE,
            logical_key: Key::Character("e".into()),
            state,
            text: None,
            repeat: false,
            window,
        });
    }

    /// 根实体与视觉子体都必须使用当前人物呈现姿态，不能只检查 HeldTarget。
    fn assert_held_pose(fixture: &CarryFixture) {
        let world = fixture.app.world();
        let character = world.get::<Transform>(fixture.character).unwrap();
        let item = world.get::<Transform>(fixture.item).unwrap();
        let expected_position = character.transform_point(fixture.grip);
        assert!(
            item.translation.abs_diff_eq(expected_position, 0.0001),
            "The actual held item must follow in the current frame: actual={:?}, expected={expected_position:?}",
            item.translation
        );
        let target = world.get::<HeldTarget>(fixture.item).unwrap();
        assert!(target.translation.abs_diff_eq(expected_position, 0.0001));
        let visual = world
            .get::<GlobalTransform>(fixture.visual)
            .unwrap()
            .compute_transform();
        assert!(
            visual
                .translation
                .abs_diff_eq(item.transform_point(fixture.visual_offset), 0.0001)
        );
        for axis in [Vec3::NEG_Z, Vec3::Y] {
            assert!((item.rotation * axis).abs_diff_eq(character.rotation * axis, 0.0001));
            assert!((visual.rotation * axis).abs_diff_eq(item.rotation * axis, 0.0001));
        }
        let proxy = world
            .get::<ItemCollider>(fixture.item)
            .and_then(ItemCollider::get)
            .unwrap();
        assert_eq!(
            world.get::<ColliderOf>(proxy).unwrap().body,
            fixture.character
        );
        assert!(world.get::<ColliderDisabled>(fixture.item).is_some());
        assert!(world.get::<RigidBody>(fixture.item).is_none());
        assert!(world.get::<ChildOf>(fixture.item).is_none());
        // 内部代理必须复制真实箱体形状，不能用缩小的碰撞形状换取通过。
        let original_bounds = world
            .get::<Collider>(fixture.item)
            .unwrap()
            .shape_scaled()
            .compute_local_aabb();
        let proxy_bounds = world
            .get::<Collider>(proxy)
            .unwrap()
            .shape_scaled()
            .compute_local_aabb();
        assert!(original_bounds.mins.abs_diff_eq(proxy_bounds.mins, 0.0001));
        assert!(original_bounds.maxs.abs_diff_eq(proxy_bounds.maxs, 0.0001));
    }

    #[test]
    fn actual_held_item_and_visual_follow_fast_turns_at_each_frame_end() {
        for duration in [
            Duration::ZERO,
            Duration::from_millis(50),
            Duration::from_secs_f64(1.0 / 120.0),
            Duration::from_secs_f64(1.0 / 240.0),
        ] {
            for grip in [
                None,
                Some(Vec3::new(0.0, 1.3, -0.48)),
                Some(Vec3::new(0.0, 1.3, -0.62)),
            ] {
                let mut fixture = carry_fixture(grip);
                fixture
                    .app
                    .insert_resource(TimeUpdateStrategy::ManualDuration(duration));
                let mut zero_steps = 0;
                let mut multiple_steps = 0;
                for frame in 0..16 {
                    let before = fixture.app.world().resource::<Time<Fixed>>().elapsed();
                    fixture.app.world_mut().write_message(MouseMotion {
                        delta: Vec2::new(if frame % 2 == 0 { 180.0 } else { -130.0 }, 0.0),
                    });
                    fixture.app.update();
                    // 不补跑固定步、姿态系统或变换传播；这里就是用户看到的本帧状态。
                    assert_held_pose(&fixture);
                    let advanced = fixture.app.world().resource::<Time<Fixed>>().elapsed() - before;
                    zero_steps += usize::from(advanced.is_zero());
                    multiple_steps += usize::from(advanced.as_secs_f64() > 1.5 / 60.0);
                }
                if duration == Duration::from_millis(50) {
                    assert!(multiple_steps > 0);
                } else {
                    assert!(zero_steps > 0);
                }
            }
        }
    }

    #[test]
    fn released_item_keeps_its_identity_and_stops_following_zero_step_turns() {
        let mut fixture = carry_fixture(Some(Vec3::new(0.0, 1.3, -0.48)));
        let proxy = fixture
            .app
            .world()
            .get::<ItemCollider>(fixture.item)
            .and_then(ItemCollider::get)
            .unwrap();
        interaction_key(&mut fixture.app, fixture.window, ButtonState::Pressed);
        fixture.app.update();
        let world = fixture.app.world();
        assert!(world.get::<HeldBy>(fixture.item).is_none());
        assert!(world.get::<HeldTarget>(fixture.item).is_none());
        assert_eq!(
            world.get::<RigidBody>(fixture.item),
            Some(&RigidBody::Dynamic)
        );
        assert_eq!(
            world.get::<ColliderOf>(fixture.item).unwrap().body,
            fixture.item
        );
        assert!(world.get::<ColliderDisabled>(fixture.item).is_none());
        assert!(world.get_entity(proxy).is_err());
        assert!(world.get::<ChildOf>(fixture.item).is_none());
        let position = *world.get::<Position>(fixture.item).unwrap();
        let velocity = *world.get::<LinearVelocity>(fixture.item).unwrap();
        let pose = *world.get::<Transform>(fixture.item).unwrap();
        fixture
            .app
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        interaction_key(&mut fixture.app, fixture.window, ButtonState::Released);
        for _ in 0..8 {
            fixture.app.world_mut().write_message(MouseMotion {
                delta: Vec2::X * 200.0,
            });
            fixture.app.update();
            let world = fixture.app.world();
            assert_eq!(*world.get::<Position>(fixture.item).unwrap(), position);
            assert_eq!(
                *world.get::<LinearVelocity>(fixture.item).unwrap(),
                velocity
            );
            assert!(
                world
                    .get::<Transform>(fixture.item)
                    .unwrap()
                    .translation
                    .abs_diff_eq(pose.translation, 0.0001)
            );
        }
    }

    #[test]
    fn blocked_turn_arc_releases_at_safe_pose_and_keeps_camera_turning() {
        assert_blocked_turn_arc_releases(std::f32::consts::PI);
    }

    #[test]
    fn blocked_turn_arc_releases_before_clear_150_degree_endpoint() {
        assert_blocked_turn_arc_releases(150.0_f32.to_radians());
    }

    #[test]
    fn negative_half_turn_checks_the_requested_positive_x_arc() {
        assert_blocked_turn_arc_releases(-std::f32::consts::PI);
    }

    #[test]
    fn full_turn_checks_the_arc_even_when_the_final_pose_is_unchanged() {
        assert_blocked_turn_arc_releases(std::f32::consts::TAU);
    }

    #[test]
    fn stale_holding_relation_does_not_block_turning_before_fixed_cleanup() {
        let mut fixture = carry_fixture(None);
        fixture
            .app
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        let world = fixture.app.world_mut();
        let before = world.get::<Rotation>(fixture.character).unwrap().0;
        let position = *world.get::<Position>(fixture.item).unwrap();
        let fixed_before = world.resource::<Time<Fixed>>().elapsed();
        let proxy = world
            .get::<ItemCollider>(fixture.item)
            .unwrap()
            .get()
            .unwrap();
        // 逐帧朝向检查先遇到失效挂接，固定步尚未机会清理持有关系。
        world.entity_mut(fixture.item).remove::<HeldAttachment>();
        world.write_message(MouseMotion {
            delta: Vec2::X * 100.0,
        });
        fixture.app.update();
        let world = fixture.app.world();
        assert_eq!(world.resource::<Time<Fixed>>().elapsed(), fixed_before);
        assert_ne!(world.get::<Rotation>(fixture.character).unwrap().0, before);
        assert_eq!(world.get::<Position>(fixture.item), Some(&position));
        assert!(world.get::<HeldBy>(fixture.item).is_some());

        fixture
            .app
            .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
        fixture.app.update();
        let world = fixture.app.world();
        assert!(world.get::<HeldBy>(fixture.item).is_none());
        assert!(world.get_entity(proxy).is_err());
        assert_eq!(
            world.get::<ColliderOf>(fixture.item).unwrap().body,
            fixture.item
        );
    }

    fn assert_blocked_turn_arc_releases(angle: f32) {
        let mut fixture = carry_fixture(None);
        fixture.app.edit_schedule(RunFixedMainLoop, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        let character_position = fixture
            .app
            .world()
            .get::<Position>(fixture.character)
            .unwrap()
            .0;
        // 障碍位于输入方向圆弧扫过的中段，起点和终点均空；只检查最终角度会漏掉阻挡。
        let obstacle_x = if angle > 0.0 { -0.9 } else { 0.9 };
        fixture.app.world_mut().spawn((
            Name::new("Turn arc obstacle"),
            RigidBody::Static,
            Collider::cuboid(0.18, 1.0, 0.18),
            world_collision_layers(),
            Transform::from_translation(character_position + Vec3::new(obstacle_x, 1.0, 0.0)),
        ));
        fixture.app.update();
        assert!(fixture.app.world().get::<HeldBy>(fixture.item).is_some());
        assert!(
            fixture
                .app
                .world()
                .get::<LinearVelocity>(fixture.character)
                .unwrap()
                .length()
                < 0.05,
            "The rotation probe must start with a settled character"
        );
        let safe_position = *fixture.app.world().get::<Position>(fixture.item).unwrap();
        let safe_rotation = *fixture.app.world().get::<Rotation>(fixture.item).unwrap();
        let proxy = fixture
            .app
            .world()
            .get::<ItemCollider>(fixture.item)
            .and_then(ItemCollider::get)
            .unwrap();
        fixture
            .app
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        let sensitivity = fixture
            .app
            .world()
            .resource::<GameSettings>()
            .camera
            .mouse_sensitivity;
        let fixed_before = fixture.app.world().resource::<Time<Fixed>>().elapsed();
        let linear_before = Vec3::new(1.0, 2.0, 0.5);
        let angular_before = Vec3::new(0.5, 1.0, 0.0);
        // 在转向帧前写入箱体速度，以辨别释放时读取的实际速度与持物同步派生的速度。
        let world = fixture.app.world_mut();
        world.get_mut::<LinearVelocity>(fixture.item).unwrap().0 = linear_before;
        world.get_mut::<AngularVelocity>(fixture.item).unwrap().0 = angular_before;
        world.write_message(MouseMotion {
            delta: Vec2::X * (-angle / sensitivity),
        });
        let logs = capture_carry_logs(|| fixture.app.update());
        assert!(
            logs.lines().any(|line| {
                line.contains("Held item turn blocked")
                    && line.contains("reason=\"turn_collision\"")
                    && line.contains("blocker_name=\"Turn arc obstacle\"")
            }),
            "{logs}"
        );
        assert!(logs.contains("Carryable item released"), "{logs}");
        let world = fixture.app.world();
        assert_eq!(world.resource::<Time<Fixed>>().elapsed(), fixed_before);
        assert!(
            world.get::<HeldBy>(fixture.item).is_none(),
            "The blocked rotation arc must release the item in this frame"
        );
        assert_eq!(
            world.get::<RigidBody>(fixture.item),
            Some(&RigidBody::Dynamic)
        );
        assert!(world.get_entity(proxy).is_err());
        assert_eq!(
            world.get::<LinearVelocity>(fixture.item).unwrap().0,
            linear_before
        );
        assert_eq!(
            world.get::<AngularVelocity>(fixture.item).unwrap().0,
            angular_before
        );
        let item = world.get::<Transform>(fixture.item).unwrap();
        assert!(
            world
                .get::<Position>(fixture.item)
                .unwrap()
                .0
                .abs_diff_eq(safe_position.0, 0.0001),
            "A blocked turn must release from the last safe physical position"
        );
        assert!(item.translation.abs_diff_eq(safe_position.0, 0.0001));
        for axis in [Vec3::NEG_Z, Vec3::Y] {
            assert!((item.rotation * axis).abs_diff_eq(safe_rotation.0 * axis, 0.0001));
        }
        let character = world.get::<Transform>(fixture.character).unwrap();
        let expected_camera = world
            .get::<FirstPersonCamera>(fixture.camera)
            .unwrap()
            .transform(character.translation);
        let camera = world.get::<Transform>(fixture.camera).unwrap();
        assert!(
            camera
                .translation
                .abs_diff_eq(expected_camera.translation, 0.0001)
        );
        let requested_position = character.translation + Vec3::Y * 1.65;
        assert!(
            camera.translation.abs_diff_eq(requested_position, 0.0001),
            "The first-person camera must stay at eye height despite the item obstruction"
        );
        assert!(
            (*camera.forward()).abs_diff_eq(Quat::from_rotation_y(angle) * Vec3::NEG_Z, 0.0001),
            "The first-person camera must complete the requested turn despite the item obstruction"
        );
    }
}

mod interaction_tests {
    //! 真实交互与共享刚体回归，检查对齐、受阻和关系异常后的释放。

    use super::{capture_carry_logs, handle_interaction};
    use crate::character::character_body;
    use crate::item_interaction::item_body;
    use crate::{
        character::{Character, CharacterIntent, CharacterMotion, CharacterPlugin},
        game_flow::configure_feature_order,
        item_interaction::{
            CarryGrip, HeldBy, HeldTarget, Item, ItemCollider, ItemInteractionPlugin, Pickable,
        },
        physics::{GamePhysicsPlugin, ground_body, item_collision_layers, world_collision_layers},
        settings::PrototypeConfig,
    };
    use avian3d::prelude::*;
    use bevy::prelude::*;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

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

    fn spawn_character(app: &mut App, position: Vec3, intent: CharacterIntent) -> Entity {
        let config = app.world().resource::<PrototypeConfig>().clone();
        app.world_mut()
            .spawn((
                Character,
                intent,
                CharacterMotion::default(),
                Transform::from_translation(position),
                character_body(&config),
            ))
            .id()
    }

    fn spawn_item(app: &mut App, position: Vec3) -> Entity {
        let config = app.world().resource::<PrototypeConfig>().clone();
        app.world_mut()
            .spawn((
                Item,
                Pickable,
                Transform::from_translation(position),
                item_body(&config),
            ))
            .id()
    }

    fn interact(app: &mut App, character: Entity) {
        app.world_mut()
            .get_mut::<CharacterIntent>(character)
            .unwrap()
            .interact_pending = true;
        step(app, 1);
    }

    #[test]
    fn out_of_range_pickup_is_consumed_and_needs_a_fresh_request_after_range_changes() {
        let mut app = test_app();
        app.edit_schedule(FixedUpdate, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        let character = spawn_character(&mut app, Vec3::ZERO, default());
        let item = spawn_item(&mut app, Vec3::new(0.0, 0.3, -2.2));
        step(&mut app, 30);
        app.world_mut()
            .resource_mut::<PrototypeConfig>()
            .pickup_radius = 1.8;

        let rejected = capture_carry_logs(|| interact(&mut app, character));
        assert!(
            rejected.contains("reason=\"no_visible_pickable_in_range\""),
            "{rejected}"
        );
        let world = app.world();
        assert!(world.get::<HeldBy>(item).is_none());
        assert_eq!(world.get::<RigidBody>(item), Some(&RigidBody::Dynamic));
        assert!(
            !world
                .get::<CharacterIntent>(character)
                .unwrap()
                .interact_pending
        );

        app.world_mut()
            .resource_mut::<PrototypeConfig>()
            .pickup_radius = 2.5;
        step(&mut app, 1);
        assert!(app.world().get::<HeldBy>(item).is_none());
        interact(&mut app, character);
        assert_eq!(app.world().get::<HeldBy>(item).unwrap().holder, character);
    }

    #[test]
    fn item_specific_grips_align_then_remain_fixed_on_the_shared_body() {
        for grip in [Vec3::new(0.0, 1.3, -0.48), Vec3::new(0.0, 1.3, -0.62)] {
            let mut app = test_app();
            let character = spawn_character(&mut app, Vec3::ZERO, default());
            let item = spawn_item(&mut app, Vec3::new(0.0, 0.3, -1.3));
            app.world_mut()
                .entity_mut(item)
                .insert(CarryGrip { offset: grip });
            step(&mut app, 30);
            let before_pickup = app.world().get::<Position>(item).unwrap().0;
            interact(&mut app, character);
            assert_eq!(app.world().get::<HeldBy>(item).unwrap().holder, character);
            assert!(app.world().get::<RigidBody>(item).is_none());
            let proxy = app
                .world()
                .get::<ItemCollider>(item)
                .and_then(ItemCollider::get)
                .unwrap();
            assert_eq!(
                app.world().get::<ColliderOf>(proxy).unwrap().body,
                character
            );
            let after_pickup = app.world().get::<Position>(item).unwrap().0;
            assert!(
                after_pickup.distance(before_pickup) < 0.2,
                "Pickup teleported the item: {before_pickup:?} {after_pickup:?}"
            );
            let initial_error =
                after_pickup.distance(app.world().get::<HeldTarget>(item).unwrap().translation);
            assert!(initial_error > 0.5);
            let fixed_before = app.world().resource::<Time<Fixed>>().elapsed();
            // 执行真实固定步，先安全对齐，再核对组合刚体保存的实际箱体位置。
            step(&mut app, 120);
            assert!(
                app.world().resource::<Time<Fixed>>().elapsed() - fixed_before
                    > Duration::from_secs(1)
            );
            let world = app.world();
            let target = world.get::<HeldTarget>(item).unwrap();
            let actual = world.get::<Position>(item).unwrap().0;
            assert!(
                actual.distance(target.translation) < 0.1,
                "The shared body did not align its held box: {grip:?} {actual:?} {:?}",
                target.translation
            );
            // 静止角色面向 -Z；分别验证真实箱体的高度和距离，不只断言派生目标的公式。
            let relative = actual - world.get::<Position>(character).unwrap().0;
            assert!((relative.y - 1.3).abs() < 0.1, "{grip:?} {relative:?}");
            assert!((relative.z - grip.z).abs() < 0.08, "{grip:?} {relative:?}");
            assert!(world.get::<LinearVelocity>(item).unwrap().0.length() < 0.1);
            let displayed_offset =
                target.translation - world.get::<Transform>(character).unwrap().translation;
            assert!(displayed_offset.abs_diff_eq(grip, 0.00001));

            // 对齐后重复标记局部姿态会让 Avian 每步重算持有者的质量属性。
            let local = world.entity(proxy).get_ref::<ColliderTransform>().unwrap();
            assert!(local.translation.abs_diff_eq(grip, 0.001));
            let aligned_tick = local.last_changed();
            step(&mut app, 1);
            let local = app
                .world()
                .entity(proxy)
                .get_ref::<ColliderTransform>()
                .unwrap();
            assert_eq!(local.last_changed(), aligned_tick);
        }
    }

    #[test]
    fn shared_body_blocks_at_wall_and_release_keeps_velocity() {
        let mut app = test_app();
        let character = spawn_character(&mut app, Vec3::ZERO, default());
        let item = spawn_item(&mut app, Vec3::new(0.0, 0.3, -1.3));
        step(&mut app, 30);
        let before = app.world().get::<Position>(item).unwrap().0;
        interact(&mut app, character);
        assert_eq!(app.world().get::<HeldBy>(item).unwrap().holder, character);
        assert!(app.world().get::<RigidBody>(item).is_none());
        let proxy = app
            .world()
            .get::<ItemCollider>(item)
            .and_then(ItemCollider::get)
            .unwrap();
        assert_eq!(
            app.world().get::<ColliderOf>(proxy).unwrap().body,
            character
        );
        let after = app.world().get::<Position>(item).unwrap().0;
        assert!(
            after.distance(before) < 0.2,
            "Pickup teleported: {before:?} {after:?}"
        );
        step(&mut app, 100);
        assert!((app.world().get::<Position>(item).unwrap().y - 1.0).abs() < 0.12);
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(8.0, 3.0, 0.2),
            world_collision_layers(),
            Transform::from_xyz(0.0, 1.5, -1.6),
        ));
        // 已完成正常持握后持续前进，箱体碰墙应直接阻挡同一刚体的人物。
        app.world_mut()
            .get_mut::<CharacterIntent>(character)
            .unwrap()
            .movement = Vec2::Y;
        step(&mut app, 90);
        let position = app.world().get::<Position>(item).unwrap().0;
        assert!(position.z > -1.3, "Held box crossed wall: {position:?}");
        assert_eq!(app.world().get::<HeldBy>(item).unwrap().holder, character);
        let holder_position = app.world().get::<Position>(character).unwrap().0;
        assert!(
            holder_position.z > -0.4,
            "Holder entered its blocked box: {holder_position:?}"
        );
        // 直接运行交互系统验证释放瞬间不修改任何速度或位置，不混入随后重力。
        app.world_mut().get_mut::<LinearVelocity>(item).unwrap().0 = Vec3::new(1.0, 2.0, 0.5);
        app.world_mut().get_mut::<AngularVelocity>(item).unwrap().0 = Vec3::new(0.5, 1.0, 0.0);
        let before_release = app.world().get::<Position>(item).unwrap().0;
        let rotation_before_release = app.world().get::<Rotation>(item).unwrap().0;
        app.world_mut()
            .get_mut::<CharacterIntent>(character)
            .unwrap()
            .interact_pending = true;
        let mut schedule = Schedule::default();
        schedule.add_systems(handle_interaction);
        schedule.run(app.world_mut());
        assert!(app.world().get::<HeldBy>(item).is_none());
        assert!(app.world().get::<HeldTarget>(item).is_none());
        assert_eq!(
            app.world().get::<LinearVelocity>(item).unwrap().0,
            Vec3::new(1.0, 2.0, 0.5)
        );
        assert_eq!(app.world().get::<Position>(item).unwrap().0, before_release);
        assert_eq!(
            app.world().get::<AngularVelocity>(item).unwrap().0,
            Vec3::new(0.5, 1.0, 0.0)
        );
        assert_eq!(
            app.world().get::<Rotation>(item).unwrap().0,
            rotation_before_release
        );
        // 松手后退离箱体再验证重力；继续向墙走会把自由箱夹住，墙面摩擦可合法承重。
        let holder_before_retreat = app.world().get::<Position>(character).unwrap().0;
        app.world_mut()
            .get_mut::<CharacterIntent>(character)
            .unwrap()
            .movement = Vec2::NEG_Y;
        step(&mut app, 120);
        let final_position = app.world().get::<Position>(item).unwrap().0;
        let final_velocity = app.world().get::<LinearVelocity>(item).unwrap().0;
        let holder_position = app.world().get::<Position>(character).unwrap().0;
        let touching_holder = app
            .world()
            .resource::<ContactGraph>()
            .get(item, character)
            .is_some_and(|(_, pair)| pair.is_touching());
        assert!(
            final_position.y < 0.5,
            "Released box did not land: box={final_position:?}, velocity={final_velocity:?}, holder={holder_position:?}, touching_holder={touching_holder}"
        );
        assert!(
            holder_position.z > holder_before_retreat.z + 1.0,
            "The holder must retreat far enough to stop clamping the free box"
        );
    }

    #[test]
    fn holder_despawn_and_external_relation_removal_restore_free_collisions() {
        for despawn in [false, true] {
            let mut app = test_app();
            let character = spawn_character(&mut app, Vec3::ZERO, default());
            let item = spawn_item(&mut app, Vec3::new(0.0, 0.3, -1.3));
            step(&mut app, 30);
            interact(&mut app, character);
            step(&mut app, 60);
            if despawn {
                app.world_mut().despawn(character);
            } else {
                app.world_mut().entity_mut(item).remove::<HeldBy>();
            }
            step(&mut app, 1);
            assert!(app.world().get::<HeldTarget>(item).is_none());
            assert_eq!(
                *app.world().get::<CollisionLayers>(item).unwrap(),
                item_collision_layers()
            );
            step(&mut app, 120);
            assert!(app.world().get::<Position>(item).unwrap().y < 0.5);
        }
    }

    #[test]
    fn held_box_collision_stops_the_holder_before_it_enters_the_box() {
        let mut app = test_app();
        let character = spawn_character(&mut app, Vec3::new(0.0, 0.0, 2.0), default());
        let item = spawn_item(&mut app, Vec3::new(0.0, 0.3, 1.1));
        let grip = Vec3::new(0.0, 1.3, -0.48);
        app.world_mut()
            .entity_mut(item)
            .insert(CarryGrip { offset: grip });
        let config = app.world().resource::<PrototypeConfig>().clone();
        let obstacle = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                crate::character::character_collider(&config),
                world_collision_layers(),
                Transform::IDENTITY,
            ))
            .id();
        step(&mut app, 30);
        interact(&mut app, character);
        step(&mut app, 120);
        let proxy = app
            .world()
            .get::<ItemCollider>(item)
            .and_then(ItemCollider::get)
            .unwrap();
        let before = app.world().get::<Position>(character).unwrap().0;
        app.world_mut()
            .get_mut::<CharacterIntent>(character)
            .unwrap()
            .movement = Vec2::Y;

        let mut solved_contact = false;
        for _ in 0..180 {
            step(&mut app, 1);
            let world = app.world();
            let holder_position = world.get::<Position>(character).unwrap().0;
            let box_position = world.get::<Position>(item).unwrap().0;
            if let Some((_, pair)) = world.resource::<ContactGraph>().get(proxy, obstacle) {
                solved_contact |= pair.is_touching()
                    && pair
                        .manifolds
                        .iter()
                        .any(|manifold| manifold.total_normal_impulse() > 0.001);
            }
            // 使用正常手前偏移和持续移动，不能让人物留在远处、延长手臂来掩盖追入箱体。
            let relative = box_position - holder_position;
            assert!(
                (relative.z - grip.z).abs() < 0.16,
                "The holder moved into its obstructed box: holder={holder_position:?}, box={box_position:?}"
            );
        }
        let after = app.world().get::<Position>(character).unwrap().0;
        assert!(
            before.z - after.z > 0.5,
            "The holder must actually approach"
        );
        assert!(
            solved_contact,
            "The held box must have a solved obstacle contact"
        );
        assert!(after.z > config.character_radius * 2.0 + 0.2);
    }
}

mod rotation_tests {
    //! 完整连续路径和真实空间索引回归，保留起点接触、薄墙及退化三角面的边界。

    use super::{
        CarryRotationQuery,
        rotation_motion::{pivot_motion, pose_motion, rotation_motion},
        rotation_sweep::{CarryPathDispatcher, path_hits},
        triangle_plane::stays_outside_triangle_plane,
    };
    use crate::game_flow::configure_feature_order;
    use crate::physics::world_collision_layers;
    use avian3d::{
        parry::{
            math::Pose,
            query::{
                DefaultQueryDispatcher, NonlinearRigidMotion, QueryDispatcher, ShapeCastOptions,
                details,
            },
        },
        prelude::*,
    };
    use bevy::prelude::*;
    use bevy::{ecs::system::SystemState, time::TimeUpdateStrategy};
    use std::f32::consts::{FRAC_PI_2, PI, TAU};

    fn local_grip() -> ColliderTransform {
        ColliderTransform {
            translation: Vec3::new(0.0, 1.3, -1.0),
            ..default()
        }
    }

    fn motion_to(angle: f32) -> NonlinearRigidMotion {
        rotation_motion(
            Vec3::ZERO,
            Quat::IDENTITY,
            Quat::from_rotation_y(angle),
            local_grip(),
        )
        .unwrap()
    }

    fn intersects_at(
        motion: &NonlinearRigidMotion,
        collider: &Collider,
        obstacle: &Collider,
        pose: Pose,
        time: f32,
    ) -> bool {
        avian3d::parry::query::intersection_test(
            &motion.position_at_time(time),
            collider.shape_scaled().as_ref(),
            &pose,
            obstacle.shape_scaled().as_ref(),
        )
        .unwrap()
        .intersecting
    }

    #[test]
    fn half_turn_hits_thin_wall_between_clear_endpoints() {
        let motion = motion_to(PI);
        let collider = Collider::cuboid(0.04, 0.04, 0.04);
        let obstacle = Collider::cuboid(0.1, 0.4, 0.0002);
        // 不同薄墙落在任意中间角度；回归不能只用恰好落在常见采样点的障碍。
        for time in [0.071, 0.197, 0.371, 0.5, 0.731, 0.929] {
            let pose = Pose::from_parts(motion.position_at_time(time).translation, Quat::IDENTITY);
            assert!(!intersects_at(&motion, &collider, &obstacle, pose, 0.0));
            assert!(!intersects_at(&motion, &collider, &obstacle, pose, 1.0));
            assert!(intersects_at(&motion, &collider, &obstacle, pose, time));
            assert!(path_hits(&motion, &collider, &obstacle, pose), "{time}");
        }
    }

    #[test]
    fn shortest_arc_crosses_angle_wrap_without_sweeping_opposite_side() {
        let motion = rotation_motion(
            Vec3::ZERO,
            Quat::from_rotation_y(170_f32.to_radians()),
            Quat::from_rotation_y(-170_f32.to_radians()),
            local_grip(),
        )
        .unwrap();
        let collider = Collider::cuboid(0.04, 0.04, 0.04);
        let obstacle = Collider::cuboid(0.04, 0.4, 0.04);
        let nearby = Pose::from_parts(Vec3::new(0.0, 1.3, 1.0), Quat::IDENTITY);
        let opposite = Pose::from_parts(Vec3::new(0.0, 1.3, -1.0), Quat::IDENTITY);
        assert!(path_hits(&motion, &collider, &obstacle, nearby));
        assert!(!path_hits(&motion, &collider, &obstacle, opposite));
    }

    #[test]
    fn signed_half_turn_keeps_the_actual_input_direction() {
        let collider = Collider::cuboid(0.04, 0.04, 0.04);
        let obstacle = Collider::cuboid(0.1, 0.4, 0.0002);
        let left = Pose::from_parts(Vec3::new(-1.0, 1.3, 0.0), Quat::IDENTITY);
        let right = Pose::from_parts(Vec3::new(1.0, 1.3, 0.0), Quat::IDENTITY);
        for angle in [PI, -PI] {
            let motion =
                pivot_motion(Vec3::ZERO, Quat::IDENTITY, Vec3::Y * angle, local_grip()).unwrap();
            assert_eq!(path_hits(&motion, &collider, &obstacle, left), angle > 0.0);
            assert_eq!(path_hits(&motion, &collider, &obstacle, right), angle < 0.0);
        }
    }

    #[test]
    fn full_turn_cannot_hide_collisions_behind_an_identical_end_pose() {
        let collider = Collider::cuboid(0.04, 0.04, 0.04);
        let obstacle = Collider::cuboid(0.1, 0.4, 0.0002);
        for angle in [TAU, -TAU] {
            let motion =
                pivot_motion(Vec3::ZERO, Quat::IDENTITY, Vec3::Y * angle, local_grip()).unwrap();
            for x in [-1.0, 1.0] {
                let pose = Pose::from_parts(Vec3::new(x, 1.3, 0.0), Quat::IDENTITY);
                assert!(!intersects_at(&motion, &collider, &obstacle, pose, 0.0));
                assert!(!intersects_at(&motion, &collider, &obstacle, pose, 1.0));
                assert!(path_hits(&motion, &collider, &obstacle, pose));
            }
        }
    }

    #[test]
    fn existing_wall_contact_can_turn_away_but_not_into_the_wall() {
        let collider = Collider::cuboid(0.4, 0.4, 0.4);
        let wall = Collider::cuboid(0.001, 2.0, 4.0);
        // 保留轻微接触穿入，覆盖真实求解后的接触容差，向外转不应被原接触误判。
        let pose = Pose::from_parts(Vec3::new(-0.2004, 1.3, -1.0), Quat::IDENTITY);
        let away = motion_to(-FRAC_PI_2);
        let into = motion_to(FRAC_PI_2);
        assert!(intersects_at(&away, &collider, &wall, pose, 0.0));
        assert!(!path_hits(&away, &collider, &wall, pose));
        assert!(path_hits(&into, &collider, &wall, pose));
        // 普通 CCD 的物体厚度门槛会放过小角度新穿入，显式转向必须同样拦住。
        assert!(path_hits(&motion_to(0.005), &collider, &wall, pose));
        assert!(!path_hits(&motion_to(-0.005), &collider, &wall, pose));
    }

    #[test]
    fn separating_start_contact_does_not_hide_later_collision() {
        let collider = Collider::cuboid(0.4, 0.4, 0.4);
        let wall = Collider::cuboid(0.001, 2.0, 4.0);
        let pose = Pose::from_parts(Vec3::new(-0.2004, 1.3, -1.0), Quat::IDENTITY);
        assert!(path_hits(&motion_to(-PI + 0.00001), &collider, &wall, pose));
    }

    #[test]
    fn no_turn_returns_no_rotation_path_even_during_contact() {
        let yaw = Quat::from_rotation_y(0.7);
        assert!(rotation_motion(Vec3::ZERO, yaw, yaw, local_grip()).is_none());
        assert!(rotation_motion(Vec3::ZERO, yaw, -yaw, local_grip()).is_none());
    }

    #[test]
    fn unsupported_shape_pairs_are_not_treated_as_clear_paths() {
        let motion = motion_to(FRAC_PI_2);
        let sphere = Collider::sphere(0.2);
        let plane = Collider::half_space(Vec3::Y);
        let below_sweep = Pose::IDENTITY;
        // 半空间与球体的起点查询可用，但连续转动尚不支持半空间。
        assert!(!intersects_at(&motion, &sphere, &plane, below_sweep, 0.0));
        assert!(path_hits(&motion, &sphere, &plane, below_sweep));

        // 连起点相交都不支持时，同样不能用该结果证明路径分离。
        let first = plane.shape_scaled();
        assert!(
            DefaultQueryDispatcher
                .intersection_test(&Pose::IDENTITY, first.as_ref(), first.as_ref())
                .is_err()
        );
        assert!(path_hits(&motion, &plane, &plane, below_sweep));
    }

    #[test]
    fn carry_dispatcher_preserves_standard_sphere_queries() {
        let dispatcher = CarryPathDispatcher {
            initial_plane: None,
        };
        let collider = Collider::sphere(1.0);
        let sphere = collider.shape_scaled().as_ref();
        // 两个单位球在相距 3 m 时净距为 1 m，相距 1.5 m 时穿入 0.5 m。
        let separated = Pose::from_parts(Vec3::X * 3.0, Quat::IDENTITY);
        let overlapping = Pose::from_parts(Vec3::X * 1.5, Quat::IDENTITY);
        assert!(
            !dispatcher
                .intersection_test(&separated, sphere, sphere)
                .unwrap()
                .intersecting
        );
        assert!(
            dispatcher
                .intersection_test(&overlapping, sphere, sphere)
                .unwrap()
                .intersecting
        );
        let distance = dispatcher.distance(&separated, sphere, sphere).unwrap();
        assert!((distance.distance - 1.0).abs() < 0.00001);
        let contact = dispatcher
            .contact(&overlapping, sphere, sphere, 0.0)
            .unwrap()
            .unwrap();
        assert!((contact.dist + 0.5).abs() < 0.00001);
        assert!(contact.normal1.abs_diff_eq(Vec3::X, 0.00001));

        let cast = |time| {
            dispatcher
                .cast_shapes(
                    &separated,
                    Vec3::NEG_X,
                    sphere,
                    sphere,
                    ShapeCastOptions::with_max_time_of_impact(time),
                )
                .unwrap()
        };
        assert!(cast(0.9).is_none());
        assert!((cast(1.1).unwrap().time_of_impact - 1.0).abs() < 0.00001);
    }

    #[test]
    fn triangle_plane_proof_defers_a_compound_to_its_child_shapes() {
        let motion = motion_to(FRAC_PI_2);
        let compound = Collider::compound(vec![
            (Vec3::ZERO, Quat::IDENTITY, Collider::sphere(0.3)),
            (Vec3::X * 0.4, Quat::IDENTITY, Collider::sphere(0.2)),
        ]);
        let ground = Collider::triangle(
            Vec3::new(-5.0, 0.0, -5.0),
            Vec3::new(5.0, 0.0, -5.0),
            Vec3::new(0.0, 0.0, 5.0),
        );
        let ground_motion = NonlinearRigidMotion::constant_position(Pose::IDENTITY);
        assert!(!stays_outside_triangle_plane(
            &ground_motion,
            ground.shape_scaled().as_ref(),
            &motion,
            compound.shape_scaled().as_ref(),
            0.0,
            1.0,
            None,
        ));
        assert!(!path_hits(&motion, &compound, &ground, Pose::IDENTITY));
    }

    #[test]
    fn existing_ground_contact_remains_tangential_during_horizontal_turn() {
        let collider = Collider::cuboid(0.4, 0.4, 0.4);
        let local = ColliderTransform {
            translation: Vec3::new(0.0, 0.1999, -1.0),
            ..default()
        };
        let motion = rotation_motion(
            Vec3::ZERO,
            Quat::IDENTITY,
            Quat::from_rotation_y(1.2),
            local,
        )
        .unwrap();
        let ground_box = Collider::compound(vec![(
            Vec3::NEG_Y * 0.1,
            Quat::IDENTITY,
            Collider::cuboid(4.0, 0.2, 4.0),
        )]);
        let ground_mesh = Collider::trimesh(
            vec![
                Vec3::new(-2.0, 0.0, -2.0),
                Vec3::new(2.0, 0.0, -2.0),
                Vec3::new(2.0, 0.0, 2.0),
                Vec3::new(-2.0, 0.0, 2.0),
            ],
            vec![[0, 2, 1], [0, 3, 2]],
        );
        for ground in [ground_box, ground_mesh] {
            assert!(intersects_at(
                &motion,
                &collider,
                &ground,
                Pose::IDENTITY,
                0.0
            ));
            assert!(
                !path_hits(&motion, &collider, &ground, Pose::IDENTITY),
                "{:?}",
                ground.shape_scaled().shape_type(),
            );
        }
    }

    fn assert_clear_turn_above_mesh(collider: Collider, grip_z: f32) {
        let ground = Collider::trimesh(
            vec![
                Vec3::new(-20.0, 0.0, -20.0),
                Vec3::new(20.0, 0.0, -20.0),
                Vec3::new(20.0, 0.0, 20.0),
                Vec3::new(-20.0, 0.0, 20.0),
            ],
            vec![[0, 2, 1], [0, 3, 2]],
        );
        for origin in [
            Vec3::ZERO,
            Vec3::new(-0.6283571, -0.0000307, 3.2463346),
            Vec3::new(7.5, 0.0, 5.0),
        ] {
            for angle in [0.001, -0.001, 0.02, -0.02, FRAC_PI_2, -FRAC_PI_2, TAU, -TAU] {
                let motion = pivot_motion(
                    origin,
                    Quat::IDENTITY,
                    Vec3::Y * angle,
                    ColliderTransform {
                        translation: Vec3::new(0.0, 1.3, grip_z),
                        ..default()
                    },
                )
                .unwrap();
                // 绕世界 Y 轴转动保持每个点的高度，箱底全程高于唯一的地面平面。
                assert_eq!(motion.angvel.cross(Vec3::Y), Vec3::ZERO);
                assert!(
                    collider
                        .shape_scaled()
                        .compute_aabb(&motion.position_at_time(0.0))
                        .mins
                        .y
                        > 0.97
                );
                assert!(!intersects_at(
                    &motion,
                    &collider,
                    &ground,
                    Pose::IDENTITY,
                    0.0,
                ));
                assert!(!intersects_at(
                    &motion,
                    &collider,
                    &ground,
                    Pose::IDENTITY,
                    1.0,
                ));
                assert!(
                    !path_hits(&motion, &collider, &ground, Pose::IDENTITY),
                    "Clear turn above mesh was blocked: origin={origin:?}, angle={angle}, initial_contact={:?}, default_nonlinear={:?}",
                    DefaultQueryDispatcher.contact(
                        &motion.position_at_time(0.0).inverse(),
                        collider.shape_scaled().as_ref(),
                        ground.shape_scaled().as_ref(),
                        0.0,
                    ),
                    DefaultQueryDispatcher.cast_shapes_nonlinear(
                        &motion,
                        collider.shape_scaled().as_ref(),
                        &NonlinearRigidMotion::constant_position(Pose::IDENTITY),
                        ground.shape_scaled().as_ref(),
                        0.0,
                        1.0,
                        true,
                    ),
                );
            }
        }
    }

    #[test]
    fn clear_convex_box_turn_above_planar_mesh_keeps_the_carry() {
        assert_clear_turn_above_mesh(Collider::cuboid(0.6, 0.6, 0.6), -0.48);
    }

    #[test]
    fn clear_compound_box_turn_above_planar_mesh_keeps_the_carry() {
        assert_clear_turn_above_mesh(
            Collider::compound(vec![(
                Vec3::new(0.0, 0.01625, 0.01625),
                Quat::IDENTITY,
                Collider::cuboid(0.84, 0.6825, 0.8145),
            )]),
            -0.62,
        );
    }

    #[test]
    fn capsule_sweep_respects_clearance_from_either_triangle_winding() {
        let capsule = Collider::capsule(0.1, 0.3);
        let start = Transform::from_xyz(0.0, 0.251, -0.25);
        let yaw = Quat::from_rotation_y(FRAC_PI_2);
        let clear = pose_motion(
            start,
            Transform::from_xyz(0.0, 0.251, 0.25).with_rotation(yaw),
        )
        .unwrap();
        let blocked = pose_motion(
            start,
            Transform::from_xyz(0.0, 0.20, 0.25).with_rotation(yaw),
        )
        .unwrap();
        let a = Vec3::new(-2.0, 0.0, -2.0);
        let b = Vec3::new(2.0, 0.0, -2.0);
        let c = Vec3::new(0.0, 0.0, 2.0);

        for triangle in [Collider::triangle(a, b, c), Collider::triangle(a, c, b)] {
            // 胶囊底部离地 1 毫米时能平行转过；下降穿入应被拦住，与三角面法线方向无关。
            assert!(!path_hits(&clear, &capsule, &triangle, Pose::IDENTITY));
            assert!(!intersects_at(
                &blocked,
                &capsule,
                &triangle,
                Pose::IDENTITY,
                0.0,
            ));
            assert!(intersects_at(
                &blocked,
                &capsule,
                &triangle,
                Pose::IDENTITY,
                1.0,
            ));
            assert!(path_hits(&blocked, &capsule, &triangle, Pose::IDENTITY));
        }
    }

    #[test]
    fn new_triangle_contact_does_not_use_the_existing_contact_margin() {
        let collider = Collider::cuboid(0.4, 0.4, 0.4);
        let wall = Collider::trimesh(
            vec![
                Vec3::new(0.0, 0.0, -2.0),
                Vec3::new(0.0, 2.0, -2.0),
                Vec3::new(0.0, 1.0, 2.0),
            ],
            vec![[0, 1, 2]],
        );
        // 起点分离 0.2mm，终点新穿入 0.2mm；新碰撞不能套用已有接触的 1mm 余量。
        for rotation in [Quat::IDENTITY, Quat::from_rotation_y(1.0e-5)] {
            // 微小转角确保非线性分支也不能把新墙接触借作已有接触余量。
            let motion = pose_motion(
                Transform::from_xyz(0.2002, 1.0, 0.0),
                Transform::from_xyz(0.1998, 1.0, 0.0).with_rotation(rotation),
            )
            .unwrap();
            assert!(!intersects_at(
                &motion,
                &collider,
                &wall,
                Pose::IDENTITY,
                0.0,
            ));
            assert!(intersects_at(
                &motion,
                &collider,
                &wall,
                Pose::IDENTITY,
                1.0,
            ));
            assert!(path_hits(&motion, &collider, &wall, Pose::IDENTITY));
        }
    }

    #[test]
    fn pickup_lifts_from_ground_but_cannot_pass_through_a_ceiling() {
        let collider = Collider::cuboid(0.6, 0.6, 0.6);
        let start = Transform::from_xyz(0.0, 0.2999, -0.9);
        let end = Transform::from_xyz(0.0, 1.8, -0.48);
        let motion = pose_motion(start, end).unwrap();
        let ground = Collider::compound(vec![(
            Vec3::NEG_Y * 0.1,
            Quat::IDENTITY,
            Collider::cuboid(4.0, 0.2, 4.0),
        )]);
        assert!(intersects_at(
            &motion,
            &collider,
            &ground,
            Pose::IDENTITY,
            0.0
        ));
        assert!(!path_hits(&motion, &collider, &ground, Pose::IDENTITY));
        let room = Collider::compound(vec![
            (
                Vec3::NEG_Y * 0.1,
                Quat::IDENTITY,
                Collider::cuboid(4.0, 0.2, 4.0),
            ),
            (
                Vec3::Y * 1.1,
                Quat::IDENTITY,
                Collider::cuboid(4.0, 0.1, 4.0),
            ),
        ]);
        assert!(!intersects_at(
            &motion,
            &collider,
            &room,
            Pose::IDENTITY,
            1.0
        ));
        assert!(path_hits(&motion, &collider, &room, Pose::IDENTITY));
    }

    #[test]
    fn pickup_translation_and_rotation_hit_between_clear_endpoints() {
        let start = Transform::from_xyz(-1.0, 1.3, 0.0);
        let end =
            Transform::from_xyz(1.0, 1.3, 0.0).with_rotation(Quat::from_rotation_y(FRAC_PI_2));
        let motion = pose_motion(start, end).unwrap();
        let offset = Vec3::new(0.25, 0.0, 0.0);
        let collider = Collider::compound(vec![(
            offset,
            Quat::IDENTITY,
            Collider::cuboid(0.04, 0.04, 0.04),
        )]);
        let obstacle = Collider::cuboid(0.0002, 0.4, 0.1);
        let pose = Pose::from_parts(motion.position_at_time(0.371) * offset, Quat::IDENTITY);
        assert!(!intersects_at(&motion, &collider, &obstacle, pose, 0.0));
        assert!(!intersects_at(&motion, &collider, &obstacle, pose, 1.0));
        assert!(path_hits(&motion, &collider, &obstacle, pose));
    }

    #[test]
    fn compound_geometry_and_local_rotation_follow_the_same_pivot() {
        let local = ColliderTransform {
            rotation: Quat::from_rotation_y(0.3),
            ..local_grip()
        };
        let motion = rotation_motion(
            Vec3::ZERO,
            Quat::IDENTITY,
            Quat::from_rotation_y(PI - 0.001),
            local,
        )
        .unwrap();
        let offset = Vec3::new(0.0, 0.0, 0.45);
        let collider = Collider::compound(vec![(
            offset,
            Quat::IDENTITY,
            Collider::cuboid(0.04, 0.04, 0.04),
        )]);
        let obstacle = Collider::cuboid(0.01, 0.3, 0.01);
        let pose = Pose::from_parts(motion.position_at_time(0.5) * offset, Quat::IDENTITY);
        assert!(!intersects_at(&motion, &collider, &obstacle, pose, 0.0));
        assert!(!intersects_at(&motion, &collider, &obstacle, pose, 1.0));
        assert!(path_hits(&motion, &collider, &obstacle, pose));
    }

    fn query_app() -> App {
        let mut app = App::new();
        configure_feature_order(&mut app);
        // 只运行固定物理与空间索引，不安装窗口后端或渲染插件。
        app.add_plugins((MinimalPlugins, TransformPlugin, PhysicsPlugins::default()))
            .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
        app.finish();
        app.cleanup();
        app.update();
        app
    }

    fn spawn_obstacle(app: &mut App, position: Vec3) -> Entity {
        app.world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(0.1, 0.4, 0.0002),
                Transform::from_translation(position),
                world_collision_layers(),
            ))
            .id()
    }

    fn query_blocked(app: &mut App, excluded: &[Entity]) -> bool {
        let mut state = SystemState::<CarryRotationQuery>::new(app.world_mut());
        state.get(app.world()).unwrap().rotation_path_blocked(
            &Collider::cuboid(0.04, 0.04, 0.04),
            Vec3::ZERO,
            Quat::IDENTITY,
            Quat::from_rotation_y(PI),
            local_grip(),
            excluded,
        )
    }

    #[test]
    fn stationary_pose_and_yaw_do_not_report_existing_contact_as_new_obstruction() {
        let mut app = query_app();
        let grip = local_grip();
        spawn_obstacle(&mut app, grip.translation);
        app.update();

        let mut state = SystemState::<CarryRotationQuery>::new(app.world_mut());
        let collision = state.get(app.world()).unwrap();
        let collider = Collider::cuboid(0.04, 0.04, 0.04);
        let pose = Transform::from_translation(grip.translation);
        assert!(!collision.pose_path_blocked(&collider, pose, pose, &[]));
        assert!(!collision.rotation_path_blocked(
            &collider,
            Vec3::ZERO,
            Quat::IDENTITY,
            Quat::IDENTITY,
            grip,
            &[],
        ));
        assert!(!collision.yaw_path_blocked(&collider, Vec3::ZERO, Quat::IDENTITY, 0.0, grip, &[]));
    }

    #[test]
    fn spatial_candidates_exclude_own_body_and_sensors() {
        let mut app = query_app();
        let middle = motion_to(PI).position_at_time(0.5).translation;
        let holder = spawn_obstacle(&mut app, Vec3::ZERO);
        let attached = app
            .world_mut()
            .spawn((
                Collider::cuboid(0.1, 0.4, 0.0002),
                ColliderOf { body: holder },
                ColliderTransform {
                    translation: middle,
                    ..default()
                },
                Transform::from_translation(middle),
                world_collision_layers(),
            ))
            .id();
        let sensor = spawn_obstacle(&mut app, middle);
        app.world_mut().entity_mut(sensor).insert(Sensor);
        app.update();
        assert_eq!(
            app.world().get::<ColliderOf>(attached).unwrap().body,
            holder
        );
        assert!(!query_blocked(&mut app, &[holder]));
        spawn_obstacle(&mut app, middle);
        app.update();
        assert!(query_blocked(&mut app, &[holder]));
    }

    #[test]
    fn blocked_result_survives_static_and_dynamic_tree_traversal() {
        for dynamic_blocker in [false, true] {
            let mut app = query_app();
            let middle = motion_to(PI).position_at_time(0.5).translation;
            let blocker = spawn_obstacle(&mut app, middle);
            let clear = spawn_obstacle(&mut app, Vec3::new(-middle.x, middle.y, middle.z));
            let dynamic = if dynamic_blocker { blocker } else { clear };
            app.world_mut()
                .entity_mut(dynamic)
                .insert((RigidBody::Dynamic, GravityScale(0.0)));
            app.update();
            assert!(query_blocked(&mut app, &[]), "{dynamic_blocker}");
        }
    }

    #[test]
    fn disabled_collider_changes_queries_without_an_extra_physics_step() {
        let mut app = query_app();
        let middle = motion_to(PI).position_at_time(0.5).translation;
        let obstacle = spawn_obstacle(&mut app, middle);
        app.update();
        assert!(query_blocked(&mut app, &[]));
        let simulated = app.world().resource::<Time<Fixed>>().elapsed();
        app.world_mut()
            .entity_mut(obstacle)
            .insert(ColliderDisabled);
        app.world_mut().flush();
        assert!(!query_blocked(&mut app, &[]));
        app.world_mut()
            .entity_mut(obstacle)
            .remove::<ColliderDisabled>();
        app.world_mut().flush();
        assert!(query_blocked(&mut app, &[]));
        assert_eq!(app.world().resource::<Time<Fixed>>().elapsed(), simulated);
    }

    #[test]
    fn many_signed_turns_cover_both_sides_with_a_bounded_sweep() {
        let mut app = query_app();
        let left = spawn_obstacle(&mut app, Vec3::new(-1.0, 1.3, 0.0));
        let right = spawn_obstacle(&mut app, Vec3::new(1.0, 1.3, 0.0));
        app.update();
        let mut state = SystemState::<CarryRotationQuery>::new(app.world_mut());
        let query = state.get(app.world()).unwrap();
        let collider = Collider::cuboid(0.04, 0.04, 0.04);
        for angle in [1000.0 * TAU + 0.3, -1000.0 * TAU - 0.3] {
            assert!(query.yaw_path_blocked(
                &collider,
                Vec3::ZERO,
                Quat::IDENTITY,
                angle,
                local_grip(),
                &[left],
            ));
            assert!(query.yaw_path_blocked(
                &collider,
                Vec3::ZERO,
                Quat::IDENTITY,
                angle,
                local_grip(),
                &[right],
            ));
        }
    }

    #[test]
    fn reported_blocker_matches_the_requested_turn_side() {
        let mut app = query_app();
        let left = spawn_obstacle(&mut app, Vec3::new(-1.0, 1.3, 0.0));
        let right = spawn_obstacle(&mut app, Vec3::new(1.0, 1.3, 0.0));
        app.update();
        let mut state = SystemState::<CarryRotationQuery>::new(app.world_mut());
        let query = state.get(app.world()).unwrap();
        let collider = Collider::cuboid(0.04, 0.04, 0.04);
        for (angle, expected) in [(PI, left), (-PI, right)] {
            assert_eq!(
                query.yaw_path_blocker(
                    &collider,
                    Vec3::ZERO,
                    Quat::IDENTITY,
                    angle,
                    local_grip(),
                    &[],
                ),
                Some(expected),
            );
            assert_eq!(
                query.yaw_path_blocker(
                    &collider,
                    Vec3::ZERO,
                    Quat::IDENTITY,
                    angle,
                    local_grip(),
                    &[expected],
                ),
                None,
            );
        }
    }

    fn wall_probe_boxes() -> [(Collider, f32, f32); 2] {
        [
            (Collider::cuboid(0.6, 0.6, 0.6), -0.48, 0.3),
            (
                Collider::compound(vec![(
                    Vec3::new(0.0, 0.01625, 0.01625),
                    Quat::IDENTITY,
                    Collider::cuboid(0.84, 0.6825, 0.8145),
                )]),
                -0.62,
                0.42,
            ),
        ]
    }

    fn wall_probe_motion(origin: Vec3, grip_z: f32, angle: f32) -> NonlinearRigidMotion {
        pivot_motion(
            origin,
            Quat::IDENTITY,
            Vec3::Y * angle,
            ColliderTransform {
                translation: Vec3::new(0.0, 1.3, grip_z),
                ..default()
            },
        )
        .unwrap()
    }

    fn assert_clear_wall_probe(
        motion: &NonlinearRigidMotion,
        collider: &Collider,
        wall: &Collider,
    ) {
        assert!(!intersects_at(motion, collider, wall, Pose::IDENTITY, 0.0));
        assert!(!intersects_at(motion, collider, wall, Pose::IDENTITY, 1.0));
        let closest = collider.shape_scaled().as_support_map().map(|cube| {
            let triangle = wall.shape_scaled().as_trimesh().unwrap().triangle(0);
            let relative = motion.position_at_time(0.0);
            (
                DefaultQueryDispatcher.closest_points(
                    &relative,
                    &triangle,
                    collider.shape_scaled().as_ref(),
                    f32::MAX,
                ),
                details::closest_points_support_map_support_map(
                    &relative,
                    &triangle,
                    cube,
                    f32::MAX,
                ),
            )
        });
        assert!(
            !path_hits(motion, collider, wall, Pose::IDENTITY),
            "Clear wall path was blocked: shape={:?}, angle={}, start={:?}, closest_default_gjk={closest:?}, default_nonlinear={:?}",
            collider.shape_scaled().shape_type(),
            motion.angvel.y,
            motion.position_at_time(0.0),
            DefaultQueryDispatcher.cast_shapes_nonlinear(
                motion,
                collider.shape_scaled().as_ref(),
                &NonlinearRigidMotion::constant_position(Pose::IDENTITY),
                wall.shape_scaled().as_ref(),
                0.0,
                1.0,
                true,
            ),
        );
    }

    #[test]
    fn near_wall_turning_away_from_large_triangle_has_no_contact() {
        let wall = Collider::trimesh(
            vec![
                Vec3::new(0.0, -20.0, -20.0),
                Vec3::new(0.0, 20.0, -20.0),
                Vec3::new(0.0, 0.0, 20.0),
            ],
            vec![[0, 1, 2]],
        );
        for (collider, grip_z, half_x) in wall_probe_boxes() {
            let origin = Vec3::new(half_x + 0.0002, 0.0, 0.0);
            let bounds = collider.shape_scaled().compute_local_aabb();
            assert!(bounds.maxs.z + grip_z < 0.0);
            // 全弧角度在 [-PI, 0]：每个点原局部 Z<0，绕 Y 转离时 X>=origin.x-half_x。
            assert!(origin.x - half_x > 0.00019);
            for angle in [-0.001, -0.1, -FRAC_PI_2, -PI + 0.00001] {
                assert_clear_wall_probe(
                    &wall_probe_motion(origin, grip_z, angle),
                    &collider,
                    &wall,
                );
            }
            // 同一微转反方向必须真正撞墙，不能通过忽略墙让无接触探针假通过。
            assert!(path_hits(
                &wall_probe_motion(origin, grip_z, 0.001),
                &collider,
                &wall,
                Pose::IDENTITY,
            ));
        }
    }

    fn finite_triangle_probe(vertices: [Vec3; 3]) {
        let wall = Collider::trimesh(vertices.to_vec(), vec![[0, 1, 2]]);
        assert!(vertices.iter().all(|point| point.z >= 0.0));
        for (collider, grip_z, _) in wall_probe_boxes() {
            let bounds = collider.shape_scaled().compute_local_aabb();
            let radius = [
                Vec2::new(bounds.mins.x, bounds.mins.z + grip_z),
                Vec2::new(bounds.mins.x, bounds.maxs.z + grip_z),
                Vec2::new(bounds.maxs.x, bounds.mins.z + grip_z),
                Vec2::new(bounds.maxs.x, bounds.maxs.z + grip_z),
            ]
            .into_iter()
            .map(|point| point.length())
            .fold(0.0_f32, f32::max);
            let origin = Vec3::new(0.0, 0.0, -radius - 0.02);
            // 绕 Y 的水平半径恒定，所有形状点全弧 Z<=-0.02，而真实三角片所有点 Z>=0。
            // 形状跨过墙的无限 X 平面也不能与有限片相交；这里证明整段，未用姿态采样作替代。
            assert!(origin.z + radius < -0.019);
            for angle in [0.001, -0.001, FRAC_PI_2, -PI, TAU] {
                assert_clear_wall_probe(
                    &wall_probe_motion(origin, grip_z, angle),
                    &collider,
                    &wall,
                );
            }
        }
    }

    #[test]
    fn finite_triangle_edge_stays_clear_over_the_complete_turn() {
        finite_triangle_probe([
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 4.0, 0.0),
            Vec3::new(0.0, 2.0, 4.0),
        ]);
    }

    #[test]
    fn finite_triangle_line_stays_clear_over_the_complete_turn() {
        finite_triangle_probe([
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(0.0, 4.0, 0.0),
        ]);
    }

    #[test]
    fn finite_triangle_point_and_thin_line_stay_clear_over_the_complete_turn() {
        finite_triangle_probe([Vec3::new(0.0, 1.3, 0.0); 3]);
        finite_triangle_probe([
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 4.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0000001),
        ]);
    }
}
