# 战略游戏 · 源码骨架

> 对应《详细设计》21-工程分包图 / 25-API设计规范 / 26-前端设计。
> 当前为 **M1 可玩闭环骨架**：注册登录、惰性资源结算、出征（负重/幂等/快照冻结/中途撤回）、寇 2h 重刷、WS 推送。军官/阵法/科技/交易/官职等按 M2~M4 里程碑增量补齐（TODO 标注处均引用了设计文档章节号）。

## 目录

```
源码/
├── backend/          # Spring Boot 3（Java 17）Maven 多模块
│   ├── common        # 错误码 / 统一响应体（不依赖业务包）
│   ├── config        # 静态策划数值 JSON + 加载器（不进数据库）
│   ├── domain        # battle 战斗引擎纯函数（无 Spring/DB 依赖，可拆 battle-service）
│   ├── infra         # MyBatis Mapper / Redis 键与 ZSet 队列
│   ├── application   # 用例编排：注册登录 / 惰性结算 / 出征 / 寇重刷
│   ├── api           # REST 控制器 / JWT 鉴权拦截器 / WebSocket /ws/report /ws/notice
│   ├── scheduler     # ShedLock 定时任务（寇重刷兜底扫描）
│   └── boot          # 聚合启动 + Flyway V1 基线（核心表 + 100×100 世界初始化）
├── frontend/         # Vue3 + Vite + TS + Bootstrap 5 + Pinia
└── docker-compose.yml
```

## 运行

### 方式一：Docker Compose

```bash
cd 源码
docker compose up
# 前端 http://localhost:5173  后端 http://localhost:8080
```

### 方式二：本地

```bash
# 1. 准备 PostgreSQL + Redis（或 docker compose up postgres redis）
# 2. 后端
cd backend && mvn spring-boot:run -pl boot
# 3. 前端
cd frontend && npm install && npm run dev
```

### 本机 Docker 20.10.x 兼容说明（已在本环境实测）

老版 Docker 默认 seccomp 拦截 `clone3`，glibc ≥2.34 的容器（postgres/redis/maven/JVM）会报
`Operation not permitted` / `Cannot allocate memory`。处理方式（已在 docker-compose.yml 固化）：

1. postgres / redis / app 服务已加 `security_opt: [seccomp:unconfined]`；
2. 后端 jar 用 seccomp 放开的 Maven 容器编译：
   ```bash
   docker run --rm --security-opt seccomp=unconfined \
     -v "$(pwd)/backend":/src -w /src -v ag_m2repo:/root/.m2 \
     maven:3.9-eclipse-temurin-17 mvn -q -DskipTests package
   ```
3. Docker Hub 直连不可用时用 `docker.m.daocloud.io/library/<镜像>` 拉取后重命名。

升级 Docker Desktop 到 24+ 后可移除 seccomp 策略。

## 设计约束落地情况

| 设计要求 | 实现 |
|---|---|
| 统一响应 `{code,message,data,serverTime,configVersion}` | `common/ApiResponse` + `api/GlobalExceptionHandler` |
| 错误码分段 1xxx~5xxx | `common/ErrorCode` |
| 出征/交易幂等键 | `expedition.idempotent_key UNIQUE` + `ExpeditionService`（TC-API-002） |
| 快照冻结 | `expedition.composition_snapshot` JSONB + `BattleSnapshot` |
| 惰性结算同事务 | `ResourceSettleService`（`lockById FOR UPDATE`） |
| 负重校验 装载量−石油≥0 | `ExpeditionService.create`（TC-EXP-001/002） |
| 中途撤回 | `POST /api/expeditions/{id}/retreat`（28-决议2） |
| 寇 2h 重刷 + 四重随机 + 分布式锁 | `KouRespawnService` + `KouRespawnTask`（ShedLock） |
| WS 推送只带 id | `api/ws/WsConfig` + `frontend/src/ws/socket.ts` |
| 静态数值不进数据库 | `config/src/main/resources/config/*.json`，版本号经 `configVersion` 下发 |
| 定时任务 ShedLock | `scheduler/SchedulerConfig` |

## 测试

```bash
cd backend && mvn test   # 战斗引擎确定性/克制系数/平局边界单测（BattleEngineTest）
```

发布前回归（41-运行维护设计 §5.3）：以 30-8级寇演练的快照+种子为黄金样本，补入 `BattleEngineTest` 后作为发布门禁。
