# 崛起Utrl · 生产迁移包（Windows 10）

本目录是从当前开发机迁移到 Windows 10 家用机的完整发布包。**玩家数据存放在 PostgreSQL 数据库 `aggame`**：玩家、城池、地块、建筑、部队、科技、战报、活动、公告等 38 张表。

Rust 后端不再依赖 Redis：出征/运输/采集/建筑/科技到点结算由数据库状态 + 进程内调度完成，重启后自动恢复。`db/snapshot/` 里历史遗留的 Redis RDB 仅作旧版本回滚备份，新部署可以忽略。

发布包内已经附带一份快照（见 `db/snapshot/`），但它只是“当前基线”。**正式割接时请在开发机上重新运行导出脚本**，把最新数据带过去。

---

## 一、包内内容

```
release/
├── app/
│   ├── ag-server.exe              # 后端（Rust / axum + sqlx）
│   ├── config/                    # 策划数值 JSON（10 个，随版本下发）
│   └── web/                       # 前端构建产物（含静态图标）
├── config/
│   ├── .env.example               # Docker 部署配置模板
│   ├── .env.native.example        # 原生 Windows 部署配置模板
│   ├── docker-compose.prod.yml    # PostgreSQL + 后端 + 前端
│   ├── Dockerfile.frontend
│   ├── nginx.conf                 # Docker 内前端反代（/api 与 /ws）
│   └── nginx.native.conf          # 原生 Windows nginx 配置
├── db/snapshot/                   # 数据库 dump + Redis RDB + 校验清单
├── scripts/
│   ├── export-snapshot.sh         # 开发机导出（正式割接用）
│   └── windows/                   # Windows 一键脚本（双击 .bat 即可）
└── docs/
    ├── migration-checklist.md
    └── rollback.md
```

当前基线快照：`db/snapshot/manifest.latest.txt`。关键指标：玩家 7、城池 9、地块 10000、出征 246、战报 194、schema V36。

---

## 二、正式割接流程（推荐）

### 第 1 步：开发机导出最终快照

在 macOS 开发机、项目根目录执行：

```bash
cd /Users/afterloe/Downloads/ag/源码/release
./scripts/export-snapshot.sh --freeze
```

`--freeze` 会先停掉旧后端再导出，保证 dump 与 Redis RDB 是同一时刻的一致状态。导出完成后旧后端保持停止，作为回滚备用。如果要导出后自动恢复旧后端，加 `--restart-after`。

> 注意：停止旧后端期间，机器人和在线玩家的请求会失败。请先暂停相关定时任务，并选择玩家少的窗口操作。

### 第 2 步：把整个 release 文件夹复制到 Windows 机

用 U 盘/内网共享均可。复制到例如 `C:\agprod\release`。**不要只复制 ag-server.exe 或只复制数据库**，`app\config`、`app\web`、`config`、`scripts` 都要带上。

### 第 3 步：准备工作（Windows 机）

1. 安装 Docker Desktop，切换到 Linux 容器；Win10 家庭版需要开启 Hyper-V/WSL2 与 BIOS 虚拟化。
2. 把 `config\.env.example` 复制为 `config\.env`，填写：
   - `AG_DB_PASS`：数据库密码；
   - `AG_JWT_SECRET`：至少 32 字节随机串。若改成与旧服不同，玩家需重新登录，但账号数据不丢；若想保留登录态，必须填旧服同一个密钥。
3. Windows 防火墙只放行 80 端口；5432/6379 已只绑定 `127.0.0.1`。

### 第 4 步：还原 + 校验 + 启动（按顺序）

双击 `scripts\windows\` 下的脚本：

1. `一键-还原Docker.bat` —— 停应用、建库、pg_restore、替换 Redis RDB；
2. `一键-校验Docker.bat` —— 逐表比对行数、Flyway 版本、Redis 队列长度、文件哈希；
3. 校验全部 PASS 后，`一键-启动Docker.bat`。

浏览器访问 `http://<生产机IP>/`，用已有玩家账号登录验证。

### 日常备份

`一键-备份Docker.bat` 会先停应用，再导出 PostgreSQL + Redis 并写新的 `manifest.latest.txt`，然后自动恢复应用。建议每天执行，并把 `db\snapshot\` 再复制到另一块盘。

---

## 三、不装 Docker 的原生 Windows 路径

适合不想折腾 WSL2 的机器。需要自行安装：

- PostgreSQL 16 Windows 版；
- nginx Windows 版。

后端为单文件 `app\ag-server.exe`，无需 JDK / Maven / Docker。若沿用旧的 Redis 快照脚本，再装 Redis（Memurai 或 tporadowski/redis）并注册为服务即可；Rust 后端本身不依赖 Redis。

配置：复制 `config\.env.native.example` 为 `config\.env.native`，填写 `PG_BIN`、`NGINX_DIR`、`AG_DB_PASS`、`AG_JWT_SECRET`（可选 `AG_REDIS_DATA_DIR`，仅兼容旧快照脚本）。

脚本顺序：`一键-还原原生Windows.bat` → 手工比对 `manifest.latest.txt` → `一键-启动原生Windows.bat`。停止用 `一键-停止原生Windows.bat`。

注意：原生路径的 Redis 配置文件里的 `dir` 必须与 `AG_REDIS_DATA_DIR` 一致，否则替换 RDB 后 Redis 读不到数据。

---

## 四、数据安全红线

- **顺序不能反**：先还原数据库和 Redis，再启动后端。后端一启动就可能写入，后续还原会覆盖新数据。
- **不要删旧服**：校验通过并试玩确认前，开发机的 PostgreSQL/Redis 容器保持原样，`--freeze` 停掉的后端也先别删库。
- **两个快照要配对**：dump 和 RDB 必须来自同一次导出（文件名时间戳一致），否则队列与业务状态可能对不上。
- **不要改表结构历史**：`源码/db/migration` 是 V1~V36 的建表/变更记录；还原后不要手工删表或改动已有库结构，需要变更时新增迁移文件。
- **家用机公网暴露**：建议只映射 80 端口，数据库/Redis 不要对外开放；长期在线请加 HTTPS 与固定 IP/DDNS。

---

## 五、回滚

见 `docs/rollback.md`。核心是：停新服 → 在开发机 `./start.sh` 恢复旧服（若用 `--freeze` 导出则旧库从未被改动）→ 玩家继续玩旧服。

---

## 六、校验失败的常见原因

| 现象 | 原因 | 处理 |
|---|---|---|
| pg_restore 报权限/角色错误 | 旧库里有自定义 owner | 已加 `--no-owner --no-privileges`，检查 `AG_DB_USER` 是否为超级用户 |
| Redis 队列长度为 0 | RDB 没被加载 | 确认 `dump.rdb` 在 Redis `dir` 下，重启 Redis 后 `redis-cli DBSIZE` 不为 0 |
| 行数比 manifest 多 | 还原后端已启动并写入 | 停后端，重新还原并校验 |
| 前端 502 | 后端未就绪或 nginx 反代地址错 | Docker 路径检查 `backend` 服务名；原生路径检查 `127.0.0.1:8080` |
| 容器起不来，报 `clone3` / `Can't initialize Background Jobs` | 老版 Docker 的 seccomp 限制 | 按 `docker-compose.prod.yml` 注释打开 `security_opt: seccomp:unconfined`，或升级 Docker Desktop |
