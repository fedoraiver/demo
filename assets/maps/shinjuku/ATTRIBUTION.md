# 新宿区地图数据来源

建筑来源为东京都新宿区与日本国土交通省 Project PLATEAU 的 2025 年版 [新宿区 LOD2 建筑 3D Tiles](https://api.plateauview.mlit.go.jp/datacatalog/3dtiles/13104-bldg-lod2-notexture-2025/tileset.json)，地区代码 `13104`。数据集元数据见 [G 空间信息中心](https://www.geospatial.jp/ckan/dataset/plateau-13104-shinjuku-ku-2025)，利用条件见 [PLATEAU Site Policy](https://www.mlit.go.jp/plateau/site-policy/)。本项目将建筑重投影为米制几何，合并同一地物的重复层级表示，并生成俯视占用图。

地形使用 [PLATEAU-Terrain](https://docs.plateauview.mlit.go.jp/datasets/terrain/) 的 quantized-mesh 瓦片，署名 `PLATEAU | 国土地理院`。地形数据经重投影并焊接相邻瓦片的重复边界顶点。

> 地形データは、測量法に基づく国土地理院長承認（使用）R3JHs 778 を得て使用

数据入口与瓦片来源见[建筑索引](buildings.json)和[地形索引](terrain.json)。[重建流程](../../../docs/assets/shinjuku.md)
