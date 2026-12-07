# 动作求值参考

## 动作与绑定

上下文实体通过 `Actions<C>` / `ActionOf<C>` 关联动作实体，动作实体通过 `Bindings` / `BindingOf` 关联 Binding 实体。`InputAction::Output` 可用 `bool`、`f32`、`Vec2` 或 `Vec3`，分别表达按钮和一到三轴输入。[InputAction](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/action/trait.InputAction.html) · [Binding](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/binding/index.html)

`InputModifier` 改变值，`InputCondition` 决定触发状态。求值先在各 Binding 上应用 Modifier 和 Condition，再合并最高状态中各绑定的值（`Fired` 优先于 `Ongoing`），默认使用 `Accumulation::Cumulative` 求和。随后在动作上应用其 Modifier 和 Condition。把 Condition 放在 Binding 上可分别判断各输入，把 Condition 放在动作上则判断汇总值。例如第一人称移动用 `preset::cardinal` 将 WASD 映射到二维方向。[求值步骤](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/context/trait.InputContextAppExt.html#method.add_input_context) · [绑定预设](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/preset/index.html) · [项目移动绑定](../../../src/first_person/actions.rs)

## 触发状态与事件

动作事件由相邻两次求值之间的 `TriggerState` 决定。同一次求值可产生多个事件。[ActionEvents](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/action/events/struct.ActionEvents.html)

| 事件 | 状态条件 |
| --- | --- |
| `Start<A>` | 从 `None` 进入 `Ongoing` 或 `Fired`。 |
| `Ongoing<A>` | 本次状态为 `Ongoing`。 |
| `Fire<A>` | 本次状态为 `Fired`。 |
| `Cancel<A>` | 从 `Ongoing` 回到 `None`。 |
| `Complete<A>` | 从 `Fired` 回到 `None`。 |

没有 Condition 时，非零输入使动作保持 `Fired`，每次求值都产生 `Fire`。单独使用 `Press` 时，从未达到阈值到达到阈值只产生一次 `Fire`。持续按住时，下一次求值状态已回到 `None`，因此也会产生 `Complete`。需要在物理输入松开时触发动作可使用 `Release`。[Condition](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/condition/index.html) · [Press](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/condition/press/struct.Press.html)

Observer 从事件的 `context` 取得事件目标，从 `action` 取得动作实体，从 `value` 读取当前输出。系统也可在动作实体上查询带类型的 `Action<A>`、`TriggerState`、`ActionEvents` 和 `ActionTime`。`ActionEvents` 只保存最近一次求值的标志。按控制者查询时，可从该控制者的 `Actions<C>` 遍历其动作实体。[Fire 字段](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/action/events/struct.Fire.html) · [查询动作状态](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/#pull-style-polling-action-state)

## 上下文、消费与焦点

- `ContextActivity<C>` 默认激活。插入 `ContextActivity::<C>::INACTIVE` 后，保留动作和绑定关系，求值将输出归零并把状态转到 `None`，产生相应的 `Complete` 或 `Cancel`。[ContextActivity](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/context/struct.ContextActivity.html)
- 同一 Schedule 内，较高的 `ContextPriority<C>` 优先求值，默认值为 `0`。同优先级时，后登记的实例优先，通常对应后生成的上下文实体。同一上下文中，含较多修饰键的动作优先，例如 `Ctrl+C` 优先于 `C`。[ContextPriority](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/context/struct.ContextPriority.html) · [ActionSettings](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/action/struct.ActionSettings.html)
- `ActionSettings::consume_input` 的默认值为 `false`。显式启用后，最终状态为 `Ongoing` 或 `Fired` 的动作会消费参与合并的绑定，使后续 Enhanced Input 动作从这些输入读到零值。底层 Bevy `ButtonInput` 仍提供设备状态。[consume_input](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/action/struct.ActionSettings.html#structfield.consume_input)
- `require_reset` 默认关闭。启用后，绑定首次激活前要先读到中性输入。上下文停用或移除后，仍按住的绑定可继续被排除，直到输入恢复中性。用它避免切换上下文时，仍按住的同一键触发另一个动作。[require_reset](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/action/struct.ActionSettings.html#structfield.require_reset)
- Bevy `InputFocus` 与 Enhanced Input 独立。要把输入留给 UI，可在求值前调整特定 `ContextActivity<C>`，或用 `ActionSources` 按设备类别控制动作可读取的输入。项目的窗口捕获和编辑行为由各功能定义。[ActionSources](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/context/input_reader/struct.ActionSources.html) · [鼠标捕获与输入归属](../../architecture/first_person.md#鼠标捕获与输入归属) · [菜单状态与请求](../../architecture/ui.md#菜单状态与请求)

## 调度与时间

`add_input_context::<C>()` 在 `PreUpdate` 求值。默认顺序是 Bevy `InputSystems`、`EnhancedInputSystems::Prepare`、`Update`、`Apply`、`Trigger`。`Prepare` 更新仍等待复位的绑定，`Update` 求值，`Apply` 写入带类型的动作值，`Trigger` 将事件排入 `Commands`。需要影响本轮 `require_reset` 的上下文变化应在 `Prepare` 前生效。读取本次动作的带类型值应在 `Apply` 后，需要 Observer 结果时则在 `Trigger` 的延迟命令生效后读取。[EnhancedInputSystems](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/enum.EnhancedInputSystems.html) · [延迟命令](../../bevy_ecs/communication.md#evententityevent-与-observer)

`add_input_context_to::<S, C>()` 可将 `Update`、`Apply`、`Trigger` 放到指定 Schedule，`Prepare` 仍留在 `PreUpdate`。事件与动作状态按所在 Schedule 的运行次数更新。项目把逐帧动作转换为持久意图和有待消费的单次请求，再交给固定模拟。[InputContextAppExt](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/context/trait.InputContextAppExt.html#tymethod.add_input_context_to) · [项目调度与模拟边界](../../architecture/game_flow.md#调度与模拟边界)
