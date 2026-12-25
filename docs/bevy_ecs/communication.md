# ECS 通信

## 通信选型

| 需要的行为 | 适用机制 |
| --- | --- |
| 多处提交请求，在指定阶段集中处理 | 用 `Message` 缓冲请求，例如[菜单声音请求 `SoundRequest`](../architecture/audio.md#声音请求与播放)。 |
| 触发时通知全局订阅者 | 用 `Event` 和 `Observer`。普通 `Event` 中的 `Entity` 字段只提供数据。 |
| 向指定实体派发，或沿层级传播 | 用 `EntityEvent` 和 `Observer`，例如[设置页滚轮事件](#evententityevent-与-observer)。 |
| 组件增删时维护索引，或通知其他功能 | 组件所属模块用 Hook 维护不变量，其他功能用 `Observer` 监听[生命周期事件](data.md#component-hook-与-lifecycle-event)。 |
| 消费方停用期间也必须保留请求或业务状态 | 用 `Component` 或 `Resource` 保存状态。每次请求都要处理时，用有明确保留和消费规则的队列。 |

例如，角色用 `CharacterIntent.jump_pending` 记录[跳跃请求](../architecture/first_person.md#动作与相机数据流)。运行中没有固定步时保留请求，消费前的多次请求合并为一次。[进入暂停](../architecture/game_flow.md#菜单与会话生命周期)时清空意图，恢复后不会补跳。

## Message 与耗时工作

- 用 `#[derive(Message)]` 定义请求或通知，由功能 `Plugin` 通过 `add_message::<T>()` 注册并初始化 `Messages<T>`。`MessageWriter<T>` 通过 `ResMut` 独占访问同类型的缓冲。`MessageReader<T>` 以 `Res` 访问缓冲，遍历时推进各自的 `Local<MessageCursor<T>>`，多个读取方可以并行。[MessageWriter](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/message/struct.MessageWriter.html) · [MessageReader](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/message/struct.MessageReader.html)
- 只有存在未读 `Message` 时才需要运行的 `System` 可使用 `PopulatedMessageReader<T>`。没有未读 `Message` 时也要执行其他工作的 `System` 使用 `MessageReader<T>`。`run_if(on_message::<T>)` 会推进 Run Condition 自己的读取进度，处理 `System` 的 `MessageReader<T>` 有独立的进度。[PopulatedMessageReader](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/message/struct.PopulatedMessageReader.html) · [on_message](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/schedule/common_conditions/fn.on_message.html)
- 多个 `System` 需要执行同类高开销或副作用显著的工作时，各生产者用 `Message` 发送意图，由一个 `System` 在指定的 `Schedule` 阶段统一处理。处理前校验当前状态，按业务语义决定保留顺序、合并或去重，并处理失效目标及必要的结果反馈。需要在当前调用点立即判断时，可先计算并保留结果，再把允许延迟的副作用交给负责处理的 `System`。[音频播放](../../src/audio/playback.rs)

### 消息的可见性与保留期

`MessageWriter<T>::write` 直接写入缓冲。要求在同一次 `Schedule` 执行中读到本次写入时，[显式安排先写后读](scheduling.md#schedule-与-deferred-commands)。`Messages<T>::update` 轮换双缓冲，写入后的第二次轮换会清除该消息，即使某个读取方尚未读取。[Messages](https://docs.rs/bevy/0.20.1/bevy/ecs/message/struct.Messages.html)

跨 `Update` 与 `FixedUpdate` 传递消息时，核对读写阶段和缓冲实际轮换次数。安装 `TimePlugin` 的默认调度在 `FixedPostUpdate` 发出就绪信号，下一次 `First` 才执行消息维护。同一帧的多个固定步共用一个就绪标记，连续没有固定步时，缓冲可能多帧不轮换。[TimePlugin](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_time/src/lib.rs#L100-L104) · [消息维护条件](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_ecs/src/message/update.rs#L16-L56) · [组件移除记录的轮换](data.md#读取移除记录)

## Event、EntityEvent 与 Observer

- 触发 `EntityEvent` 时明确目标。默认派发先执行全局 `Observer`，再执行绑定到目标的 `Observer`。[EntityEvent](https://docs.rs/bevy/0.20.1/bevy/ecs/event/trait.EntityEvent.html)
- `Observer` 通过 `On<T>` 接收 `Event`，由独立的 `Entity` 承载。项目注册的全局与目标 `Observer` 都在初始装配时提供非空的 `Name`，名称说明订阅的职责。全局订阅可在 `Plugin` 中用 `(Name, Observer::new(handler))` 注册，目标订阅通过 `Observer::with_entity` 或保留同等绑定和命名的 `Scene` 装配。绑定的目标全部销毁后，Bevy 会排队清理该 `Observer`。[Observer](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/observer/struct.Observer.html)
- 同一 `Event` 的多个 `Observer` 必须能按任意顺序执行。保持响应简短。需要确定步骤、共同写入或集中处理高开销工作时，建立明确的处理入口或 `Schedule` 流程。
- 层级交互需要 Event Propagation 时，用 `#[entity_event(propagate)]` 声明传播能力，默认沿 `ChildOf` 向上。用 `propagate(true)` 开始传播，或通过 `#[entity_event(propagate, auto_propagate)]` 自动开始。派发时 `event_target()` 随当前目标变化，`original_event_target()` 保留起点，全局 `Observer` 在每一跳都可能运行。用 `propagate(false)` 阻止进入下一跳，当前跳其余的 `Observer` 仍会执行。项目在处理设置页滚轮输入后停止传播，即使滚动位置已达边界。[EntityEvent Propagation](https://docs.rs/bevy/0.20.1/bevy/ecs/event/trait.EntityEvent.html#entityevent-propagation) · [设置滚动区](../../src/ui/scroll.rs)
- `World::trigger` 在调用中执行 `Observer`。`Commands::trigger` 和 `DeferredWorld::trigger` 将触发动作排入 `Command` 队列，在应用时执行 `Observer`。`Observer` 通过 `Commands` 排队的修改在队列应用后可见。手动操作 `World` 的代码需要读到这些修改时，明确安排 `World::flush`。嵌套触发应保持有界，避免 `Event` 循环触发。[World 触发实现](https://docs.rs/bevy_ecs/0.20.1/src/bevy_ecs/observer/mod.rs.html) · [DeferredWorld::trigger](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/world/struct.DeferredWorld.html#method.trigger)

派发实现和进阶 API 见 [Message 与 Event 实现](reference.md#message-与-event-实现)。
