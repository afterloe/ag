// 统一契约请求层：{ code, message, data, serverTime, configVersion }
const TOKEN_KEY = 'ag_cocos_token';

export function getToken() { return localStorage.getItem(TOKEN_KEY) || ''; }
export function setToken(t) { localStorage.setItem(TOKEN_KEY, t); }
export function clearToken() { localStorage.removeItem(TOKEN_KEY); }

export async function api(path, { method = 'GET', body } = {}) {
  const token = getToken();
  const resp = await fetch('/api' + path, {
    method,
    headers: {
      'Content-Type': 'application/json',
      ...(token ? { Authorization: `Bearer ${token}` } : {})
    },
    body: body === undefined ? undefined : JSON.stringify(body)
  });
  const data = await resp.json().catch(() => ({}));
  if (typeof data.code !== 'number') throw new Error(`HTTP ${resp.status}`);
  if (data.code >= 4001 && data.code < 5000) {
    clearToken();
    throw new Error('登录已失效，请重新登录');
  }
  if (data.code !== 0) throw new Error(`${data.code}: ${data.message}`);
  return data.data;
}
