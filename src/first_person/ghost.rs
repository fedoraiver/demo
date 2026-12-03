//! 固定步切换幽灵飞行、卸载持物并按当前观察方向驱动角色。

use avian3d::prelude::{
    ColliderDisabled, CollisionLayers, RigidBody, Sensor, SpatialQuery, SpatialQueryFilter,
    WakeBody,
};

use super::*;
use crate::character::CharacterMotion;

const GHOST_FLIGHT_SPEED_MPS: f32 = 24.0;

/// 切换前处理当前持物和身体；固定步开始后才消费请求，避免零固定步帧丢失按键。
pub(super) fn update_ghost_mode(
    mut commands: Commands,
    spatial: SpatialQuery,
    colliders: Query<(Option<&CollisionLayers>, Has<Sensor>), Without<ColliderDisabled>>,
    items: Query<(
        &Position,
        &Rotation,
        &Transform,
        &LinearVelocity,
        &AngularVelocity,
    )>,
    mut characters: Query<
        (
            Entity,
            &Position,
            &Rotation,
            &Collider,
            Option<&CollisionLayers>,
            &RigidBody,
            Has<ColliderDisabled>,
            &mut CharacterIntent,
            &mut CharacterMotion,
            Option<&GhostMode>,
            Option<&HoldingItems>,
        ),
        With<Character>,
    >,
) {
    for (
        character,
        position,
        rotation,
        collider,
        layers,
        body,
        collider_disabled,
        mut intent,
        mut motion,
        ghost,
        holding,
    ) in &mut characters
    {
        if !intent.ghost_toggle_pending {
            continue;
        }
        intent.ghost_toggle_pending = false;
        if let Some(ghost) = ghost {
            if !ghost.collider_was_disabled {
                let layers = layers.copied().unwrap_or_default();
                let filter = SpatialQueryFilter::from_mask(layers.filters)
                    .with_excluded_entities([character]);
                let mut blocker = None;
                spatial.shape_intersections_callback(
                    collider,
                    position.0,
                    rotation.0,
                    &filter,
                    |entity| {
                        if let Ok((other_layers, sensor)) = colliders.get(entity)
                            && !sensor
                            && layers.interacts_with(other_layers.copied().unwrap_or_default())
                        {
                            blocker = Some(entity);
                            return false;
                        }
                        true
                    },
                );
                if let Some(blocker) = blocker {
                    info!(target: "demo::gameplay", ?character, ?blocker, position = ?position.0,
                        reason = "ghost_exit_overlap", "Ghost mode exit blocked");
                    continue;
                }
            }
            // 恢复身体类型后再让 Avian 将角色胶囊登记到对应的碰撞树。
            let mut entity = commands.entity(character);
            entity.insert(ghost.body_before).remove::<GhostMode>();
            if !ghost.collider_was_disabled {
                entity.remove::<ColliderDisabled>();
            }
        } else {
            if let Some(holding) = holding {
                for item in holding.iter() {
                    if let Ok((position, rotation, transform, velocity, angular)) = items.get(item)
                    {
                        release_item(
                            &mut commands,
                            item,
                            Transform::from_translation(position.0)
                                .with_rotation(rotation.0)
                                .with_scale(transform.scale),
                            velocity.0,
                            angular.0,
                            "ghost_mode_entered",
                        );
                    }
                }
            }
            // 先停用胶囊再改变刚体类型，Avian 继续负责速度积分与呈现插值。
            commands.entity(character).insert(ColliderDisabled).insert((
                GhostMode {
                    body_before: *body,
                    collider_was_disabled: collider_disabled,
                },
                RigidBody::Kinematic,
            ));
        }
        intent.jump_pending = false;
        intent.interact_pending = false;
        motion.grounded = false;
        commands
            .entity(character)
            .insert((LinearVelocity::ZERO, AngularVelocity::ZERO));
        commands.queue(WakeBody(character));
        info!(target: "demo::gameplay", ?character, position = ?position.0,
            before = ghost.is_some(), after = ghost.is_none(), reason = "ghost_toggle_action",
            "Character ghost mode changed");
    }
}

/// W/S 跟随完整观察方向，A/D 保持横移，升降沿世界 Y 轴；失去有效控制时悬停。
pub(super) fn fly_ghosts(
    controllers: Query<(&ControlsCamera, &ContextActivity<GameplayContext>)>,
    cameras: Query<(&FirstPersonCamera, &CameraTarget)>,
    mut ghosts: Query<
        (
            Entity,
            &CharacterIntent,
            Option<&CharacterControllers>,
            &mut LinearVelocity,
        ),
        (With<Character>, With<GhostMode>),
    >,
) {
    for (character, intent, controlling, mut velocity) in &mut ghosts {
        let view = controlling.and_then(|controlling| {
            controlling.iter().find_map(|controller| {
                let (controlled, activity) = controllers.get(controller).ok()?;
                let (view, target) = cameras.get(controlled.camera).ok()?;
                (**activity && target.character == character).then_some(view)
            })
        });
        let target = view.map_or(Vec3::ZERO, |view| {
            let axes = intent.movement;
            let local = Vec3::new(axes.x, 0.0, -axes.y);
            let movement = view.view_rotation() * local + Vec3::Y * intent.flight_vertical;
            movement.clamp_length_max(1.0) * GHOST_FLIGHT_SPEED_MPS
        });
        if velocity.0 != target {
            velocity.0 = target;
        }
    }
}
