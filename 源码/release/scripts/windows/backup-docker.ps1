param([switch]$NoRestart)

# 生产机日常备份 / 再次迁移前快照：停应用 -> 导出 PG + Redis -> 写清单 -> 恢复应用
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

$wasRunning = @()
$serviceStatus = docker compose @dc ps --services --filter 'status=running' 2>$null
if ($serviceStatus) { $wasRunning = @($serviceStatus | Where-Object { $_ -in @('backend', 'frontend') }) }

if ($wasRunning.Count -gt 0) {
    Write-Host '[冻结] 停止应用以保证快照一致...'
    docker compose @dc stop backend frontend | Out-Null
}

try {
    $ts = Get-Date -Format 'yyyyMMdd-HHmmss'
    $dump = Join-Path $snapshotDir "aggame-$ts.dump"
    $rdb = Join-Path $snapshotDir "dump-$ts.rdb"
    $manifest = Join-Path $snapshotDir "manifest-$ts.txt"
    New-Item -ItemType Directory -Force -Path $snapshotDir | Out-Null

    Write-Host '[1/3] 导出 PostgreSQL...'
    docker compose @dc exec -T postgres sh -c "pg_dump -U $dbUser -d $dbName -Fc > /tmp/ag-backup.dump"
    if ($LASTEXITCODE -ne 0) { throw 'pg_dump 失败' }
    docker compose @dc cp 'postgres:/tmp/ag-backup.dump' $dump | Out-Null
    if (-not (Test-Path $dump) -or (Get-Item $dump).Length -eq 0) { throw '数据库快照为空' }

    Write-Host '[2/3] 导出 Redis...'
    docker compose @dc exec -T redis redis-cli SAVE | Out-Null
    docker compose @dc cp 'redis:/data/dump.rdb' $rdb | Out-Null
    if (-not (Test-Path $rdb) -or (Get-Item $rdb).Length -eq 0) { throw 'Redis 快照为空' }

    Write-Host '[3/3] 写校验清单...'
    $lines = @()
    $lines += "SNAPSHOT_ID=$ts"
    $lines += "CREATED_AT=$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss zzz')"
    $lines += "PG_DUMP=$([System.IO.Path]::GetFileName($dump))"
    $lines += "REDIS_RDB=$([System.IO.Path]::GetFileName($rdb))"
    $lines += "PG_SHA256=$((Get-FileHash -Algorithm SHA256 $dump).Hash.ToLower())"
    $lines += "REDIS_SHA256=$((Get-FileHash -Algorithm SHA256 $rdb).Hash.ToLower())"
    $flyway = docker compose @dc exec -T postgres psql -U $dbUser -d $dbName -Atc 'SELECT version FROM flyway_schema_history ORDER BY installed_rank DESC LIMIT 1;'
    $lines += "FLYWAY_MAX=$($flyway.Trim())"
    $zcard = docker compose @dc exec -T redis redis-cli ZCARD settle:expedition
    $lines += "REDIS.SETTLE_EXPEDITION=$($zcard.Trim())"
    $tables = docker compose @dc exec -T postgres psql -U $dbUser -d $dbName -Atc "SELECT tablename FROM pg_tables WHERE schemaname='public' ORDER BY tablename;"
    foreach ($table in $tables) {
        if (-not $table) { continue }
        $count = docker compose @dc exec -T postgres psql -U $dbUser -d $dbName -Atc "SELECT count(*) FROM `"$table`";"
        $lines += "TABLE.$($table.Trim())=$($count.Trim())"
    }
    $lines | Set-Content -LiteralPath $manifest -Encoding UTF8
    Copy-Item -LiteralPath $manifest -Destination (Join-Path $snapshotDir 'manifest.latest.txt') -Force
    Write-Host "备份完成：$dump / $rdb / $manifest"
}
finally {
    if ($wasRunning.Count -gt 0 -and -not $NoRestart) {
        Write-Host '[恢复] 重新启动应用...'
        docker compose @dc start backend frontend | Out-Null
    }
}
