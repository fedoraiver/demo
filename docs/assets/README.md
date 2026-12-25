# 资源文档

这里记录资源的维护方法、来源和许可。运行时资源位于仓库的 `assets/` 目录。

- [音频管线](audio/README.md)：素材导入、清单生成和检查。
- [音效事件表](audio/events.md)：已接入事件的触发与去重合同。
- [音频来源与处理记录](audio/ATTRIBUTION.md)：来源、许可和取得证据。
- [菜单字体来源](ui/fonts/SOURCES.md)：字体来源和许可证副本。

## 躲猫猫建筑灰盒

在 Blender 打开[建筑源文件](../../assets/hide_and_seek/building.blend)编辑。`Building visuals` 保存视觉几何，`Building colliders` 保存用变换描述的碰撞盒与楼梯斜面。保存后在 Blender 的 Text Editor 执行内嵌的 `Export runtime building.py`，就地生成 `building.glb` 和 `colliders.json`。场景装配同时加载这两个产物。
