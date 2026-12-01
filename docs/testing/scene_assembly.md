# scene_assembly 测试

[测试指南](README.md)说明分层和执行边界。脚本覆盖与缺口见[应用自动化验收](app-acceptance.md)。

## 场景与无窗口验证

街区场景与物理检查见 [场景测试](../../src/scene_assembly/tests.rs)，在仓库根目录执行。

```powershell
cargo test --locked scene_assembly::tests
cargo test --locked character::tests
cargo test --locked physics::tests
```

场景测试在最小 `App / World` 中装配本地地形、建筑、水面、玩家、控制者、相机、灯光与三个方块。检查地形与建筑共用网格纹理、粗细线间距、地形 UV 对齐及斜向立面的 UV 比例。地形和建筑参与静态碰撞，水面使用纯色材质且仅渲染，空气墙仅参与碰撞。固定步测试覆盖四面墙的步行阻挡、南侧墙的跳跃阻挡、出生点接地、向东步行超过 25 米、大教堂命中查询，以及通过真实 E 动作拿放方块。暂停和恢复保留同一场景，返回主菜单时清理地图和玩法实体，重开只保留一套新场景。

场景显示和生命周期的脚本覆盖与待实现条件见[菜单与暂停](app-acceptance.md#菜单与暂停)和[物理交互](app-acceptance.md#物理交互)。
