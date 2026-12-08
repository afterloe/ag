// 入口：cocos2d 启动 + 页面路由（canvas 场景与 DOM 交互层联动）
import { api, getToken, setToken, clearToken } from './api.js'
import { overlay, el, clearOverlay, toast, showModal, fmt, fmtDuration } from './ui.js'
import { createPageScene, playSlotScene } from './game-scene.js'

// ---------------- cocos2d 启动 ----------------
function bootCocos(initialPage) {
  cc.setup('gameCanvas');
  const App = cc.Application.extend({
    applicationDidFinishLaunching() {
      const director = cc.Director.getInstance();
      const view = cc.EGLView.getInstance();
      view.setDesignResolutionSize(1280, 720, cc.RESOLUTION_POLICY.SHOW_ALL);
      director.setDisplayStats(false);
      director.setAnimationInterval(1 / 60);
      director.runWithScene(createPageScene(initialPage));
      return true;
    }
  });
  new App().run();
}

/** 切换页面：替换 canvas 场景 + 重画 DOM 层 */
function gotoPage(page, opts) {
  window.__currentPage = page;
  cc.Director.getInstance().replaceScene(createPageScene(page, opts));
  clearOverlay();
}
// 兼容启动首帧：mainLoop 尚未把 runWithScene 的场景置为 running 时 replaceScene 会抛错
const _origReplace = cc.Director.prototype.replaceScene;
cc.Director.prototype.replaceScene = function (scene) {
  if (!this._runningScene) { this.pushScene(scene); return; }
  _origReplace.call(this, scene);
};

// ---------------- 页面：登录 ----------------
function renderLogin() {
  gotoPage('login');
  const box = el('div', 'login-box');
  box.appendChild(el('h1', '', '铁血山河'));
  box.appendChild(el('p', 'sub', 'cocos2d 浏览器客户端 · 复用 /api 契约'));
  const user = el('input'); user.placeholder = '账号'; user.value = localStorage.getItem('ag_cocos_user') || '';
  const pass = el('input'); pass.type = 'password'; pass.placeholder = '密码';
  const btn = el('button', 'warn', '进入战场');
  const tip = el('p', 'sub', '');
  btn.onclick = async () => {
    btn.disabled = true; tip.textContent = '登录中…';
    try {
      const data = await api('/auth/login', { method: 'POST', body: { username: user.value.trim(), password: pass.value } });
      setToken(data.token);
      localStorage.setItem('ag_cocos_user', user.value.trim());
      renderMain();
    } catch (e) {
      tip.textContent = '';
      toast(e.message || '登录失败', true);
    } finally { btn.disabled = false; }
  };
  box.appendChild(user); box.appendChild(pass); box.appendChild(btn); box.appendChild(tip);
  overlay.appendChild(box);
}

// ---------------- 顶部工具条 ----------------
function renderToolbar(city, rankView) {
  const bar = el('div', 'toolbar');
  const chip = (html) => { const c = el('span', 'chip', html); bar.appendChild(c); return c; };
  if (city) {
    chip(`🏙 <b>${city.name}</b> Lv${city.townhallLevel}`);
    const r = city.resources || {};
    chip(`🌾 <b>${fmt(r.food)}</b>`);
    chip(`⛏️ <b>${fmt(r.stone)}</b>`);
    chip(`🛢️ <b>${fmt(r.oil)}</b>`);
    chip(`💎 <b>${fmt(r.rare)}</b>`);
    chip(`🪙 <b>${fmt(r.gold)}</b>`);
    chip(`👥 ${fmt(city.population)}`);
  }
  if (rankView) chip(`🏅 ${rankView.rankName} ${rankView.cityCount}/${rankView.citySlots}城`);
  bar.appendChild(el('span', 'spacer'));

  const btn = (text, cls, onClick) => { const b = el('button', cls, text); b.onclick = onClick; bar.appendChild(b); return b; };
  btn('🏙 主城', '', () => renderMain());
  btn('🏕 我的野地', '', () => renderWildlands());
  btn('💎 珠宝/记录', '', () => renderJewels());
  btn('🏅 官职', '', () => showRankModal());
  btn('🚪 退出', 'danger', () => { clearToken(); renderLogin(); });
  return bar;
}

// ---------------- 页面：主城 ----------------
async function renderMain() {
  try {
    const cities = await api('/cities');
    clearOverlay();
    let detail = null;
    if (cities.length) {
      detail = await api(`/cities/${cities[0].id}/detail`);
      gotoPage('main', { res: detail.resources, cityName: detail.name });
    } else {
      gotoPage('main');
      toast('当前账号没有城市', true);
    }
    const rankView = await api('/rank').catch(() => null);
    overlay.appendChild(renderToolbar(detail, rankView));
    const panel = el('div', 'panel');
    const cards = el('div', 'cards');
    if (detail) {
      const card = el('div', 'card');
      card.appendChild(el('h3', '', `🏙 ${detail.name}（${detail.tileX},${detail.tileY}）· 市政中心 Lv${detail.townhallLevel}`));
      card.appendChild(el('div', 'meta',
        `人口 ${fmt(detail.population)} / 上限 ${fmt(detail.popCap)}（空闲 ${fmt(detail.idlePop)}）　税率 ${(detail.taxRate * 100).toFixed(0)}%`));
      const row = el('div', 'row');
      for (const b of (detail.buildings || [])) {
        const chipEl = el('span', 'chip', `${b.name} Lv${b.level}${b.upgradingTo ? '（升级中→Lv' + b.upgradingTo + '）' : ''}`);
        chipEl.style.background = '#1b2027';
        row.appendChild(chipEl);
      }
      card.appendChild(row);
      cards.appendChild(card);
      const note = el('div', 'card');
      note.appendChild(el('div', 'meta', 'Cocos 一期：主城仅浏览。建造/升级/征兵请在原 Web 客户端操作；本客户端聚焦野地采集与珠宝摇奖闭环。'));
      cards.appendChild(note);
    }
    panel.appendChild(cards);
    overlay.appendChild(panel);
  } catch (e) { toast(e.message, true); }
}

// ---------------- 页面：我的野地（采集核心） ----------------
const TERRAIN_ICON = { 1: '🏙', 2: '⛰', 3: '🌊', 4: '🌿', 5: '🌲', 6: '🟤', 7: '🌊', 8: '🛢️' };

async function renderWildlands() {
  try {
    const view = await api('/wildlands');
    clearOverlay();
    const rankView = await api('/rank').catch(() => null);
    overlay.appendChild(renderToolbar(null, rankView));
    const panel = el('div', 'panel');
    const cards = el('div', 'cards');
    if (!view.wildlands.length) cards.appendChild(el('div', 'card', '<div class="meta">还没有占领的野地。去地图派遣部队吧。</div>'));

    for (const w of view.wildlands) {
      const collecting = !!w.collecting;
      const g = w.garrison.find(x => x.collecting) || null;
      const card = el('div', 'card');
      card.appendChild(el('h3', '', `${TERRAIN_ICON[w.terrain] || '🗺'} ${w.terrainName} Lv${w.level}（${w.x},${w.y}）· ${w.cityName}`));
      const bonus = (w.bonus || {});
      const bonusText = ['food', 'stone', 'oil', 'rare']
        .filter(k => bonus[k] > 0).map(k => `+${bonus[k]}%`).join(' ');
      const meta = [`资源加成 ${bonusText || '—'}`, `驻军 ${w.garrison.length ? w.garrison.reduce((n, x) => n + x.units.reduce((m, u) => m + u.count, 0), 0) + ' 兵' : '无'}`];
      if (collecting && g && g.collect) {
        meta.push(`⏳ 采集中 ${fmtDuration(g.collect.elapsedSec)}　已入库 ${fmt(g.collect.credited)}${g.collect.capped ? '（8h 已满，继续挂着只攒珠宝判定）' : ''}`);
      }
      card.appendChild(el('div', 'meta', meta.join('　')));

      const row = el('div', 'row');
      if (!collecting && w.garrison.length) {
        const start = el('button', 'warn', '▶ 开始采集');
        start.onclick = () => startCollect(w, start);
        row.appendChild(start);
      }
      if (collecting) {
        const stop = el('button', 'danger', '■ 停止采集并摇奖');
        stop.onclick = () => stopCollect(w, stop);
        row.appendChild(stop);
      }
      const logs = el('button', '', '📜 摇奖记录');
      logs.onclick = () => showLogsModal();
      row.appendChild(logs);
      card.appendChild(row);
      cards.appendChild(card);
    }
    panel.appendChild(cards);
    overlay.appendChild(panel);
  } catch (e) { toast(e.message, true); }
}

async function startCollect(w, btn) {
  btn.disabled = true;
  try {
    const g = w.garrison[0];
    // 驻军有驻扎军官时后端强制要求指定该军官
    const body = { expeditionId: g.expeditionId };
    if (g.officer && g.officer.id) body.officerId = g.officer.id;
    await api(`/wildlands/${w.tileId}/collect/start`, { method: 'POST', body });
    toast('采集已开始：每满 8h 一次 20% 珠宝判定，取消/召回时结算');
    renderWildlands();
  } catch (e) { toast(e.message, true); btn.disabled = false; }
}

async function stopCollect(w, btn) {
  btn.disabled = true;
  try {
    const g = w.garrison.find(x => x.collecting) || w.garrison[0];
    const data = await api(`/wildlands/${w.tileId}/collect/stop`, { method: 'POST', body: { expeditionId: g.expeditionId } });
    toast('采集已停止，正在摇奖…');
    clearOverlay();               // 转轮期间清掉野地卡片，canvas 动画保持可见
    // canvas 逐次揭晓（cocos 场景），完成后 DOM 显示汇总
    let shown = false;
    let skipBtn = null;
    const showResult = () => {
      if (shown) return;
      shown = true;
      if (skipBtn) skipBtn.remove();
      cc.Director.getInstance().replaceScene(createPageScene('wildlands'));
      const mask = el('div', 'modal-mask');
      const box = el('div', 'modal');
      box.appendChild(el('h2', '', '🎉 摇奖结果'));
      const body = el('div', 'body');
      const rolls = data.jewelRolls || [];
      if (!rolls.length) body.appendChild(el('div', 'roll-line miss', `<span>采集 ${data.jewelElapsedHours} 小时，不足 8h，本次无判定</span>`));
      for (const r of rolls) {
        body.appendChild(el('div', 'roll-line ' + (r.hit ? 'hit' : 'miss'),
          `<span>第 ${r.index} 次 (${r.hours}h)</span><span>${r.hit ? `🎉 ${r.jewel.icon} ${r.jewel.name} ×1` : '未命中（20%）'}</span>`));
      }
      if (data.jewelGuaranteed && data.jewelGuaranteedJewel) {
        const gj = data.jewelGuaranteedJewel;
        body.appendChild(el('div', 'roll-line guar',
          `<span>🎁 兜底</span><span>3 次全不中 → ${gj.icon} ${gj.name} ×1</span>`));
      }
      const jewels = data.jewels || [];
      if (jewels.length) {
        body.appendChild(el('div', 'meta', '共获得：' + jewels.map(j => `${j.icon} ${j.name}×${j.count}`).join('　')));
      } else {
        body.appendChild(el('div', 'meta', '本次没有掉落珠宝，资源已留在驻军携带池。'));
      }
      box.appendChild(body);
      const foot = el('div', 'foot');
      const ok = el('button', 'warn', '收下');
      ok.onclick = () => { mask.remove(); renderWildlands(); };
      foot.appendChild(ok);
      box.appendChild(foot);
      mask.appendChild(box);
      overlay.appendChild(mask);
    };
    const slotScene = playSlotScene(data, showResult);
    cc.Director.getInstance().replaceScene(slotScene);
    // 揭晓期间允许直接跳过
    skipBtn = el('button', 'warn', '跳过动画');
    skipBtn.style.cssText = 'position:absolute;right:16px;bottom:16px;';
    skipBtn.onclick = () => { showResult(); };
    overlay.appendChild(skipBtn);
  } catch (e) {
    toast(e.message, true);
    btn.disabled = false;
  }
}

// ---------------- 页面：珠宝栏 + 摇奖记录 ----------------
async function renderJewels() {
  try {
    const [jewels, logs] = await Promise.all([
      api('/jewels').catch(() => []),
      api('/jewels/collect-logs?limit=20').catch(() => [])
    ]);
    clearOverlay();
    const rankView = await api('/rank').catch(() => null);
    overlay.appendChild(renderToolbar(null, rankView));
    const panel = el('div', 'panel');
    const cards = el('div', 'cards');

    const jcard = el('div', 'card');
    jcard.appendChild(el('h3', '', '💎 我的珠宝'));
    if (!jewels.length) jcard.appendChild(el('div', 'meta', '还没有珠宝。去野地采集满 8 小时再停止/召回即可摇奖。'));
    else {
      const row = el('div', 'row');
      for (const j of jewels) {
        const chipEl = el('span', 'chip', `${j.icon} ${j.name} <b>×${j.count}</b>（卖价 ${fmt(j.price)}金）`);
        row.appendChild(chipEl);
      }
      jcard.appendChild(row);
    }
    cards.appendChild(jcard);

    const lcard = el('div', 'card');
    lcard.appendChild(el('h3', '', '📜 采集摇奖记录（后端落库，可回溯每次判定）'));
    if (!logs.length) lcard.appendChild(el('div', 'meta', '暂无记录。'));
    for (const l of logs) {
      const box = el('div', 'card');
      box.style.margin = '8px 0';
      const rolls = (l.detail && l.detail.rolls) || [];
      const head = el('div', 'meta',
        `地块 ${l.tileId}　采集 <b>${l.elapsedHours}h</b>　判定 <b>${l.rollCount}</b> 次 / 命中 <b>${l.hitCount}</b>${l.guaranteed ? '　<span style="color:#ffd54f">🎁 兜底 +1</span>' : ''}`);
      box.appendChild(head);
      for (const r of rolls) {
        box.appendChild(el('div', 'roll-line ' + (r.hit ? 'hit' : 'miss'),
          `<span>第 ${r.index} 次 (${r.hours}h)</span><span>${r.hit ? `${r.jewel ? r.jewel.icon : ''} ${r.jewel ? r.jewel.name : ''} ×1` : '未命中'}</span>`));
      }
      if (l.guaranteed && l.detail && l.detail.guaranteedJewel) {
        const gj = l.detail.guaranteedJewel;
        box.appendChild(el('div', 'roll-line guar', `<span>🎁 兜底</span><span>${gj.icon} ${gj.name} ×1</span>`));
      }
      lcard.appendChild(box);
    }
    cards.appendChild(lcard);
    panel.appendChild(cards);
    overlay.appendChild(panel);
  } catch (e) { toast(e.message, true); }
}

function showLogsModal() { renderJewels(); }

// ---------------- 官职弹窗 ----------------
async function showRankModal() {
  showModal('🏅 官职与晋升', async (body, mask) => {
    body.textContent = '加载中…';
    try {
      const r = await api('/rank');
      body.innerHTML = `
        <div class="meta">当前官职：<b style="color:#ffd54f">${r.rankName}</b>（${r.rankCode}/18）
          · 可拥有城市 <b>${r.citySlots}</b> 座，已拥有 ${r.cityCount} 座</div>
        ${r.maxRank ? '<div class="meta">已至正一品，无法继续晋升。</div>' : `
        <div class="meta">下一级：<b>${r.nextRankName}</b>（${r.nextRankCode}/18，名额 ${r.nextCitySlots}）
          · 奖励：${r.rewardText || '—'}</div>
        <div style="margin:8px 0">${(r.cost || []).map(c =>
          `<span class="chip">${c.icon} ${c.name} <b>${fmt(c.owned)}/${fmt(c.need)}</b>${c.enough ? '✓' : '✗'}</span>`).join(' ')}</div>
        ${r.reason ? `<div class="meta" style="color:#ff9c9c">${r.reason}</div>` : ''}`}
        ${!r.maxRank && r.canPromote ? '<button class="warn" id="promoBtn" style="margin-top:8px">晋升</button>' : ''}`;
      const btn = body.querySelector('#promoBtn');
      if (btn) btn.onclick = async () => {
        btn.disabled = true;
        try {
          const nr = await api('/rank/promote', { method: 'POST' });
          toast(`已晋升为 ${nr.rankName}！`);
          mask.remove();
        } catch (e) { toast(e.message, true); btn.disabled = false; }
      };
    } catch (e) {
      body.innerHTML = `<div class="meta" style="color:#ff9c9c">官职读取失败：${e.message}</div>`;
    }
  });
}

// ---------------- 启动 ----------------
bootCocos(getToken() ? 'main' : 'login');
(getToken() ? renderMain() : renderLogin());
