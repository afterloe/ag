param(
    [string]$DumpPath,
    [string]$RdbPath
)

# 在 Windows 10 上把快照还原到 Docker 容器。执行前请确保 Docker Desktop 已启动并切换到 Linux 容器。
$ErrorActionPreference = 'Stop'
$release = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$configDir = Join-Path $release 'config'
$envFile = Join-Path $configDir '.env'
$composeFile = Join-Path $configDir 'docker-compose.prod.yml'

if (-not (Test-Path $envFile)) {
    throw "缺少 $envFile 。请先把 config\.env.example 复制为 config\.env 并填写密码与 AG_JWT_SECRET。"
}

function Read-EnvFile([string]$Path) {
    $map = @{}
    foreach ($line in (Get-Content -LiteralPath $Path)) {
        $line = $line.Trim()
        if (-not $line -or $line.StartsWith('#')) { continue }
        $idx = $line.IndexOf('=')
        if ($idx -lt 1) { continue }
        $key = $line.Substring(0, $idx).Trim()
        $value = $line.Substring($idx + 1).Trim()
        $map[$key] = $value
    }
    return $map
}

$envMap = Read-EnvFile $envFile
foreach ($key in $envMap.Keys) { Set-Item -Path "Env:$key" -Value $envMap[$key] }

$dbUser = $envMap['AG_DB_USER']
$dbName = $envMap['AG_DB_NAME']
if (-not $dbUser -or -not $dbName) { throw "config\.env 缺少 AG_DB_USER / AG_DB_NAME" }

$dc = @('--env-file', $envFile, '-f', $composeFile)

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

Write-Host "[1/6] 停止旧的应用容器，避免还原期间继续写入..."
docker compose @dc stop backend frontend 2>$null | Out-Null

Write-Host "[2/6] 启动 PostgreSQL 与 Redis..."
docker compose @dc up -d postgres redis
if ($LASTEXITCODE -ne 0) { throw "启动数据库容器失败" }

Write-Host "[3/6] 等待 PostgreSQL 就绪..."
$ready = $false
for ($i = 0; $i -lt 60; $i++) {
    docker compose @dc exec -T postgres pg_isready -U $dbUser -d $dbName *> $null
    if ($LASTEXITCODE -eq 0) { $ready = $true; break }
    Start-Sleep -Seconds 2
}
if (-not $ready) { throw "PostgreSQL 60 秒内未就绪，请查看 docker compose logs postgres" }

Write-Host "[4/6] 还原数据库：$([System.IO.Path]::GetFileName($DumpPath))"
docker compose @dc cp "$DumpPath" 'postgres:/tmp/ag-restore.dump'
if ($LASTEXITCODE -ne 0) { throw "复制 dump 到容器失败" }
docker compose @dc exec -T postgres pg_restore --clean --if-exists --no-owner --no-privileges -U $dbUser -d $dbName /tmp/ag-restore.dump
if ($LASTEXITCODE -ne 0) { throw "pg_restore 失败；旧服数据未被修改，可修复后重试" }

Write-Host "[5/6] 还原 Redis 到点队列：$([System.IO.Path]::GetFileName($RdbPath))"
docker compose @dc cp "$RdbPath" 'redis:/data/dump.rdb'
if ($LASTEXITCODE -ne 0) { throw "复制 RDB 到容器失败" }
docker compose @dc restart redis
if ($LASTEXITCODE -ne 0) { throw "重启 Redis 失败" }
for ($i = 0; $i -lt 30; $i++) {
    docker compose @dc exec -T redis redis-cli ping *> $null
    if ($LASTEXITCODE -eq 0) { break }
    Start-Sleep -Seconds 1
}

Write-Host "[6/6] 还原完成。请先运行 verify-docker.ps1 校验，再运行 start-docker.ps1 启动游戏。"
