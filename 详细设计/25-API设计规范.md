## 6. API 设计规范

- REST + JSON，路径按模块：`/api/cities/{id}/troops`、`/api/expeditions`、`/api/reports`
- 统一响应：`{ code, message, data, serverTime, configVersion }`（倒计时用 `serverTime`，前端数值缓存用 `configVersion` 失效）
- 错误码分段：1xxx 参数 / 2xxx 资源不足 / 3xxx 状态冲突 / 4xxx 权限 / 5xxx 系统
- WebSocket：`/ws/report`（战报）、`/ws/notice`（被攻击/被侦查提醒）；推送只带 id，详情拉取，防丢消息状态不一致
- 出征、交易下单带幂等键，防连点重复提交

---

