param(
    [string]$DumpPath,
    [string]$RdbPath
)

# 原生 Windows 还原路径（不装 Docker）。需要本机已装 PostgreSQL 16、Redis、Java 17。
$ErrorActionPreference = 'Stop'
$release = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$configDir = Join-Path $release 'config'
$envFile = Join-Path $configDir '.env.native'
if (-not (Test-Path $envFile)) { throw "缺少 $envFile ，请先从 .env.native.example 复制并填写。" }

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
$dbUser = $envMap['AG_DB_USER']
$dbName = $envMap['AG_DB_NAME']
$dbHost = if ($envMap.ContainsKey('AG_DB_HOST')) { $envMap['AG_DB_HOST'] } else { '127.0.0.1' }
$dbPort = if ($envMap.ContainsKey('AG_DB_PORT')) { $envMap['AG_DB_PORT'] } else { '5432' }
$pgBin = $envMap['PG_BIN']
$redisData = $envMap['AG_REDIS_DATA_DIR']
$psql = Join-Path $pgBin 'psql.exe'
$pgRestore = Join-Path $pgBin 'pg_restore.exe'
if (-not (Test-Path $psql)) { throw "找不到 $psql ，请检查 PG_BIN" }
if (-not (Test-Path $pgRestore)) { throw "找不到 $pgRestore ，请检查 PG_BIN" }
if (-not (Test-Path $redisData)) { throw "找不到 Redis 数据目录：$redisData" }

if (-not $DumpPath) {
    $candidate = Get-ChildItem -LiteralPath (Join-Path $release 'db\snapshot') -Filter 'aggame-*.dump' -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if ($candidate) { $DumpPath = $candidate.FullName }
}
if (-not $RdbPath) {
    $candidate = Get-ChildItem -LiteralPath (Join-Path $release 'db\snapshot') -Filter 'dump-*.rdb' -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if ($candidate) { $RdbPath = $candidate.FullName }
}
if (-not (Test-Path $DumpPath)) { throw "找不到数据库快照：$DumpPath" }
if (-not (Test-Path $RdbPath)) { throw "找不到 Redis 快照：$RdbPath" }

$env:PGPASSWORD = $envMap['AG_DB_PASS']

Write-Host "[1/4] 重建空数据库 $dbName ..."
& $psql -h $dbHost -p $dbPort -U $dbUser -d postgres -c "DROP DATABASE IF EXISTS $dbName WITH (FORCE);"
if ($LASTEXITCODE -ne 0) { throw 'DROP DATABASE 失败' }
& $psql -h $dbHost -p $dbPort -U $dbUser -d postgres -c "CREATE DATABASE $dbName;"
if ($LASTEXITCODE -ne 0) { throw 'CREATE DATABASE 失败' }

Write-Host "[2/4] pg_restore 导入玩家数据..."
& $pgRestore --no-owner --no-privileges -h $dbHost -p $dbPort -U $dbUser -d $dbName $DumpPath
if ($LASTEXITCODE -ne 0) { throw 'pg_restore 失败；旧服数据未被修改，可修复后重试' }

Write-Host "[3/4] 替换 Redis RDB..."
$svc = Get-Service | Where-Object { $_.Name -match 'redis|memurai' -and $_.Status -eq 'Running' } | Select-Object -First 1
if (-not $svc) { throw '未找到运行中的 Redis / Memurai 服务，请先启动 Redis 服务' }
Stop-Service -Name $svc.Name -Force
Copy-Item -LiteralPath $RdbPath -Destination (Join-Path $redisData 'dump.rdb') -Force
Start-Service -Name $svc.Name

Write-Host "[4/4] 完成。请比对 manifest.latest.txt 中的行数，再运行 start-native.ps1。"
& $psql -h $dbHost -p $dbPort -U $dbUser -d $dbName -Atc 'SELECT count(*) FROM player;'
