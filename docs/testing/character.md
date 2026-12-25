# character 测试

测试分层、运行方式与执行边界见[测试指南](README.md)。

## 无窗口集成验证

运行 `cargo test --locked character::tests`，并结合 [场景与物理验证](scene_assembly.md)。

这些检查覆盖组件、资源、层级和物理结果。应用级条件与脚本覆盖见[物理交互验收](app-acceptance.md#物理交互)。

身体静置足够时间后须进入 `Sleeping`，继续静置时须保持休眠。随后主动移动、跳跃或外部冲量必须在首个真实固定步改变位移与速度。角色在平地从静止开始移动时，首步横向位移等于步首冲量带来的速度增量乘以固定步长。检查物理回写后的速度和位置。

角色回归明确断言休眠、持续静置及移动后同一步唤醒和积分。跳跃与外部冲量回归在静置后确认接地，但未先断言 `Sleeping`，因此不能据此确认休眠后跳跃或冲量的首步行为已覆盖。

高速薄墙及动态身体 CCD 的具名回归由 [物理测试](physics.md#高速碰撞回归)维护。

## 持刀移动轨迹验收

运行 `cargo test --locked --lib trajectory_tests -- --nocapture`。使用普通场景的默认运动参数和真实键鼠动作，在 60 Hz 下重放地面从静止按 W 加速到全速并松键减速的过程，以及左右横移转向、仅转向与直行四种单跳。根据公开的 CS2 参数和固定步模型，从物理回写后逐步对照位置和速度。单跳还记录首次支撑冲量与接地探测恢复时间。

设置 `DEMO_TRAJECTORY_ARTIFACTS=1` 可导出 `tmp/issue-78/ground-trajectory.csv` 和 `tmp/issue-78/jump-trajectory.csv`。`demo::trajectory` 的调试日志记录每步输入、位置和速度，并汇总各组单跳的最大偏差及触地区间。 [验收阈值](https://github.com/fedoraiver/demo/issues/78#测试决定)
