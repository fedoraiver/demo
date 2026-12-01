# 赫尔辛基街区数据来源

[helsinki.json](helsinki.json) 含芬兰国家土地测量局（National Land Survey of Finland）的下列数据，按 [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) 提供，采用 [测量局署名要求](https://www.maanmittauslaitos.fi/en/opendata-licence-cc40)。本项目于 2026-11-30 从下列分发渠道取得数据。

| 数据集 | 用途和分发来源 |
| --- | --- |
| [Buildings 3D](https://www.maanmittauslaitos.fi/en/maps-and-spatial-data/datasets-and-interfaces/product-descriptions/buildings-3d)，赫尔辛基 2020 年 LoD2 | 裁剪后的 58 栋建筑。CityGML [L4133C](https://kartat.kapsi.fi/files/3D-rakennukset/kaikki/2020/etrs89/citygml/Helsinki/LOD2/L4133C.zip) 与 [L4133D](https://kartat.kapsi.fi/files/3D-rakennukset/kaikki/2020/etrs89/citygml/Helsinki/LOD2/L4133D.zip)。 |
| [Elevation model 2 m](https://www.maanmittauslaitos.fi/en/maps-and-spatial-data/datasets-and-interfaces/product-descriptions/elevation-model-2-m) | 陆地高程。由 [CSC Paituli](https://paituli.csc.fi/download?data_id=mml_korkeusmalli_2m_all_tif_euref) 分发。 |
| [Topographic Database](https://www.maanmittauslaitos.fi/en/maps-and-spatial-data/datasets-and-interfaces/product-descriptions/topographic-database)，2025 年版 | 港湾范围，使用海水面要素（类别 36211）。由 [CSC Funet](https://www.nic.funet.fi/index/geodata/mml/maastotietokanta/2025/shp/L4/L41/L4133L.shp.zip) 分发。 |

建筑轮廓和表面经重投影、三角化与裁剪。三个数据层统一使用 ETRS-GK25（EPSG:3879）水平坐标与 N2000 高程。裁剪范围东坐标 `25497050…25497650`，北坐标 `6672610…6673210`。游戏局部坐标单位为米，X 向东，Y 向上，Z 向南。原点位于东坐标 `25497350`、北坐标 `6672910`、高程 `5.532 m`。

地形网格步长为 4 米。以出生区中心为原点将 8 米半径内的地形做平，向外过渡到实测高程。海岸放在对应地形网格边，水面按 N2000 零高程布置。港湾与地面分别生成网格。网格使用项目纯色材质。
