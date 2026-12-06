# inspector 测试

[测试指南](README.md)说明分层与执行边界。世界检查器的窗口专项使用 `demo-inspector`。[启动命令](../../README.md#运行)

## 无窗口集成验证

在仓库根运行以下检查。[输入回归](../../src/first_person/tests.rs)覆盖模式切换、Egui 输入转发、输入上下文与组件状态。[检查器插件回归](../../src/inspector/tests.rs)确认相机重建后仍有主 Egui 上下文。

```powershell
cargo test --locked -p demo-inspector --bin demo-inspector first_person::tests::pose_tests::capture_tests
cargo test --locked -p demo-inspector --bin demo-inspector inspector::tests
```

## 世界检查器验收

按[玩家指南](../player-guide.md#世界检查器)结束正在进行的输入手势，再操作检查器。

1. **INSPECT-01** 选择 `Start Game` 并运行时应显示 `World Inspector`；主菜单、暂停及从暂停打开的设置／帮助均隐藏检查器。展开 `Entities`、`Resources`、`Assets`，确认能找到人物、方块和相机，以及 `PrototypeConfig`、网格和材质。人物组件应可查看移动意图和运动状态，相机组件应可展开 `MouseLookState`。
2. **INSPECT-02** 按 F3 后将光标移到面板并点击、拖动或滚动，应保持光标自由，镜头不转动。把面板拖到窗口中央后结束交互。按 F3 恢复游戏控制后，持续移动并点击左键，人物应持续移动，面板字段应保持原值。再次按 F3 后应能正常点击和编辑。每次切换前按 [世界检查器](../player-guide.md#世界检查器) 结束输入手势。
3. **INSPECT-03** 在检查器的可编辑文本字段内按 W、E 或空格，字符应进入字段，静止人物的位置和持有状态应保持稳定。完成编辑并点击空白处移除字段焦点、关闭菜单，松开其他键鼠后按 F3，游戏控制应恢复且镜头不跳转。随后重新按 W、E 或空格应正常响应。
4. **INSPECT-04** 检查本次会话日志，启动时应包含来自 `demo::inspector` 的 `World inspector enabled`，字段为 `plugin="WorldInspectorPlugin"` 与 `reason="initialization"`。这表示检查器插件注册，即使启动主菜单未显示面板也应输出；开始、暂停、恢复及重新进入游戏不重复输出该初始化记录。上下文停用与恢复应记录输入状态变化，正常退出后历史会话文件保留。
5. **INSPECT-05** 展开人物和方块根实体的物理运动组件与 `Transform`，结束交互后按 F3 恢复游戏控制，移动、持握或释放箱体时检查速度和位置变化；箱体静止后运动变化应停止。组件标题的金色边框依据 Bevy 变化标记，插值系统和持续可变访问也可能保持高亮，不能据此单独判断箱体仍在运动。
6. **PHYS-07** 按 [世界检查器](../player-guide.md#世界检查器) 的切换前约束结束交互，再按 F3，光标应显示，游戏模拟仍运行，WASD／空格／E 和鼠标位移均不控制角色。再次按 F3 恢复游戏控制，检查器仍显示。切换到其他窗口后应释放鼠标，回到游戏窗口后仍需按 F3 恢复。恢复时镜头不应因释放期间的位移突然跳转。对应的捕获和释放日志应与 F3 和失焦步骤一致。Esc 的暂停与恢复另按[菜单验收步骤](ui.md#英文菜单与暂停验收)检查。
