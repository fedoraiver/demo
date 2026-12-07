# bevy_seedling

Seedling 将 Firewheel 音频引擎接入 Bevy。本文档使用工作区解析的 Bevy `0.20.1` 和 `bevy_seedling` `0.9.0`。 [Cargo.lock](../../../Cargo.lock)

| 文档 | 用途 |
| --- | --- |
| [使用指南](usage.md) | 配置 CPAL 后端、加载音频资源并播放一个音效。 |
| [播放与混音参考](reference.md) | 查阅采样池、音量控制、资源和设备故障。 |

在 `demo` 中接入事件时，按[音频管线](../../assets/audio/README.md#接入与验收)添加素材与映射。项目的混音规则、设备降级和退出顺序见[音频运行时架构](../../architecture/audio.md)，验证步骤见[音频测试](../../testing/audio.md)。

上游入口见 [Seedling 0.9.0 API](https://docs.rs/bevy_seedling/0.9.0/bevy_seedling/)和 [0.9.0 发布说明](https://github.com/CorvusPrudens/bevy_seedling/releases/tag/v0.9.0)。
