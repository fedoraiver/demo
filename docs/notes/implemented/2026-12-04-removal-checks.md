# Agent Note: 清理功能移除验证与版本检查

Status: implemented

## Decision

按引入提交区分功能移除时的专项检查和有独立用途的回归。启动日志测试检验初始化与会话行为。

## Changes

- 清理 `7ba238a` 的 I 键、首帧视角替换检查，`95db48c` 的旧点击捕获检查，以及 `fd58d86` 的默认诊断反射缺席检查。 [第一人称回归](../../../src/first_person/tests.rs) · [检查器验收](../../testing/inspector.md)
- 清理 `68555e9` 的旧音频审计字段与来源保留核查，`3ae020a` 的模型替换视锥核查，以及 `6ef7067` 的省略功能插件日志核查。 [音频管线测试](../../../scripts/test_audio_pipeline.py) · [场景测试](../../../src/scene_assembly/tests.rs) · [会话日志测试](../../testing/session_log.md)
- 删除 Rust 和 Python 的日志版本检查、依赖版本日志字段、构建期锁文件解析及对应文档要求。会话验收直接读取启动记录中的路径字段核对文件名。 [会话日志测试](../../../src/session_log/tests.rs) · [会话验收](../../testing/app-acceptance.md#会话日志) · [审查与取舍](../../../.agents/skills/review-docs/references/review-rules.md)

## Verification

- 普通游戏的 176 项无窗口 Rust 测试、检查器入口的 179 项无窗口 Rust 测试和 2 项 Python 音频管线测试通过。启动日志用例与暂停用例并行时曾漏记角色日志。改在独立测试进程中捕获日志后，游戏流程用例连续并行通过 12 次，普通游戏全套测试连续并行通过 8 次。
- 检查器的输入捕获和初始化专项运行通过 7 项，包括 F3 恢复捕获、检查器编辑时的输入路由和初始化日志字段。Rust 测试输出位于 `tmp/removal-avian-validation/`。真实窗口和设备输出未验收。
- 移除版本检查后，格式、工作区全目标编译、本地文档检查、普通游戏 176 项测试、检查器 179 项测试及 Python 验收脚本 18 项单元测试通过。用无版本字段的合成日志验证会话启动检查。输出位于 `tmp/version-check-removal/`。
