# 角色架构

源码入口见 [character/](../../src/character/mod.rs)。

- **角色业务实体**通过 `Character`、意图与运动组件表达能力，Avian 动态刚体保存物理状态，`Transform` 表达插值呈现。根位于脚底；物理旋转锁定以防倾倒，水平朝向由相机系统同步。

## 接地、移动与跳跃

- `GroundSupport` 读取支撑候选的碰撞层和持握、代理、传感器标记。`GroundedCharacter` 提供角色的物理位置和速度，并更新接地状态。
- `MovingCharacter` 读取角色的移动意图、朝向和接地状态，通过 Avian 的 `Forces` 施加水平加速度。
- `JumpingCharacter` 消费跳跃意图并更新接地状态，通过 `Forces` 施加按角色质量计算的向上冲量。

Avian 在默认固定调度中处理重力、速度积分与碰撞。接地通过脚底球体 shape cast 和地面法线判断，探测按角色的真实碰撞层过滤支撑物，持握箱不会作为角色支撑面；跳跃请求只在接地时施加一次向上冲量，侧面碰墙不能充当地面。移动轴先限制长度再转换为水平目标速度，通过力加速或减速，空中操控力度低于接地时；碰撞与外力可以改变实际速度，斜向输入不会提高目标速度。

`CharacterPlugin` 在 `OnEnter(AppState::MainMenu)` 和 `OnEnter(AppState::Paused)` 清空 `CharacterIntent`。

## 连续碰撞检测

角色使用与自由箱体相同的扫掠和预测邻域配置。半厚度门槛用于避免普通步行频繁扫掠场景碰撞体，并为高速冲量保留保护。[连续碰撞检测配置](physics.md#碰撞检测与重力)
