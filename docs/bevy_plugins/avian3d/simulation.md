# Avian3D 模拟、位姿与调度

## 刚体与施力

`RigidBody::Dynamic` 接受重力、外力和碰撞响应。`RigidBody::Kinematic` 可通过设定速度运动并推动动态刚体，运动由调用方控制。`RigidBody::Static` 用于地面等固定障碍。全局重力由 `Gravity` 资源提供，单个刚体可用 `GravityScale` 调整。 [RigidBody](https://docs.rs/avian3d/0.8.0/avian3d/dynamics/rigid_body/enum.RigidBody.html) · [重力与配置](https://docs.rs/avian3d/0.8.0/avian3d/#configuration)

在 `Query` 中用 `Forces` 施力。`apply_linear_acceleration` 接收加速度，Avian 在物理步内积分并在步后清除累积值。`apply_linear_impulse` 接收冲量，调用时按质量改变速度，适用于一次性动作。两者都直接传入各自物理量，预先乘固定步时长会改变效果。 [Forces 用法](https://docs.rs/avian3d/0.8.0/avian3d/dynamics/rigid_body/forces/index.html) · [项目角色运动](../../architecture/character.md#接地移动与跳跃)

## 模拟位姿与显示位姿

`Position` 和 `Rotation` 保存物理世界空间位姿，`Transform` 对父实体使用局部坐标。常规生成可以用 `Transform` 指定初始位姿，由 `PhysicsTransformPlugin` 同步。求解后的碰撞或运动逻辑可读取 `Position` 和 `Rotation`。启用 `TranslationInterpolation` 或 `RotationInterpolation` 时，显示使用插值后的 `Transform`，两份位姿在帧间可以不同。 [Position](https://docs.rs/avian3d/0.8.0/avian3d/physics_transform/struct.Position.html) · [插值插件](https://docs.rs/avian3d/0.8.0/avian3d/interpolation/struct.PhysicsInterpolationPlugin.html)

附属碰撞体的 `ColliderTransform.translation` 和 `.rotation` 相对其所属刚体，`.scale` 表示全局缩放。由刚体位姿和局部偏移计算碰撞体世界位置时，先将偏移按刚体旋转，再加刚体位置。也可以从碰撞体的 `Position` 和 `Rotation` 直接读取物理世界位姿。 [ColliderTransform](https://docs.rs/avian3d/0.8.0/avian3d/collision/collider/collider_transform/struct.ColliderTransform.html) · [项目持物位姿](../../architecture/item_interaction.md#固定模拟与显示)

## 固定步与系统顺序

`PhysicsPlugins::default()` 在 `FixedPostUpdate` 配置 `PhysicsSystems`。`StepSimulation` 在同一固定步内运行嵌套的 `PhysicsSchedule`，其中 `PhysicsStepSystems` 组织碰撞检测、求解和其他内部阶段。与 `PhysicsSystems` 的 `.before()` 或 `.after()` 依赖应注册在插件组采用的外层调度中。 [PhysicsSystems](https://docs.rs/avian3d/0.8.0/avian3d/schedule/enum.PhysicsSystems.html) · [PhysicsSchedule](https://docs.rs/avian3d/0.8.0/avian3d/schedule/struct.PhysicsSchedule.html)

| 阶段 | 在默认配置下安排系统 |
| --- | --- |
| `FixedUpdate` 或 `FixedPostUpdate` 中的 `Prepare` 之前 | 提交本步求解需要的运动命令。用系统顺序保证 `Commands` 在消费者执行前已应用。 |
| `FixedPostUpdate` 中的 `StepSimulation` 之后 | 读取本步求解的速度和接触结果。 |
| `FixedPostUpdate` 中的 `Writeback` 之后 | 读取本步写回的 `Transform`，或在外层调度读取更新后的空间查询数据。 |

默认外层调度由 Bevy 的 `Time<Fixed>` 驱动，一帧可能没有固定步，也可能运行多个固定步。Avian 用当前时钟的增量乘以 `Time<Physics>` 的相对速度作为物理步长，并在 `PhysicsSchedule` 执行期间将通用的 `Time` 切换为物理时钟。求解器再按 `SubstepCount` 切分物理步，子步数控制步内求解次数。 [物理时钟](https://docs.rs/avian3d/0.8.0/avian3d/schedule/struct.Physics.html) · [SubstepCount](https://docs.rs/avian3d/0.8.0/avian3d/dynamics/solver/schedule/struct.SubstepCount.html)

`Time<Physics>::pause()` 设置暂停标记，保留当前增量。0.8.0 的 `StepSimulation` 仍会用非零增量运行一次 `PhysicsSchedule`，随后将暂停时钟的增量清零。要从下一步开始立即暂停，在调用 `pause()` 后用 `advance_by(Duration::ZERO)` 清除已有增量。项目中的状态与时钟门控见[应用流程架构](../../architecture/game_flow.md#菜单与会话生命周期)。 [Avian 0.8.0 调度源码](https://docs.rs/avian3d/0.8.0/src/avian3d/schedule/mod.rs.html)
