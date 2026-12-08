param([string]$ManifestPath)

# 还原后、启动游戏前的数据校验：逐表比对行数 + Flyway 版本 + Redis 队列长度。
$ErrorActionPreference = 'Stop'
$release = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$configDir = Join-Path $release 'config'
$snapshotDir = Join-Path $release 'db\snapshot'
$envFile = Join-Path $configDir '.env'
$composeFile = Join-Path $configDir 'docker-compose.prod.yml'
if (-not (Test-Path $envFile)) { throw "缺少 $envFile ，请先配置。" }

function Read-EnvFile([string]$Path) {
    $map = @{}
    foreach ($line in (Get-Content -LiteralPath $Path)) {
        $line = $line.Trim()
        if (-not $line -or $line.StartsWith('#')) { continue }
        $idx = $line.IndexOf('=')
        if ($idx -lt 1) { continue }
        $map[$line.Substring(0, $idx).Trim()] = $line.Substring($idx + 1).Trim()
    }
    return $map
}

$envMap = Read-EnvFile $envFile
foreach ($key in $envMap.Keys) { Set-Item -Path "Env:$key" -Value $envMap[$key] }
$dbUser = $envMap['AG_DB_USER']
$dbName = $envMap['AG_DB_NAME']
$dc = @('--env-file', $envFile, '-f', $composeFile)

if (-not $ManifestPath) { $ManifestPath = Join-Path $snapshotDir 'manifest.latest.txt' }
if (-not (Test-Path $ManifestPath)) { throw "找不到校验清单：$ManifestPath" }

$expected = @{}
foreach ($line in (Get-Content -LiteralPath $ManifestPath)) {
    $line = $line.Trim()
    if (-not $line -or $line.StartsWith('#')) { continue }
    $idx = $line.IndexOf('=')
    if ($idx -gt 0) { $expected[$line.Substring(0, $idx)] = $line.Substring($idx + 1).Trim() }
}

$failures = 0
$checked = 0

foreach ($key in ($expected.Keys | Where-Object { $_ -like 'TABLE.*' } | Sort-Object)) {
    $table = $key.Substring(6)
    $actualRaw = docker compose @dc exec -T postgres psql -U $dbUser -d $dbName -Atc "SELECT count(*) FROM `"$table`";"
    if ($LASTEXITCODE -ne 0) { Write-Host "FAIL $key : 查询失败"; $failures++; continue }
    $actual = $actualRaw.Trim()
    $want = $expected[$key]
    $checked++
    if ($actual -ne $want) { Write-Host "FAIL $key : 期望 $want，实际 $actual"; $failures++ }
}

$flyway = (docker compose @dc exec -T postgres psql -U $dbUser -d $dbName -Atc 'SELECT version FROM flyway_schema_history ORDER BY installed_rank DESC LIMIT 1;').Trim()
$checked++
if ($expected.ContainsKey('FLYWAY_MAX') -and $flyway -ne $expected['FLYWAY_MAX']) {
    Write-Host "FAIL FLYWAY_MAX : 期望 $($expected['FLYWAY_MAX'])，实际 $flyway"; $failures++
}

$queue = (docker compose @dc exec -T redis redis-cli ZCARD settle:expedition).Trim()
$checked++
if ($expected.ContainsKey('REDIS.SETTLE_EXPEDITION') -and $queue -ne $expected['REDIS.SETTLE_EXPEDITION']) {
    Write-Host "FAIL REDIS.SETTLE_EXPEDITION : 期望 $($expected['REDIS.SETTLE_EXPEDITION'])，实际 $queue"; $failures++
}

foreach ($pair in @(@('PG_SHA256', 'PG_DUMP'), @('REDIS_SHA256', 'REDIS_RDB'))) {
    $hashKey = $pair[0]
    $fileKey = $pair[1]
    if (-not $expected.ContainsKey($fileKey)) { continue }
    $file = Join-Path $snapshotDir $expected[$fileKey]
    if (-not (Test-Path $file)) { continue }
    $checked++
    $hash = (Get-FileHash -Algorithm SHA256 $file).Hash.ToLower()
    if ($expected.ContainsKey($hashKey) -and $hash -ne $expected[$hashKey]) {
        Write-Host "FAIL $hashKey : 快照文件与清单不一致"; $failures++
    }
}

Write-Host "已校验 $checked 项，失败 $failures 项。"
if ($failures -gt 0) {
    Write-Host '数据校验未通过：请先不要启动新服，也不要删除旧服数据。'
    exit 1
}
Write-Host '校验通过：玩家数据完整，可以启动游戏。'
