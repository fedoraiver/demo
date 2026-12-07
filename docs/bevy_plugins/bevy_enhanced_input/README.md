# bevy_enhanced_input

`EnhancedInputPlugin` 将键盘、鼠标和手柄输入映射为带类型的动作，按输入上下文求值，并用 Bevy `EntityEvent` 通知 Observer。本文档对应 `bevy_enhanced_input 0.27.0` 和 Bevy `0.20.1`。[Cargo.lock](../../../Cargo.lock) · [上游文档](https://docs.rs/bevy_enhanced_input/0.27.0/bevy_enhanced_input/)

- [定义并响应一个动作](guide.md)从插件注册、BSN 绑定到 Observer 给出完整示例，并指向项目中的装配入口。
- [动作求值参考](reference.md)说明条件与事件、上下文优先级、输入消费、焦点以及调度顺序。
