# scene_assembly 测试

[测试指南](README.md)说明分层和执行边界。脚本覆盖与缺口见[应用自动化验收](app-acceptance.md)。

## 场景与无窗口验证

灰盒场景与物理检查见 [场景测试](../../src/scene_assembly/tests.rs)，在仓库根目录执行。

```powershell
cargo test --locked scene_assembly::tests
cargo test --locked character::tests
cargo test --locked physics::tests
```

场景测试使用最小 `App / World`，只注册所需资源、BSN、变换和物理设施。检查开局地面、玩家、控制者、相机、灯光与三个方块，核对地面顶面、出生高度、静态刚体及碰撞形状。地面同时检查渲染和碰撞尺寸，以及网格纹理的实际刻度和重复采样。真实物理步和键盘动作验证角色受地面支撑，按 E 后方块保持原位，向前走时被方块阻挡。暂停与恢复保留实体，返回主菜单完整清理，再次开始时生成一套新场景。

场景显示和生命周期的脚本覆盖与待实现条件见[菜单与暂停](app-acceptance.md#菜单与暂停)和[物理交互](app-acceptance.md#物理交互)。
