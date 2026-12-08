# 铁血山河 · cocos2d 浏览器客户端

源码下新建的第二个前端，用 cocos2d-html5（浏览器版）渲染游戏场景，复用后端同一套 `/api` 契约。

## 运行

```bash
cd 源码/cocos-frontend
npm install              # postinstall 自动把引擎核心拷到 public/engine
npm run dev               # http://localhost:5174
```

后端需先启动（`源码/docker-compose.yml` 的 app，8080 端口）。dev server 把 `/api` 代理到
`http://localhost:8080`；容器内运行时可用 `API_TARGET=http://app:8080 npm run dev` 覆盖。

## 结构

| 路径 | 说明 |
|---|---|
| `index.html` | canvas + DOM 交互层 + 引擎模块按序加载（依赖顺序 = 引擎包 `baseCfg.baseJsList`） |
| `scripts/copy-engine.js` | 从 `node_modules/cocos2d-html5` 拷贝 `lib/` 到 `public/engine/` |
| `src/api.js` | 统一响应 `{code,message,data}` 解包、Bearer token、401 处理 |
| `src/game-scene.js` | cocos2d 场景：页面背景/漂浮装饰/资源条、摇奖转轮逐次揭晓 |
| `src/ui.js` | DOM 层组件（工具条、卡片、弹窗、toast） |
| `src/main.js` | `cc.Application` 启动、页面路由、登录/主城/野地/珠宝/官职 |

## 已实现

- 登录（token 存 localStorage）、主城资源与建筑只读浏览、官职查看与晋升
- 我的野地：加成/驻军/采集计时、开始采集（自动携带驻扎军官）、停止采集并摇奖
- 珠宝栏、采集摇奖记录（逐次判定明细，来自 `/api/jewels/collect-logs`）
- 摇奖转轮：canvas 逐次揭晓 3 次判定 + 全不中兜底，DOM 汇总结果，可跳过动画

## 引擎说明与已知限制

npm 上的 `cocos2d-html5@2.2.2` 只含渲染核心（Node/Layer/Scene/Sprite/LabelTTF/Director），
**不含 CCMenu、触摸分发与动作系统**，所以：
- 背景、标题、漂浮动画、资源条、摇奖转轮由 cocos2d canvas 渲染；
- 按钮、表单、列表、弹窗用 DOM overlay（`src/ui.js`），避免引入缺失模块；
- 场景切换用 `cc.Director.replaceScene`，首帧回退 `pushScene`（`_runningScene` 尚未就绪）。
- `index.html` 里给引擎自带 resLoader 提供了最小 `baseCfg` stub 和空 `boot-stub.js`，
  关闭它的自动加载流程，改由 script 标签按序加载引擎文件。

如需完整触摸/菜单/动作能力，建议后续迁移到 Cocos Creator 3.x 工程；业务层 `src/api.js`
与契约可直接复用。
