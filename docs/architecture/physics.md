# 物理架构

源码入口见 [physics/](../../src/physics/mod.rs)。

## 休眠身体唤醒

`GamePhysicsPlugin` 的提前唤醒使用 `BodyWakeState` 读取 `Sleeping` 身体的位姿、线速度、角速度和 `SleepTimer` 的变更时刻。任一变更晚于 `LastPhysicsTick` 时，系统排队 `WakeBody` 并在准备求解器前提交。这样跳跃、主动移动与外部冲量在首个固定步参与重力和位置积分。物理自身的回写不会反复唤醒静置物体，正常休眠继续由 Avian 管理。

## 碰撞检测与重力

角色与自由箱体使用 `SweptCcd::default().with_filter(CcdFilter::ALL)`。Avian 按单步运动启用非线性扫掠，默认门槛为所附碰撞体的最小 `ccd_thickness` 的一半。扫掠覆盖静态、运动学和动态刚体，并考虑旋转。两类刚体还设置 `SpeculativeCcd::default()`，按速度扩张预测邻域，使相向高速动态物体互为碰撞候选。

角色或箱体的形状、旋转约束及运动速度变化后须重评门槛，并保留不同水平 yaw 的高速薄墙及无 CCD 穿透对照。 [高速碰撞回归](../testing/physics.md#高速碰撞回归) · [物理交互验收](../testing/app-acceptance.md#物理交互)

运动与尺寸参数以 [PrototypeConfig](../../src/settings/prototype.rs) 的定义和默认值为准；固定步中在 `PrototypeConfig` 变化时将重力同步到物理资源，检查器编辑只影响当前会话。
