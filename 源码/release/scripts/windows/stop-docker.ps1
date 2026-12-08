$ErrorActionPreference = 'Stop'
$release = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$configDir = Join-Path $release 'config'
$envFile = Join-Path $configDir '.env'
$composeFile = Join-Path $configDir 'docker-compose.prod.yml'
if (-not (Test-Path $envFile)) { throw "缺少 $envFile ，请先配置。" }

$dc = @('--env-file', $envFile, '-f', $composeFile)
Write-Host '停止后端与前端（保留 PostgreSQL / Redis 数据）...'
docker compose @dc stop backend frontend
Write-Host '已停止。数据库与 Redis 容器仍在运行，数据不会丢失。'
