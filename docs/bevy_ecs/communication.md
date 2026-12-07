# ECS 通信

## Message 与耗时工作

- 使用 `Message` 缓冲由 `System` 处理的请求或通知。用 `#[derive(Message)]` 定义类型，由功能 `Plugin` 通过 `add_message::<T>()` 注册并初始化 `Messages<T>`。`MessageWriter<T>` 通过 `ResMut` 独占访问同类型的缓冲。`MessageReader<T>` 以 `Res` 访问缓冲，遍历时推进各自的 `Local<MessageCursor<T>>`，多个读取方可以并行。要求在 `Schedule` 的同一次执行中读到本次写入时，显式安排先写后读。[MessageWriter](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/message/struct.MessageWriter.html) · [MessageReader](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/message/struct.MessageReader.html)
- 只有存在未读 `Message` 时才需要运行的 `System` 可使用 `PopulatedMessageReader<T>`。没有未读 `Message` 时也要执行其他工作的 `System` 使用 `MessageReader<T>`。`run_if(on_message::<T>)` 会推进 Run Condition 自己的读取进度，处理 `System` 的 `MessageReader<T>` 有独立的进度。[PopulatedMessageReader](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/message/struct.PopulatedMessageReader.html) · [on_message](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/schedule/common_conditions/fn.on_message.html)
- 多个 `System` 需要执行同类高开销或副作用显著的工作时，各生产者用 `Message` 发送意图，由一个 `System` 在指定的 `Schedule` 阶段统一处理，例如音频模块集中处理 `SoundRequest`。处理前校验当前状态，按业务语义决定保留顺序、合并或去重，并处理失效目标及必要的结果反馈。需要在当前调用点立即判断时，可先计算并保留结果，再把允许延迟的副作用交给负责处理的 `System`。[音频播放](../../src/audio/playback.rs)
- `Messages::update` 轮换双缓冲并清除最旧的一组 `Message`。按默认轮换规则，一条 `Message` 在写入后的第二次 `update` 清除，`System` 停用太久时可能漏读。必须跨停用期保留的请求或业务状态使用 `Component`、`Resource` 或有明确保留与消费规则的队列。跨 `Update` / `FixedUpdate` 传递时核对实际轮换次数与读写阶段，包括一帧执行零次或多次固定步的情况。[Messages](https://docs.rs/bevy/0.20.1/bevy/ecs/message/struct.Messages.html)

## Event、EntityEvent 与 Observer

- 用 `Event` 触发响应，如通知已注册的全局 `Observer`。要定位某个 `Entity` 及其 `Observer` 时，使用 `EntityEvent` 并明确目标。普通 `Event` 的 `Entity` 字段只提供数据。默认的 `EntityEvent` 派发先执行全局 `Observer`，再执行绑定到目标的 `Observer`。[EntityEvent](https://docs.rs/bevy/0.20.1/bevy/ecs/event/trait.EntityEvent.html)
- `Observer` 通过 `On<T>` 接收 `Event`，由独立的 `Entity` 承载。项目注册的全局与目标 `Observer` 都在初始装配时提供非空的 `Name`，名称说明订阅的职责。全局订阅可在 `Plugin` 中用 `(Name, Observer::new(handler))` 注册，目标订阅通过 `Observer::with_entity` 或保留同等绑定和命名的 `Scene` 装配。绑定的目标全部销毁后，Bevy 会排队清理该 `Observer`。[Observer](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/observer/struct.Observer.html)
- 同一 `Event` 的多个 `Observer` 必须能按任意顺序执行。保持响应简短。需要确定步骤、共同写入或集中处理高开销工作时，建立明确的处理入口或 `Schedule` 流程。
- 层级交互需要 Event Propagation 时，用 `#[entity_event(propagate)]` 声明传播能力，默认沿 `ChildOf` 向上。用 `propagate(true)` 开始传播，或通过 `#[entity_event(propagate, auto_propagate)]` 自动开始。派发时 `event_target()` 随当前目标变化，`original_event_target()` 保留起点，全局 `Observer` 在每一跳都可能运行。用 `propagate(false)` 阻止进入下一跳，当前跳其余的 `Observer` 仍会执行。项目在处理设置页滚轮输入后停止传播，即使滚动位置已达边界。[EntityEvent Propagation](https://docs.rs/bevy/0.20.1/bevy/ecs/event/trait.EntityEvent.html#entityevent-propagation) · [设置滚动区](../../src/ui/scroll.rs)
- `World::trigger` 在调用中执行 `Observer`。`Commands::trigger` 和 `DeferredWorld::trigger` 将触发动作排入 `Command` 队列，在应用时执行 `Observer`。`Observer` 通过 `Commands` 排队的修改在队列应用后可见。手动操作 `World` 的代码需要读到这些修改时，明确安排 `World::flush`。嵌套触发应保持有界，避免 `Event` 循环触发。[World 触发实现](https://docs.rs/bevy_ecs/0.20.1/src/bevy_ecs/observer/mod.rs.html) · [DeferredWorld::trigger](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/world/struct.DeferredWorld.html#method.trigger)

派发实现和进阶 API 见 [Message 与 Event 实现](reference.md#message-与-event-实现)。
