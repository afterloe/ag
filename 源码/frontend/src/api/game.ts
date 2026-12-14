import { http } from './http'

// 类型与后端 DTO 契约对齐（Cocos 二期复用同一份 OpenAPI）
export interface CityListItem {
  id: number
  name: string
  tileId: number
  tileX: number
  tileY: number
  townhallLevel: number
  factoryLevel: number
  labLevel: number
}

export interface Cost {
  food: number
  stone: number
  oil: number
  rare: number
}

export interface BuildingInfo {
  id: number
  type: number
  name: string
  kind: string
  level: number
  workPop: number
  neededPop?: number
  fullRate?: number
  nextFullRate?: number
  rate?: number
  rateBase?: number
  ratePer?: number
  capBase?: number
  capPer?: number
  workerBase?: number
  workerPer?: number
  upgradingTo?: number
  finishAt?: number
  nextCost?: Cost
  nextTimeSec?: number
  reason?: string | null
  desc?: string
}

export interface TownhallInfo {
  level: number
  upgradingTo?: number
  finishAt?: number
  nextCost?: Cost
  nextTimeSec?: number
  reason?: string | null
  canUpgrade?: boolean
}

export interface BuildableInfo {
  type: number
  name: string
  kind: string
  cost: Cost
  timeSec: number
  workerNeed: number
  canBuild: boolean
  reason: string | null
  desc?: string
  raceBuildCostMult?: number
}

export interface CityDetail {
  id: number
  name: string
  tileId: number
  tileX: number
  tileY: number
  townhallLevel: number
  taxRate: number
  resources: { food: number; stone: number; oil: number; rare: number; gold: number }
  caps: { food: number; stone: number; oil: number; rare: number; gold: number }
  rates: {
    food: number; stone: number; oil: number; rare: number; gold: number
    foodProduce: number; foodConsumption: number
  }
  ratesDetail?: {
    base: Record<string, number>
    mayorFactor: number
    raceFactor?: number
    raceName?: string
    tech: Record<string, number>
    wild: Record<string, number>
    atCap: Record<string, boolean>
    storageTech: number
    foodConsume: number
    popFood: number
    officerGold?: number
  }
  population: number
  workingPop: number
  idlePop: number
  laborRatio: number
  storeFoodPct: number
  storeStonePct: number
  storeOilPct: number
  storeRarePct: number
  popCap: number
  popGrowthPct: number
  wallBroken: boolean
  buildings: BuildingInfo[]
  townhall: TownhallInfo
  slots: { free: { used: number; total: number }; res: { used: number; total: number } }
  buildSlots: { used: number; total: number; base?: number; boost?: number; boostUntil?: number | null }
  buildable: BuildableInfo[]
}

export interface ItemInfo {
  type: number
  category: string
  name: string
  icon: string
  desc: string
  count: number
}

export interface ItemQueue {
  targetType: string
  targetId: number
  label: string
  finishAt: number
  remainingSec: number
}

export interface ItemUseResult {
  message: string
  remaining?: number
  population?: number
  idlePop?: number
  until?: number
  finishAt?: number
  reducedSec?: number
  x?: number
  y?: number
  tileId?: number
}

export interface JewelInfo {
  type: number
  name: string
  icon: string
  desc: string
  price: number
  count: number
}

export interface RankCost {
  type: number
  name: string
  icon: string
  need: number
  owned: number
  enough: boolean
}

export interface RankInfo {
  code: number
  name: string
  citySlots: number
}

export interface RankView {
  rankCode: number
  rankName: string
  citySlots: number
  cityCount: number
  maxRank: boolean
  nextRankCode?: number
  nextRankName?: string
  nextCitySlots?: number
  citySlotGain?: number
  rewardText?: string | null
  cost: RankCost[]
  canPromote: boolean
  reason?: string | null
  ranks: RankInfo[]
}

/** 账号级种族：三族相克，加成文案由后端配置下发。 */
export interface RaceInfo {
  id: number
  key: string
  name: string
  color: string
  desc: string
  counters: number
  counterName: string
  branch: string
  branchName: string
  bonusTexts: string[]
  selected: boolean
}

export interface RaceView {
  races: RaceInfo[]
  selectedId: number | null
  eligible: boolean
  needChoice: boolean
  changeItemId: number
  unlockTownhallLevel: number
}

export interface TileInfo {
  id: number
  x: number
  y: number
  terrain: number   // 1 平原 / 2 山脉 / 3 海洋 / 4 草原 / 5 森林 / 6 沼泽 / 7 海底森林 / 8 海底油田
  level: number
  status: number    // 1 无主 2 玩家城市 3 已占领野地 4 寇
  ownerCityId: number | null
  /** 城市地块：归属城市/玩家/战力（地图悬停用） */
  cityName?: string | null
  playerId?: number | null
  playerName?: string | null
  townhallLevel?: number
  power?: number
  /** 地图弹窗预览：按地形/等级计算的产出加成（百分比整数） */
  bonus?: { food: number; stone: number; oil: number; rare: number }
  /** 地图弹窗预览：该地形可能产出的珠宝 */
  jewelCandidates?: JewelCandidate[]
  /** 无主野地守军预览：科技等级、最多兵种数、减半后的总兵力区间 */
  defenderTech?: number
  defenderMaxTypes?: number
  defenderMinCount?: number
  defenderMaxCount?: number
}

export interface MapCity {
  cityId: number
  cityName: string
  playerId: number
  playerName: string
  tileId: number
  x: number
  y: number
  townhallLevel: number
  power: number
}

export interface ExpeditionDto {
  expeditionId?: number
  oilCost?: number
  arriveAt?: number
  duplicate?: boolean
}

export interface CaptchaChallenge {
  id: string
  bg: string
  piece: string
  expiresIn: number
}

export interface PasswordKeyResponse {
  algorithm: string
  publicKey: string
}

let passwordKeyPromise: Promise<PasswordKeyResponse> | null = null

export function authPublicKey(): Promise<PasswordKeyResponse> {
  if (!passwordKeyPromise) passwordKeyPromise = authApi.publicKey().catch((e) => {
    passwordKeyPromise = null
    throw e
  })
  return passwordKeyPromise
}

/** RSA-OAEP(SHA-256) 加密密码；浏览器只把密文发给服务端。 */
export async function encryptPassword(password: string): Promise<string> {
  if (!window.crypto?.subtle) throw new Error('当前浏览器不支持安全密码传输，请升级浏览器')
  const key = await authPublicKey()
  const raw = Uint8Array.from(atob(key.publicKey), ch => ch.charCodeAt(0))
  const cryptoKey = await window.crypto.subtle.importKey(
    'spki', raw.buffer, { name: 'RSA-OAEP', hash: 'SHA-256' }, false, ['encrypt'])
  const cipher = await window.crypto.subtle.encrypt(
    { name: 'RSA-OAEP' }, cryptoKey, new TextEncoder().encode(password))
  const bytes = new Uint8Array(cipher)
  let binary = ''
  for (const byte of bytes) binary += String.fromCharCode(byte)
  return btoa(binary)
}

export const authApi = {
  captcha: () => http.get<never, CaptchaChallenge>('/auth/captcha'),
  publicKey: () => http.get<never, PasswordKeyResponse>('/auth/public-key'),
  register: (username: string, passwordCipher: string, cityName: string, troopAbbr: string,
             captchaId: string, captchaOffset: number) =>
    http.post<never, { playerId: number; token: string }>('/auth/register', {
      username, passwordCipher, cityName, troopAbbr, captchaId, captchaOffset: String(captchaOffset)
    }, { timeout: 30000 }),
  login: (username: string, passwordCipher: string, captchaId: string, captchaOffset: number) =>
    http.post<never, { playerId: number; token: string }>('/auth/login', {
      username, passwordCipher, captchaId, captchaOffset: String(captchaOffset)
    }, { timeout: 30000 }),
  logout: () => http.post('/auth/logout')
}

export const buildingApi = {
  build: (cityId: number, buildingType: number) =>
    http.post<never, { finishAt: number }>(`/cities/${cityId}/buildings`, { buildingType }),
  upgrade: (cityId: number, buildingId: number) =>
    http.post<never, { finishAt: number }>(`/cities/${cityId}/buildings/${buildingId}/upgrade`),
  downgrade: (cityId: number, buildingId: number) =>
    http.post<never, { id: number; name: string; level: number; demolished: boolean; message: string }>(
      `/cities/${cityId}/buildings/${buildingId}/downgrade`),
  upgradeTownhall: (cityId: number) =>
    http.post<never, { finishAt: number }>(`/cities/${cityId}/townhall/upgrade`),
  setWorkers: (cityId: number, buildingId: number, workPop: number) =>
    http.post<never, void>(`/cities/${cityId}/buildings/${buildingId}/workers`, { workPop }),
  storageRatio: (cityId: number, food: number, stone: number, oil: number, rare: number) =>
    http.post<never, { message: string }>(`/cities/${cityId}/storage-ratio`, { food, stone, oil, rare })
}

export const cityApi = {
  list: () => http.get<never, CityListItem[]>('/cities'),
  detail: (id: number) => http.get<never, CityDetail>(`/cities/${id}/detail`),
  setTax: (id: number, taxRate: number) =>
    http.post<never, { taxRate: number; goldPerHour: number; popGrowthPct: number }>(
      `/cities/${id}/tax`, { taxRate })
}

export const mapApi = {
  tiles: (minX: number, minY: number, maxX: number, maxY: number) =>
    http.get<never, TileInfo[]>('/map/tiles', { params: { minX, minY, maxX, maxY } }),
  cities: () => http.get<never, MapCity[]>('/map/cities')
}

// ---- 征兵（04 §兵工厂与部队生产系统） ----
export interface FactoryQueue {
  id: number
  level: number
  cap: number
  used: number
  orders: { id: number; name: string; count: number; finishAt: number }[]
}

export interface TroopInfo {
  id: number
  name: string
  alias: string
  lore?: string | null
  desc: string
  category: string
  hp: number
  armor: number
  atk: number
  speed: number
  range: number
  load: number
  foodPerUnit: number
  buildSec: number
  vsAir: number
  vsGround: number
  vsSea: number
  vsFort: number
  cost: { stone: number; oil: number; rare: number; pop: number }
  unlocked: boolean
  reason: string | null
  factoryReq: number
}

export interface ProductionView {
  factoryLevel: number
  hqLevel: number
  unitCap: number
  factories: FactoryQueue[]
  troops: TroopInfo[]
  units: { unittype: number; unitcount: number }[]
  idlePop: number
  resources: { food: number; stone: number; oil: number; rare: number; gold: number }
}

export const productionApi = {
  view: (cityId: number) => http.get<never, ProductionView>(`/cities/${cityId}/production`),
  create: (cityId: number, unitType: number, count: number, factoryId: number | null) =>
    http.post<never, void>(`/cities/${cityId}/production`, { unitType, count, factoryId }),
  rapid: (cityId: number, unitType: number, count: number) =>
    http.post<never, { orders: number; totalCount: number; perSlot: number }>(
      `/cities/${cityId}/production/rapid`, { unitType, count }),
  reallocate: (cityId: number) =>
    http.post<never, { moved: number; factories: number; message: string }>(
      `/cities/${cityId}/production/reallocate`),
  cancel: (orderId: number) => http.post<never, void>(`/production/orders/${orderId}/cancel`),
  disband: (cityId: number, unitType: number, count: number) =>
    http.post<never, { unitType: number; count: number; popReturned: number }>(
      `/cities/${cityId}/production/disband`, { unitType, count }),
}

// ---- 城防建设（第四章「城防系统」） ----
export interface DefenseView {
  wallLevel: number
  space: number
  used: number
  weapons: {
    id: number; name: string; desc: string; space: number
    hp: number; armor: number; atk: number; range: number
    vsAir: number; vsGround: number; vsSea: number
    buildSec: number
    cost: { stone: number; oil: number; rare: number }
    count: number
  }[]
  orders: { id: number; weapon: number; name: string; count: number; finishAt: number }[]
  resources: { stone: number; oil: number; rare: number }
}

export const defenseApi = {
  view: (cityId: number) => http.get<never, DefenseView>(`/defense?cityId=${cityId}`),
  build: (cityId: number, weapon: number, count: number) =>
    http.post<never, void>('/defense/build', { cityId, weapon, count }),
  cancel: (orderId: number) => http.post<never, void>(`/defense/orders/${orderId}/cancel`)
}

// ---- 城市中心「防御部署」：按战斗类型设置防御阵法与参战部队 ----
export interface GuardPlan {
  battleType: number
  battleTypeName: string
  formationId: number
  units: { type: number; name: string; count: number }[]
}
export interface GuardView {
  plans: GuardPlan[]
  availableUnits: { type: number; name: string; count: number }[]
  formations: { id: number; name: string; level: number }[]
}

export const guardApi = {
  view: (cityId: number) => http.get<never, GuardView>(`/cities/${cityId}/guard`),
  save: (cityId: number, battleType: number, formationId: number, units: Record<number, number>) =>
    http.post<never, { battleType: number; formationId: number }>(`/cities/${cityId}/guard`, {
      battleType, formationId, units
    })
}

// ---- 科技研究（10-科技系统） ----
export interface TechInfo {
  id: number
  name: string
  category: string
  effect: string
  level: number
  capLevel: number
  /** 本城实际生效等级（科研中心 / 对应建筑限制后的值） */
  effectiveLevel: number
  effectiveReason: string | null
  queued: boolean
  canResearch: boolean
  reason: string | null
  nextCost: { food: number; stone: number; oil: number; rare: number; gold: number; timeSec: number } | null
}

export interface TechView {
  labLevel: number
  slots: number
  projects: { id: number; techId: number; name: string; targetLevel: number; finishAt: number }[]
  techs: TechInfo[]
  gold: number
  raceTechCostMult?: number
  raceTechSpeedMult?: number
  raceName?: string
}

export const techApi = {
  view: (cityId: number) => http.get<never, TechView>(`/cities/${cityId}/tech`),
  start: (cityId: number, techId: number) => http.post<never, void>(`/cities/${cityId}/tech/${techId}/start`),
  cancel: (projectId: number) => http.post<never, void>(`/tech/projects/${projectId}/cancel`)
}

export const itemApi = {
  my: () => http.get<never, ItemInfo[]>('/items'),
  queues: (cityId: number) => http.get<never, ItemQueue[]>(`/items/queues?cityId=${cityId}`),
  use: (cityId: number, itemType: number, options: Record<string, unknown> = {}) =>
    http.post<never, ItemUseResult>('/items/use', { cityId, itemType, ...options })
}

export const jewelApi = {
  my: () => http.get<never, JewelInfo[]>('/jewels'),
  collectLogs: (limit = 20) => http.get<never, CollectJewelLog[]>(`/jewels/collect-logs?limit=${limit}`)
}

export const rankApi = {
  view: () => http.get<never, RankView>('/rank'),
  promote: () => http.post<never, RankView>('/rank/promote')
}

export const raceApi = {
  view: () => http.get<never, RaceView>('/race'),
  choose: (raceId: number) => http.post<never, RaceView>('/race/choose', { raceId })
}

// ---- 军官系统（07-军官系统） ----
export interface OfficerSkill { name: string; level: number }

export interface PogeQuota { extra: number; quota: number }

export interface OfficerBusyInfo {
  expeditionId: number
  type: number
  typeName: string
  status: string
  statusName: string
  tileId: number
  tileX?: number
  tileY?: number
  destination: string
  departAt?: number
  arriveAt?: number
  endAt?: number
  label: string
}

export interface OfficerInfo {
  id: number
  name: string
  nickname: string | null
  star: number
  typeName: string
  level: number
  exp: number
  expNeed: number
  logi: number; logiCap: number
  mil: number; milCap: number
  scholar: number; scholarCap: number
  /** 破格令：已用额外上限 / 剩余额度（07 §5.2） */
  poge: { logi: PogeQuota; mil: PogeQuota; scholar: PogeQuota; [key: string]: PogeQuota }
  mayorSince: number | null
  mayor: boolean
  busy?: boolean
  busyInfo?: OfficerBusyInfo | null
  recruitCost: number | null
  skills: OfficerSkill[]
}

export interface AcademyView {
  academyLevel: number
  capacity: number
  freeRefresh: number
  refreshCost: number
  autoRefreshAt?: number
  gold: number
  officers: OfficerInfo[]
}

export interface StaffView {
  staffLevel: number
  capacity: number
  used: number
  mayorOfficerId: number | null
  officers: OfficerInfo[]
}

export interface OfficerTransferDestination {
  id: number
  name: string
  tileId: number
  staffLevel: number
  capacity: number
  used: number
  free: number
}

export interface OfficerTransferView {
  cityId: number
  cityName: string
  staffLevel: number
  capacity: number
  used: number
  officers: OfficerInfo[]
  destinations: OfficerTransferDestination[]
}

export const officerApi = {
  academy: (cityId: number) => http.get<never, AcademyView>(`/cities/${cityId}/officers/academy`),
  refresh: (cityId: number) => http.post<never, AcademyView>(`/cities/${cityId}/officers/refresh`),
  recruit: (cityId: number, officerId: number) =>
    http.post<never, void>(`/cities/${cityId}/officers/${officerId}/recruit`),
  staff: (cityId: number) => http.get<never, StaffView>(`/cities/${cityId}/officers/staff`),
  transferOptions: (cityId: number) =>
    http.get<never, OfficerTransferView>(`/cities/${cityId}/officers/transfer-options`),
  transfer: (officerId: number, toCityId: number) =>
    http.post<never, {
      officerId: number; officerName: string; fromCityId: number; toCityId: number;
      toCityName: string; capacity: number; used: number; free: number; mayorCleared: boolean
    }>(`/officers/${officerId}/transfer`, { toCityId }),
  appointMayor: (cityId: number, officerId: number) =>
    http.post<never, { productionFactor: number }>(`/cities/${cityId}/officers/${officerId}/mayor`),
  removeMayor: (cityId: number) => http.delete<never, void>(`/cities/${cityId}/officers/mayor`),
  setNickname: (officerId: number, nickname: string) =>
    http.post<never, void>(`/officers/${officerId}/nickname`, { nickname }),
  dismiss: (officerId: number) => http.post<never, void>(`/officers/${officerId}/dismiss`),
  /** 道具使用（07 §5.2/§5.3）：兵书残卷/破格令需 attr；演武卷/真传卷需 skillId */
  useItem: (officerId: number, itemType: number, attr?: string, skillId?: number) =>
    http.post<never, { message: string }>(`/officers/${officerId}/use-item`,
      { itemType, attr: attr ?? null, skillId: skillId ?? null }),
  /** 换技能（07 §5.3）：3 技能满时随机消耗 1 个，随机获得未掌握 1 级技能。 */
  swapSkill: (officerId: number) =>
    http.post<never, {
      message: string
      removed: { name: string; level: number }
      gained: { name: string; level: number }
    }>(`/officers/${officerId}/swap-skill`)
}

export interface HqExpedition {
  id: number
  type: number
  status: string
  fromX: number
  fromY: number
  fromCityName?: string
  toX: number
  toY: number
  toTerrainName?: string
  toStatus?: number
  toLabel?: string
  toCityName?: string | null
  units: Record<string, number>
  departAt: number
  endAt: number
  canRetreat: boolean
  phantom?: boolean
}

export interface BattleReport {
  id: number
  type: number
  createdAt: number
  payload: {
    expeditionId: number
    actionType?: number
    tileId?: number
    viewerSide?: 'ATTACKER' | 'DEFENDER'
    pvp?: boolean
    pvpLabel?: string | null
    privacyHidden?: boolean
    target?: {
      tileId?: number
      tileX?: number
      tileY?: number
      terrain?: number
      terrainName?: string
      targetKind?: string
      targetKindLabel?: string
      cityId?: number
      cityName?: string
      cityCode?: string
      playerId?: number
      playerName?: string | null
      townhallLevel?: number
    }
    tileX: number
    tileY: number
    tileLevel: number
    winner: string
    totalRounds: number
    officerExpGain?: number
    punishment?: {
      cityKept?: boolean
      populationCleared?: boolean
      highestBuildingDowngraded?: boolean
    }
    defenderName: string
    battlefield: { length: number; note: string }
    panels: {
      side: string; name: string; officer: string | null; formation: string
      officerName?: string | null
      officerStats?: { mil: number; scholar: number; logi: number } | null
      officerSkills?: { id: number; level: number }[]
      formationId?: number
      formationLevel?: number
      formationName?: string
      formationBonus?: Record<string, number>
      formationCounter?: { mult: number; kind: string; target: string }
      raceId?: number | null
      raceName?: string | null
      raceBonus?: {
        name?: string; branch?: string; branchAttrMult?: number; rangeMult?: number
        critRateAdd?: number; dodgeRateAdd?: number; counters?: string; finalDamageBonus?: number
      }
      techs?: Record<string, number>
      hidden?: boolean
      hiddenLabel?: string
      units: { troopType: number; name: string; label?: string; phantom?: boolean; count: number; atk?: number; armor?: number; hp?: number; speed?: number; range?: number; hidden?: boolean; raceBonus?: { branchAttrMult?: number; rangeMult?: number }; atkFormula?: string; atkParts?: StatParts; armorParts?: StatParts; hpParts?: StatParts; speedParts?: StatParts; rangeParts?: StatParts; breakdown?: { atk: string; base: Record<string, number>; atkParts?: StatParts; armorFormula?: string; hpFormula?: string; speedFormula?: string; rangeFormula?: string } }[]
      defense?: { name: string; count: number; hp?: number; armor?: number; atk?: number; range?: number }[]
      wall?: { hp: number; armor: number; label?: string; infinite?: boolean }
    }[]
    rounds: {
      round: number
      declarations: string[]
      actions: Record<string, any>[]
      endState: Record<string, Record<string, number>>
    }[]
    lossReport: {
      side: string
      lines: {
        kind?: 'troop' | 'defense' | 'wall'
        troopType?: number
        name: string
        start?: number
        end?: number
        startHp?: number
        endHp?: number
        armor?: number
        label?: string
        infinite?: boolean
      }[]
    }[]
    attacker: { type: number; name: string; count: number; loss: number; survived: number }[]
    defender: { type: number; name: string; count: number; loss: number }[]
    loot: Record<string, number>
    drops: Record<string, number>
    intel?: {
      available: boolean
      reason?: string
      result?: string
      tileX?: number
      tileY?: number
      tileLevel?: number
      terrain?: number
      terrainName?: string
      targetKind?: string
      targetKindLabel?: string
      city?: { cityId: number; cityName: string; playerId: number; playerName: string | null; townhallLevel: number } | null
      cityResources?: Record<string, number>
      population?: number
      units?: { troopType: number; name: string; count: number }[]
      officer?: { name: string; mil: number; scholar: number; logi: number; skills?: { id: number; level: number }[] } | null
      formation?: { id: number; name: string; level: number } | null
      techs?: Record<string, number>
      wall?: { hp: number; armor: number } | null
      defense?: { name: string; count: number; atk: number; armor: number; hp: number; range: number }[]
      defenderTechNote?: string
    }
    phantom?: boolean
    activityName?: string
    phantomBody?: string
    phantomResult?: string
    phantomAttacks?: number
    phantomDamage?: number
    phantomNote?: string
    live?: LiveBattleView
  }
}

/** 实时战斗观战状态（后端 LiveBattleService.live）。 */
export interface LiveBattleUnit {
  side: string
  name: string
  troopType: number
  count: number
  startCount: number
  pos: number
  hp?: number
  armor?: number
  atk?: number
  speed?: number
  range?: number
  defenseWeapon?: boolean
  alive: boolean
  hidden?: boolean
}

export interface LiveBattleView {
  status: 'BATTLE' | 'QUEUED' | 'FINISHED'
  phase: 'PREP' | 'ROUND' | 'QUEUED' | 'FINISHED'
  prepSeconds: number
  roundSeconds: number
  readyAt: number
  nextRoundAt: number
  queuePosition: number
  round: number
  maxRounds: number
  winner: string | null
  privacyHidden?: boolean
  pvp?: boolean
  viewerSide?: 'ATTACKER' | 'DEFENDER'
  state?: {
    round: number
    maxRounds: number
    finished: boolean
    winner: string | null
    battlefield: { length: number; note: string }
    units: LiveBattleUnit[]
    wall?: { name: string; hp: number; startHp: number; armor: number; count: number; label?: string; infinite?: boolean }
    rounds: any[]
    panels: BattleReport['payload']['panels']
  }
}

export interface StatParts {
  base: number
  race?: number
  officer: number
  tech: number
  formation: number
  final: number
}

export interface BattleCommand {
  troopType: number
  action: 'ADVANCE' | 'HOLD' | 'BACK' | 'TARGET'
  targetType?: number | null
}

export const reportApi = {
  list: (cityId: number, limit = 50) =>
    http.get<never, BattleReport[]>(`/reports?cityId=${cityId}&limit=${limit}`),
  live: (reportId: number) =>
    http.get<never, LiveBattleView>(`/reports/${reportId}/live`),
  command: (reportId: number, commands: BattleCommand[]) =>
    http.post<never, { ok: boolean; queued?: number; reason?: string; phase?: string; nextRoundAt?: number }>(
      `/reports/${reportId}/command`, { commands })
}


// ---- 资源交易中心（设计文档第四章 1） ----
export interface TradeResource {
  type: number
  name: string
  icon: string
  amount: number
  price: number
  buyPrice: number
  sellPrice: number
  netPrice: number
}

export interface TradeJewel {
  type: number
  name: string
  icon: string
  count: number
  price: number
  netPrice: number
}

export interface TradeOrder {
  id: number
  orderType: 'RESOURCE_BUY' | 'RESOURCE_SELL' | 'JEWEL_SELL'
  resourceType?: number | null
  jewelType?: number | null
  name: string
  icon: string
  quantity: number
  goldAmount: number
  status: 'QUEUED' | 'DELIVERING'
  createdAt: number
  deliverAt?: number | null
}

export interface TradeView {
  level: number
  slots: number
  used: number
  deliveryLines: number
  delivering: number
  gold: number
  food: number
  stone: number
  oil: number
  rare: number
  resources: TradeResource[]
  jewels: TradeJewel[]
  orders: TradeOrder[]
  now: number
}

export const tradeApi = {
  view: (cityId: number) => http.get<never, TradeView>(`/cities/${cityId}/trade`),
  create: (cityId: number, body: {
    side: 'BUY' | 'SELL' | 'JEWEL_SELL'
    resource?: string
    jewelType?: number
    quantity: number
  }) => http.post<never, TradeView>(`/cities/${cityId}/trade/orders`, body),
  cancel: (orderId: number) => http.post<never, TradeView>(`/trade/orders/${orderId}/cancel`)
}

// ---- 医院（近24小时战损 + 黄金治疗） ----
export interface HospitalLoss {
  troopType: number
  name: string
  count: number
  goldPerUnit: number
  gold: number
  lastLostAt: number
}

export interface HospitalView {
  cityId: number
  hospitalLevel: number
  techLevel: number
  ratePct: number
  windowHours: number
  losses: HospitalLoss[]
  totalGold: number
  gold: number
  canHeal: boolean
  reason: string | null
}

export const hospitalApi = {
  view: (cityId: number) => http.get<never, HospitalView>(`/cities/${cityId}/hospital`),
  healAll: (cityId: number) => http.post<never, { healed: Record<string, number>; gold: number; goldLeft: number }>(
    `/cities/${cityId}/hospital/heal`)
}


// ---- 我的野地（01 §10） ----
export interface WildlandGarrisonUnit {
  unitType: number
  name: string
  count: number
}

export interface WildlandCollect {
  startAt: number
  elapsedSec: number
  credited: number
  W: number
  L: number
  N: number
  R: number
  Lg?: number
  keys?: string[]
  projectedTotal: number
  projectedPer: number
  officerId?: number | null
  officerName?: string | null
  capped: boolean
}

export interface JewelCandidate {
  type: number
  name: string
  icon: string
  desc: string
  price: number
}

export interface WildlandGarrison {
  expeditionId: number
  units: WildlandGarrisonUnit[]
  resources: { food: number; stone: number; oil: number; rare: number; gold: number }
  officer?: { id: number; name: string; logi: number } | null
  collecting?: boolean
  collect?: WildlandCollect | null
}

export interface WildlandInfo {
  tileId: number
  x: number
  y: number
  terrain: number
  terrainName: string
  level: number
  nextDecayAt?: string | null
  cityId: number
  cityName: string
  bonus: { food: number; stone: number; oil: number; rare: number }
  garrison: WildlandGarrison[]
  hasGarrison: boolean
  collecting?: boolean
  jewelCandidates?: JewelCandidate[]
}

export interface WildlandCitySummary {
  id: number
  name: string
  townhallLevel: number
  count: number
  cap: number
}

export interface WildlandView {
  total: number
  cities: WildlandCitySummary[]
  wildlands: WildlandInfo[]
}

/** 12.2 采集摇奖：逐次判定（每满 8h 一次，最多 3 次）+ 全不中才兜底 1 颗 */
export interface JewelRollDetail {
  index: number
  hours: number
  hit: boolean
  jewel: { type: number; name: string; icon: string; price: number } | null
}

export interface CollectStopResult {
  tileId: number
  expeditionId: number
  collecting: boolean
  jewels: { type: number; name: string; icon: string; price?: number; count: number }[]
  jewelElapsedHours: number
  jewelRollCount: number
  jewelHitCount: number
  jewelRolls: JewelRollDetail[]
  jewelGuaranteed: boolean
  jewelGuaranteedJewel: { type: number; name: string; icon: string; price: number } | null
}

export interface CollectJewelLog {
  id: number
  tileId: number
  terrain: number
  startAt: number | null
  endAt: number | null
  elapsedHours: number
  rollCount: number
  hitCount: number
  guaranteed: boolean
  detail: { rolls?: JewelRollDetail[]; guaranteedJewel?: JewelRollDetail['jewel'] | null
    jewels?: CollectStopResult['jewels'] }
}

export const wildlandApi = {
  list: () => http.get<never, WildlandView>('/wildlands'),
  abandon: (tileId: number) =>
    http.post<never, { tileId: number; released: boolean }>(`/wildlands/${tileId}/abandon`),
  startCollect: (tileId: number, expeditionId?: number, officerId?: number | null) =>
    http.post<never, { tileId: number; expeditionId: number; collecting: boolean }>(
      `/wildlands/${tileId}/collect/start`,
      { ...(expeditionId ? { expeditionId } : {}), ...(officerId ? { officerId } : {}) }),
  stopCollect: (tileId: number, expeditionId?: number) =>
    http.post<never, CollectStopResult>(`/wildlands/${tileId}/collect/stop`,
      expeditionId ? { expeditionId } : {}),
  foundCity: (tileId: number, body?: { name?: string; troopAbbr?: string }) =>
    http.post<never, { cityId: number; name: string; tileId: number;
      food: number; stone: number; oil: number; rare: number; gold: number; population: number;
      troops?: Record<string, number> }>(
      `/wildlands/${tileId}/found-city`, body ?? {})
}

export const expeditionApi = {
  preview: (body: { cityId: number; toTileId: number; units: Record<string, number> }) =>
    http.post<never, {
      distance: number; speed: number; marchSec: number; oilCost: number;
      load: number; carry: number; cityOil: number; residentHalf?: boolean;
      raceName?: string; raceOilMult?: number; raceUnitCapMult?: number
    }>('/expeditions/preview', body),
  create: (body: {
    type: number
    cityId: number
    toTileId: number
    units: Record<string, number>
    cargo?: Record<string, number>
    officerId?: number | null
    idempotentKey: string
  }) => http.post<never, ExpeditionDto>('/expeditions', body),
  retreat: (id: number) => http.post(`/expeditions/${id}/retreat`),
  active: (cityId: number) => http.get<never, {
    hqLevel: number; slots: number; occupied: number; expeditions: HqExpedition[]
  }>(`/expeditions/active?cityId=${cityId}`)
}

// ---- 阵法（09 章；账号级，指挥部队入口） ----
export interface FormationInfo {
  id: number
  name: string
  learned: boolean
  level: number
  maxLevel: number
  effect: string
  nextEffect?: string | null
  bigNames: string[]
  smallNames: string[]
  speedMod?: number | null
}

export interface FormationView {
  learned: FormationInfo[]
  all: FormationInfo[]
  slots: number
  used: number
  maxLevel: number
  scroll: number
  book: number
}

export interface FormationResult {
  message: string
  learned: { id: number; name: string; level: number }
  forgotten?: { id: number; name: string } | null
}

export const formationApi = {
  view: () => http.get<never, FormationView>('/formations'),
  learn: () => http.post<never, FormationResult>('/formations/learn'),
  learnSpecific: (formationId: number, replaceId = 0) =>
    http.post<never, FormationResult>('/formations/learn-specific', { formationId, replaceId }),
  upgrade: (formationId: number) =>
    http.post<never, FormationResult>('/formations/upgrade', { formationId })
}

// ---- 全区排行榜（新增：战力榜 + 官职榜） ----
export interface PowerRankRow {
  rank: number
  playerId: number
  username: string
  raceId?: number
  raceName?: string
  raceKey?: string
  cityCount?: number
  power: number
  army: number
  tech: number
  defense: number
  officer: number
  formation: number
  me: boolean
}

export interface OfficialRankRow {
  rank: number
  playerId: number
  username: string
  raceId?: number
  raceName?: string
  raceKey?: string
  cityCount?: number
  rankCode: number
  rankName: string
  power: number
  me: boolean
}

export interface LivePower {
  power: number
  army: number
  tech: number
  defense: number
  officer: number
  formation: number
}

export interface LeaderboardPage {
  page: number
  size: number
  total: number
  list: (PowerRankRow | OfficialRankRow)[]
  me: { rank: number | null; power: number | null; live: LivePower | null }
}

export const leaderboardApi = {
  power: (page: number, size = 30) =>
    http.get<never, LeaderboardPage>(`/leaderboard/power?page=${page}&size=${size}`),
  official: (page: number, size = 30) =>
    http.get<never, LeaderboardPage>(`/leaderboard/official?page=${page}&size=${size}`),
  me: () =>
    http.get<never, { live: LivePower; rank: number | null; power: number | null }>('/leaderboard/me')
}

// ---- 每日签到（累计天数 / 28 天一轮 / 里程碑自动发放） ----
export interface SignInRewardRule {
  itemType: number
  label: string
  randomized: boolean
}

export interface SignInMilestone {
  day: number
  claimed: boolean
  unlocked: boolean
  rewards: SignInRewardRule[]
}

export interface SignInReward {
  itemType: number
  count: number
  label: string
  name: string
  icon: string
}

export interface SignInStatus {
  today: string
  signedToday: boolean
  cycle: number
  cycleDays: number
  cycleDaysMax: number
  totalDays: number
  lastSignDate: string | null
  daily: SignInRewardRule[]
  registration: SignInRewardRule[]
  milestones: SignInMilestone[]
  rewards?: SignInReward[]
}

export const signInApi = {
  status: () => http.get<never, SignInStatus>('/signin'),
  sign: () => http.post<never, SignInStatus>('/signin')
}

// ---- 域外黑洞活动 ----
export interface PhantomStatus {
  gameDay: string
  resetHour: number
  raceId: number
  raceName: string
  raceKey?: string | null
  dailyAttempts: number
  used: number
  remaining: number
  liveAttacks: number
  liveDamage: number
  rank: number | null
}

export interface PhantomStartResult {
  battleId: number
  reportId: number
  gameDay: string
  seq: number
  totalUnits: number
  marchSec: number
  limbTotal: number
}

export interface PhantomRankRow {
  rank: number
  playerId: number
  username: string
  attacks: number
  damage: number
  battles: number
  me: boolean
}

export interface PhantomRankPage {
  gameDay: string
  page: number
  size: number
  total: number
  list: PhantomRankRow[]
  me: { rank: number; attacks: number; damage: number; battles: number } | null
}

export interface PhantomRewardRule {
  itemType: number
  count?: number
  min?: number
  max?: number
  label: string
}

export interface PhantomConfig {
  dailyAttempts: number
  resetHour: number
  marchSec: number
  returnMinSec: number
  returnMaxSec: number
  limbRatioPercent: number
  limbMaxTotal?: number
  maxRounds: number
  reviveAfterRounds?: number
  reviveBaseChancePercent?: number
  reviveChanceStepPercent?: number
  reflectStartRound?: number
  reflectChancePercent?: number
  reflectRatioPercent?: number
  participationRewards: PhantomRewardRule[]
  rankRewards: { minRank: number; maxRank: number; rewards: PhantomRewardRule[] }[]
}

export const phantomApi = {
  status: () => http.get<never, PhantomStatus>('/phantom/status'),
  config: () => http.get<never, PhantomConfig>('/phantom/config'),
  start: (body: { cityId: number; units: Record<string, number>; officerId?: number | null; formationId?: number | null }) =>
    http.post<never, PhantomStartResult>('/phantom/start', body),
  rank: (day: string, page = 1, size = 30) =>
    http.get<never, PhantomRankPage>(`/phantom/rank?day=${encodeURIComponent(day)}&page=${page}&size=${size}`)
}


// ---- 公告 / 系统邮件 ----
export interface AnnouncementAttachment {
  type: 'resource' | 'item' | 'jewel'
  count: number
  key?: string
  name: string
  iconKind: 'resources' | 'items' | 'jewels'
  iconId: number
  itemType?: number
  jewelType?: number
}

export interface AnnouncementItem {
  id: number
  announcementId: number
  title: string
  body: string
  attachments: AnnouncementAttachment[]
  publishAt: number
  expireAt: number
  read: boolean
  claimed: boolean
  expired: boolean
  claimable: boolean
  claimedAt: number | null
}

export interface AnnouncementList {
  items: AnnouncementItem[]
  unread: number
}

export interface AnnouncementClaimResult {
  id: number
  cityId: number
  rewards: AnnouncementAttachment[]
  food: number
  stone: number
  oil: number
  rare: number
  gold: number
  claimedAt: number
}

export const announcementApi = {
  list: () => http.get<never, AnnouncementList>('/announcements'),
  unread: () => http.get<never, { unread: number }>('/announcements/unread'),
  read: (id: number) => http.post<never, { ok: boolean }>(`/announcements/${id}/read`),
  claim: (id: number) => http.post<never, AnnouncementClaimResult>(`/announcements/${id}/claim`)
}
