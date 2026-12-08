# 游戏图标素材

本目录是兵种、建筑、道具、珠宝、资源、城防、分类导航的统一图标素材，供前端与 Cocos Creator / Canvas 共用。

- 位图：`<category>/<id>.png`，256×256，透明背景（图标底板本身不透明），可直接作为 Cocos SpriteFrame 或 Canvas Image 使用。
- 矢量源：`svg/<category>/<id>.svg`，便于换色、导出其他分辨率。
- 映射：`manifest.json` 保存 id、名称、文件路径与字形来源，前端通过 id 直接取图。
- 风格：深色战术 HUD 底板、分门别类强调色、中心剪影；没有使用 emoji 作为图标。
- 预览：`preview.png` 是全部 74 个图标的 contact sheet（顺序为兵种 19、建筑 18、道具 32、珠宝 5；兵种 18/19 为 SVG）。
- 前端封装：`src/data/gameIcons.ts` + `src/components/GameIcon.vue`，业务侧用 `kind` + 稳定 `id` 取图，不依赖中文名称。

## 字形来源与许可

图标中心剪影来自 [game-icons.net](https://game-icons.net/)（CC BY 3.0），由 Lorc、Delapouite 等作者贡献；本项目只做统一底板、配色与栅格化，未改变图标语义。源图标名记录在 `manifest.json` 的 `glyph` 字段。使用时请保留本说明与许可链接。

## Cocos Creator 接入

1. 将 `troops/buildings/items/jewels` 下的 PNG 拖入资源目录，类型设为 `sprite-frame`。
2. 用 `id` 命名映射到配置（如 `troops/10.png` 对应歼击机）。
3. Web Canvas 可直接 `new Image(); img.src = base + '/assets/icons/troops/10.png'`。

## 扩展分类

- `defenses/1..5.png`：碉堡、反坦克炮、防空炮、榴弹炮阵地、岸防导弹。
- `categories/1..4.png`：全部、陆军、空军、海军。
- `resources/1..6.png`：粮、矿、油、稀、金、人口。
- `nav/1..8.png`：城市、部队、科技、地图、野地、指挥部、战报、包裹。
- `reports/1..3.png`：战报类型——侦查、掠夺、征服。
