<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import { authApi, encryptPassword } from '@/api/game'
import { useAuthStore } from '@/stores/auth'
import CaptchaSlider from '@/components/CaptchaSlider.vue'
import GameIcon from '@/components/GameIcon.vue'

const router = useRouter()
const auth = useAuthStore()
const mode = ref<'login' | 'register'>('login')
const username = ref('')
const password = ref('')
const cityName = ref('')
const troopAbbr = ref('')
const error = ref('')
const busy = ref(false)
const showPassword = ref(false)
const captchaRef = ref<InstanceType<typeof CaptchaSlider> | null>(null)
const captcha = ref<{ id: string; offset: number } | null>(null)

function onCaptcha(v: { id: string; offset: number } | null) {
  captcha.value = v
  if (v) error.value = ''
}

function toggleMode() {
  mode.value = mode.value === 'login' ? 'register' : 'login'
  error.value = ''
}

async function submit() {
  error.value = ''
  if (busy.value) return
  if (!username.value.trim() || !password.value) {
    error.value = '请输入账号和密码'
    return
  }
  if (!captcha.value) {
    error.value = '请先拖动滑块，使碎片对准缺口'
    return
  }
  busy.value = true
  let finished = false
  try {
    const passwordCipher = await encryptPassword(password.value)
    const data = mode.value === 'login'
      ? await authApi.login(username.value.trim(), passwordCipher, captcha.value.id, captcha.value.offset)
      : await authApi.register(username.value.trim(), passwordCipher, cityName.value.trim() || '新城',
          troopAbbr.value.trim() || '部', captcha.value.id, captcha.value.offset)
    finished = true
    auth.setLogin(data.token, data.playerId)
    password.value = ''
    await router.push('/city')
  } catch (e: any) {
    error.value = (e?.message ?? '请求失败，请稍后重试').replace(/^\d+:\s*/, '')
    captcha.value = null
    captchaRef.value?.reset()
  } finally {
    if (!finished) busy.value = false
  }
}
</script>

<template>
  <div class="login-page">
    <div class="login-grid" aria-hidden="true"></div>
    <div class="login-orb orb-a" aria-hidden="true"></div>
    <div class="login-orb orb-b" aria-hidden="true"></div>

    <div class="login-shell">
      <section class="brand-panel">
        <div class="brand-row">
          <span class="brand-mark"><GameIcon kind="nav" :id="1" :size="34" /></span>
          <span class="brand-name">崛起<span>Utrl</span></span>
        </div>
        <div class="brand-kicker">STRATEGIC COMMAND · 01</div>
        <h1>从一座城<br /><em>开始崛起</em></h1>
        <p class="brand-desc">勘野、筑城、征兵、结盟。用一张地图，推演你的下一场战争。</p>
        <div class="feature-list">
          <span>城建经营</span>
          <span>军团远征</span>
          <span>野地争夺</span>
        </div>
        <div class="brand-line" aria-hidden="true"></div>
        <div class="brand-foot">大陆历 · 新纪元 <b>服务器 01</b></div>
      </section>

      <section class="auth-card">
        <div class="auth-head">
          <div class="auth-eyebrow">{{ mode === 'login' ? 'RETURN TO COMMAND' : 'FOUND YOUR CITY' }}</div>
          <h2>{{ mode === 'login' ? '登录' : '建立城邦' }}</h2>
          <p>{{ mode === 'login' ? '回到你的城市，继续未完成的战局。' : '选择一个名字，在平原上落下第一块基石。' }}</p>
        </div>

        <form class="auth-form" @submit.prevent="submit">
          <label class="auth-field">
            <span>账号</span>
            <input v-model="username" class="auth-input" autocomplete="username"
                   placeholder="输入账号（至少 3 位）" :disabled="busy" />
          </label>
          <label class="auth-field">
            <span>密码</span>
            <div class="password-wrap">
              <input v-model="password" :type="showPassword ? 'text' : 'password'" class="auth-input"
                     :autocomplete="mode === 'login' ? 'current-password' : 'new-password'"
                     placeholder="输入密码（至少 6 位）" :disabled="busy" />
              <button type="button" class="password-toggle" @click="showPassword = !showPassword">
                {{ showPassword ? '隐藏' : '显示' }}
              </button>
            </div>
          </label>

          <div v-if="mode === 'register'" class="register-grid">
            <label class="auth-field">
              <span>城市名</span>
              <input v-model="cityName" class="auth-input" placeholder="例如：福州" :disabled="busy" />
            </label>
            <label class="auth-field">
              <span>部队简称</span>
              <input v-model="troopAbbr" class="auth-input" maxlength="4" placeholder="例如：闽" :disabled="busy" />
            </label>
          </div>

          <div class="captcha-block">
            <div class="captcha-label"><span>安全验证</span><small>拖动滑块完成验证</small></div>
            <CaptchaSlider ref="captchaRef" @change="onCaptcha" />
          </div>

          <div v-if="error" class="auth-error">{{ error }}</div>

          <button class="auth-submit" type="submit" :disabled="busy">
            <span v-if="busy" class="submit-loading">正在连接战场…</span>
            <template v-else>
              <span>{{ mode === 'login' ? '进入游戏' : '创建城市' }}</span>
              <span class="submit-arrow">→</span>
            </template>
          </button>
        </form>

        <button type="button" class="auth-switch" @click="toggleMode">
          {{ mode === 'login' ? '没有账号？注册一座新城' : '已有账号？返回登录' }}
        </button>

        <div class="auth-legal">进入游戏即表示同意《用户协议》与《隐私政策》</div>
      </section>
    </div>

    <footer class="login-footer">
      <span>崛起Utrl</span>
      <span class="footer-dot">·</span>
      <span>战略沙盘</span>
      <span class="footer-version">v0.1.0</span>
    </footer>
  </div>
</template>

<style scoped>
.login-page {
  position: relative; min-height: 100vh; width: 100%; overflow: hidden;
  display: flex; flex-direction: column; align-items: center; justify-content: center;
  padding: 48px 24px 28px; color: #e8f0f7;
  background:
    radial-gradient(ellipse at 12% 10%, rgba(34, 211, 238, .12), transparent 38%),
    radial-gradient(ellipse at 82% 82%, rgba(212, 168, 83, .10), transparent 42%),
    linear-gradient(135deg, #070b10 0%, #0b1219 52%, #080d12 100%);
}
.login-grid {
  position: absolute; inset: 0; opacity: .24; pointer-events: none;
  background-image:
    linear-gradient(rgba(125, 211, 252, .08) 1px, transparent 1px),
    linear-gradient(90deg, rgba(125, 211, 252, .08) 1px, transparent 1px);
  background-size: 64px 64px;
  mask-image: radial-gradient(ellipse at center, black 15%, transparent 76%);
}
.login-orb { position: absolute; border-radius: 50%; filter: blur(2px); pointer-events: none; }
.orb-a { width: 420px; height: 420px; left: -180px; top: -160px; background: radial-gradient(circle, rgba(34,211,238,.12), transparent 68%); }
.orb-b { width: 520px; height: 520px; right: -260px; bottom: -260px; background: radial-gradient(circle, rgba(212,168,83,.10), transparent 70%); }
.login-shell {
  position: relative; z-index: 1; width: min(1080px, 100%);
  display: grid; grid-template-columns: minmax(0, 1.05fr) minmax(380px, .78fr);
  gap: clamp(40px, 7vw, 104px); align-items: center;
}
.brand-panel { padding: 20px 0 20px 10px; }
.brand-row { display: flex; align-items: center; gap: 13px; }
.brand-mark {
  width: 46px; height: 46px; display: grid; place-items: center; border-radius: 11px;
  border: 1px solid rgba(212,168,83,.42); background: rgba(212,168,83,.08);
  box-shadow: 0 0 26px rgba(34,211,238,.10), inset 0 0 16px rgba(212,168,83,.06);
}
.brand-name { font-weight: 800; letter-spacing: .02em; font-size: 23px; color: #f0f6fb; }
.brand-name span { color: #d9ad57; margin-left: 1px; }
.brand-kicker { margin-top: 38px; color: #67e8f9; font-size: 10px; font-weight: 700; letter-spacing: .25em; }
.brand-panel h1 {
  margin: 12px 0 16px; color: #f0f5fa; font-size: clamp(38px, 5vw, 62px); font-weight: 800;
  line-height: 1.02; letter-spacing: -.04em;
}
.brand-panel h1 em { color: #d9ad57; font-style: normal; }
.brand-desc { max-width: 400px; color: #91a5b7; font-size: 14px; line-height: 1.8; }
.feature-list { display: flex; flex-wrap: wrap; gap: 9px; margin-top: 24px; }
.feature-list span {
  color: #b6c7d7; font-size: 11px; padding: 6px 10px; border-radius: 5px;
  border: 1px solid #263947; background: rgba(15,23,31,.52);
}
.brand-line { width: 48px; height: 1px; background: #d9ad57; margin-top: 38px; opacity: .65; }
.brand-foot { margin-top: 12px; color: #607586; font-size: 10px; letter-spacing: .08em; }
.brand-foot b { color: #9bb0c1; font-weight: 500; }
.auth-card {
  padding: 30px 28px 22px; border-radius: 14px;
  border: 1px solid #263744;
  background: linear-gradient(155deg, rgba(21,30,39,.96), rgba(12,18,24,.98));
  box-shadow: 0 28px 70px rgba(0,0,0,.46), inset 0 1px 0 rgba(255,255,255,.035);
}
.auth-head { margin-bottom: 22px; }
.auth-eyebrow { color: #67e8f9; font-size: 9px; font-weight: 700; letter-spacing: .2em; }
.auth-head h2 { margin: 7px 0 6px; color: #f2f6fa; font-size: 28px; font-weight: 800; letter-spacing: -.02em; }
.auth-head p { margin: 0; color: #7f94a5; font-size: 12px; line-height: 1.6; }
.auth-form { display: flex; flex-direction: column; gap: 13px; }
.auth-field { display: flex; flex-direction: column; gap: 6px; }
.auth-field > span { color: #9eb1c1; font-size: 11px; letter-spacing: .06em; }
.auth-input {
  width: 100%; height: 40px; padding: 0 12px; border-radius: 7px;
  border: 1px solid #293d4b; background: #0d151c; color: #e9f2f8;
  font-size: 13px; outline: none; transition: border-color .15s, box-shadow .15s;
}
.auth-input::placeholder { color: #526879; }
.auth-input:focus { border-color: #2da9c4; box-shadow: 0 0 0 3px rgba(34,211,238,.10); }
.auth-input:disabled { opacity: .6; }
.password-wrap { position: relative; }
.password-wrap .auth-input { padding-right: 54px; }
.password-toggle {
  position: absolute; top: 50%; right: 6px; transform: translateY(-50%);
  border: 0; background: transparent; color: #6f8b9e; font-size: 10px; padding: 5px 6px; cursor: pointer;
}
.password-toggle:hover { color: #67e8f9; }
.register-grid { display: grid; grid-template-columns: 1.25fr .75fr; gap: 10px; }
.captcha-block { border-top: 1px solid #1f303c; padding-top: 14px; margin-top: 2px; }
.captcha-label { display: flex; justify-content: space-between; align-items: baseline; margin-bottom: 8px; }
.captcha-label span { color: #9eb1c1; font-size: 11px; letter-spacing: .06em; }
.captcha-label small { color: #5f7789; font-size: 10px; }
.auth-error {
  border: 1px solid #6e3030; background: #241417; color: #ffc2c2;
  border-radius: 7px; padding: 8px 10px; font-size: 11px; line-height: 1.5;
}
.auth-submit {
  width: 100%; height: 42px; margin-top: 2px; border: 1px solid #4ca6bd; border-radius: 7px;
  display: flex; align-items: center; justify-content: space-between; padding: 0 16px;
  background: linear-gradient(90deg, #12516a, #0e7290); color: #ecfdff; font-size: 13px;
  font-weight: 700; letter-spacing: .08em; cursor: pointer; transition: filter .15s, transform .15s;
}
.auth-submit:hover:not(:disabled) { filter: brightness(1.12); }
.auth-submit:active:not(:disabled) { transform: translateY(1px); }
.auth-submit:disabled { opacity: .62; cursor: wait; }
.submit-arrow { color: #9ff4ff; font-size: 17px; font-weight: 400; }
.submit-loading { margin: 0 auto; color: #c9f7ff; }
.auth-switch {
  display: block; width: 100%; margin-top: 13px; border: 0; background: transparent;
  color: #7f9eb2; font-size: 11px; cursor: pointer; padding: 4px;
}
.auth-switch:hover { color: #67e8f9; }
.auth-legal { margin-top: 16px; padding-top: 13px; border-top: 1px solid #1d2d38; color: #4f6576; font-size: 9px; text-align: center; line-height: 1.5; }
.auth-input:-webkit-autofill,
.auth-input:-webkit-autofill:hover,
.auth-input:-webkit-autofill:focus {
  -webkit-text-fill-color: #e9f2f8;
  -webkit-box-shadow: 0 0 0 1000px #0d151c inset;
  transition: background-color 9999s ease-out 0s;
}
.login-footer {
  position: relative; z-index: 1; margin-top: 38px; display: flex; align-items: center; gap: 9px;
  color: #526777; font-size: 10px; letter-spacing: .12em;
}
.login-footer > span:first-child { color: #a3b5c5; font-weight: 700; }
.footer-dot { color: #344b5b; }
.footer-version { margin-left: 12px; color: #334a59; font-size: 9px; }
@media (max-width: 900px) {
  .login-page { justify-content: flex-start; padding: 34px 18px 22px; }
  .login-shell { grid-template-columns: 1fr; gap: 28px; max-width: 480px; }
  .brand-panel { padding: 6px 2px 0; }
  .brand-kicker { margin-top: 26px; }
  .brand-panel h1 { font-size: 40px; margin: 9px 0 10px; }
  .brand-desc { line-height: 1.65; }
  .feature-list { margin-top: 16px; }
  .brand-line, .brand-foot { display: none; }
  .auth-card { padding: 24px 20px 18px; }
  .login-footer { margin-top: 24px; }
}
@media (max-width: 520px) {
  .login-page { padding: 22px 12px 16px; }
  .brand-panel h1 { font-size: 34px; }
  .auth-head h2 { font-size: 24px; }
  .register-grid { grid-template-columns: 1fr; }
}
</style>
