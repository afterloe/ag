// canvas 渲染层（cocos2d）：页面背景 / 标题 / 漂浮装饰 / 顶部资源条 / 摇奖转轮
const FLOAT_ICONS = ['🌾', '⛏️', '🛢️', '💎', '🪙', '🏅', '⚔️', '🏰'];
const SLOT_STRIP = ['🌾', '🟫', '🟢', '🔮', '🌊', '💎', '🎁', '⛏️', '🛢️', '🪙'];

function pageSub(page) {
  return {
    login: 'COCOS2D CLIENT',
    main: '主城概览',
    wildlands: '野地与采集',
    jewels: '珠宝与摇奖记录'
  }[page] || '';
}

/** 各页面共用的背景场景：深色底 + 标题 + 漂浮图标 + 可选顶部资源条 */
export function createPageScene(page, opts = {}) {
  const scene = new cc.Scene();
  const layer = cc.LayerColor.create(cc.c4b(11, 14, 18, 255), 1280, 720);
  scene.addChild(layer);

  const W = 1280, H = 720;
  const title = cc.LabelTTF.create('铁血山河', 'Arial', 54, cc.size(W, 70), cc.TEXT_ALIGNMENT_CENTER);
  title.setPosition(W / 2, page === 'login' ? H / 2 + 150 : H - 88);
  title.setColor(cc.c3b(255, 213, 79));
  scene.addChild(title);

  const sub = cc.LabelTTF.create('—— ' + pageSub(page) + ' ——', 'Arial', 20);
  sub.setPosition(W / 2, (page === 'login' ? H / 2 + 150 : H - 88) - 46);
  sub.setColor(cc.c3b(139, 147, 157));
  scene.addChild(sub);

  // 漂浮装饰：scheduler 每帧轻微上浮，越界循环（无 cc.Action 模块，用 schedule 驱动）
  const floats = [];
  for (let i = 0; i < 14; i++) {
    const icon = cc.LabelTTF.create(FLOAT_ICONS[i % FLOAT_ICONS.length], 'Arial', 22 + (i * 7) % 26);
    icon.setOpacity(70 + (i * 13) % 60);
    icon.setPosition(60 + (i * 173) % (W - 120), 60 + (i * 97) % (H - 120));
    icon._vy = 8 + (i % 5) * 4;
    scene.addChild(icon, -1);
    floats.push(icon);
  }
  scene.schedule && scene.schedule(function () {
    const dt = 1 / 60;
    for (const f of floats) {
      f.setPosition(f.getPosition().x, f.getPosition().y + f._vy * dt * 8);
      if (f.getPosition().y > H + 40) f.setPosition(f.getPosition().x, -40);
    }
  });

  // 顶部资源条（login 页不画）
  if (opts.res) {
    const r = opts.res;
    const text = `🏰 粮 ${fmt(r.food)}   矿 ${fmt(r.stone)}   油 ${fmt(r.oil)}   稀 ${fmt(r.rare)}   金 ${fmt(r.gold)}`
      + (opts.cityName ? `　·　${opts.cityName}` : '');
    const bar = cc.LabelTTF.create(text, 'Arial', 22, cc.size(900, 40), cc.TEXT_ALIGNMENT_CENTER);
    bar.setPosition(W / 2, H - 150);
    bar.setColor(cc.c3b(215, 221, 227));
    scene.addChild(bar);
  }
  return scene;
}

function fmt(n) { return Number(n || 0).toLocaleString(); }

/**
 * 摇奖转轮（12.2 逐次判定可视化）：转轮滚动 → 每 750ms 揭晓一次判定 → 兜底行 → 回调。
 * result = { elapsedHours, rollCount, jewelRolls, jewelGuaranteed, jewelGuaranteedJewel, jewels }
 */
export function playSlotScene(result, onDone) {
  const scene = new cc.Scene();
  const dim = cc.LayerColor.create(cc.c4b(0, 0, 0, 205), 1280, 720);
  scene.addChild(dim);
  const W = 1280, H = 720;

  const title = cc.LabelTTF.create('💎 采集珠宝摇奖', 'Arial', 40);
  title.setPosition(W / 2, H - 110);
  title.setColor(cc.c3b(255, 213, 79));
  scene.addChild(title);

  const meta = cc.LabelTTF.create(
    `采集 ${result.jewelElapsedHours} 小时 → ${result.jewelRollCount} 次独立判定（每满 8h 一次，24h 封顶）`,
    'Arial', 20);
  meta.setPosition(W / 2, H - 150);
  meta.setColor(cc.c3b(139, 147, 157));
  scene.addChild(meta);

  // 转轮：一个 LabelTTF 快速换图标
  const wheel = cc.LabelTTF.create('💎', 'Arial', 96);
  wheel.setPosition(W / 2, H / 2 + 40);
  scene.addChild(wheel);

  const state = { revealed: 0, spinning: true, idx: 0, done: false };
  const lines = [];

  const finish = () => {
    if (state.done) return;
    state.done = true;
    scene.unscheduleAllCallbacks && scene.unscheduleAllCallbacks();
    const tip = cc.LabelTTF.create('点击「收下」返回', 'Arial', 18);
    tip.setPosition(W / 2, 60);
    tip.setColor(cc.c3b(139, 147, 157));
    scene.addChild(tip);
    onDone && onDone();
  };

  // 转轮动画：每 0.08s 换图标
  scene.schedule(function () {
    if (!state.spinning) return;
    state.idx = (state.idx + 1) % SLOT_STRIP.length;
    wheel.setString(SLOT_STRIP[state.idx]);
  }, 0.08);

  // 逐次揭晓：用真实时间 setTimeout 排程（cocos2d 2.2 的 schedule delay/repeat 语义不可靠）
  const rolls = result.jewelRolls || [];
  rolls.forEach((r, i) => {
    setTimeout(() => {
      if (state.done) return;
      const y = H / 2 - 70 - i * 34;
      const text = r.hit
        ? `第 ${r.index} 次 (${r.hours}h)　🎉 ${r.jewel ? r.jewel.icon + ' ' + r.jewel.name : '命中'} ×1`
        : `第 ${r.index} 次 (${r.hours}h)　未命中（20%）`;
      const line = cc.LabelTTF.create(text, 'Arial', 22, cc.size(560, 30), cc.TEXT_ALIGNMENT_CENTER);
      line.setPosition(W / 2, y);
      line.setColor(r.hit ? cc.c3b(110, 231, 160) : cc.c3b(139, 147, 157));
      scene.addChild(line);
      lines.push(line);
      state.revealed++;
      if (state.revealed >= rolls.length) {
        if (result.jewelGuaranteed) {
          const g = result.jewelGuaranteedJewel;
          const line2 = cc.LabelTTF.create(
            `🎁 3 次全不中 → 随机兜底：${g ? g.icon + ' ' + g.name : '?'} ×1`,
            'Arial', 22, cc.size(560, 30), cc.TEXT_ALIGNMENT_CENTER);
          line2.setPosition(W / 2, H / 2 - 70 - rolls.length * 34);
          line2.setColor(cc.c3b(255, 213, 79));
          scene.addChild(line2);
        }
        state.spinning = false;
        setTimeout(finish, 900);
      }
    }, 550 + i * 750);
  });

  // 不足 8h：直接收场
  if (!rolls.length) {
    state.spinning = false;
    const line = cc.LabelTTF.create('采集不足 8 小时，本次无判定', 'Arial', 22);
    line.setPosition(W / 2, H / 2 - 80);
    line.setColor(cc.c3b(139, 147, 157));
    scene.addChild(line);
    setTimeout(finish, 900);
  }
  return scene;
}
