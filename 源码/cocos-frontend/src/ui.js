// DOM 交互层轻量组件（按钮/弹窗/提示条浮在 canvas 之上）
export const overlay = document.getElementById('overlay');
export const toastEl = document.getElementById('toast');

let toastTimer = null;
export function toast(msg, isErr = false) {
  toastEl.textContent = msg;
  toastEl.className = isErr ? 'err' : '';
  toastEl.style.display = 'block';
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { toastEl.style.display = 'none'; }, 3200);
}

export function el(tag, cls = '', html = '') {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (html !== '') node.innerHTML = html;
  return node;
}

export function clearOverlay() { overlay.innerHTML = ''; }

export function showModal(title, buildBody) {
  const mask = el('div', 'modal-mask');
  const box = el('div', 'modal');
  box.appendChild(el('h2', '', title));
  const body = el('div', 'body');
  box.appendChild(body);
  const foot = el('div', 'foot');
  const close = el('button', '', '关闭');
  close.onclick = () => mask.remove();
  foot.appendChild(close);
  box.appendChild(foot);
  mask.appendChild(box);
  mask.addEventListener('click', e => { if (e.target === mask) mask.remove(); });
  overlay.appendChild(mask);
  buildBody(body, mask);
  return { mask, body };
}

export function fmt(n) { return Number(n || 0).toLocaleString(); }

export function fmtDuration(sec) {
  const h = Math.floor(sec / 3600), m = Math.floor((sec % 3600) / 60), s = Math.floor(sec % 60);
  return h > 0 ? `${h}时${m}分` : (m > 0 ? `${m}分${s}秒` : `${s}秒`);
}
