/**
 * WebSocket（25-API设计规范）：/ws/report 战报、/ws/notice 提醒。
 * 推送只带 id，详情由前端拉取，防丢消息状态不一致。
 */
import { useCityStore } from '@/stores/city'

let ws: WebSocket | null = null

export function connectWs() {
  if (ws && ws.readyState <= WebSocket.OPEN) return
  const proto = location.protocol === 'https:' ? 'wss' : 'ws'
  ws = new WebSocket(`${proto}://${location.host}/ws/report`)

  ws.onmessage = (ev) => {
    try {
      const msg = JSON.parse(ev.data)
      useCityStore().pushReport({ id: msg.id, type: msg.type, time: Date.now() })
    } catch { /* 忽略非 JSON 帧 */ }
  }
  ws.onclose = () => setTimeout(connectWs, 5000) // 断线重连
}
