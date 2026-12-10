$ErrorActionPreference = 'Stop'
$release = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$configDir = Join-Path $release 'config'
$envFile = Join-Path $configDir '.env'
$composeFile = Join-Path $configDir 'docker-compose.prod.yml'
if (-not (Test-Path $envFile)) { throw "缺少 $envFile ，请先配置。" }

$dc = @('--env-file', $envFile, '-f', $composeFile)
Write-Host '构建并启动后端与前端...'
docker compose @dc up -d --build
if ($LASTEXITCODE -ne 0) { throw "启动失败，请查看 docker compose logs" }

Write-Host '等待后端就绪...'
$ok = $false
for ($i = 0; $i -lt 60; $i++) {
    try {
        $null = Invoke-WebRequest -Uri 'http://127.0.0.1:8080/api/cities' -UseBasicParsing -TimeoutSec 2
        $ok = $true
        break
    } catch {
        Start-Sleep -Seconds 2
    }
}
if (-not $ok) { Write-Warning '后端 120 秒内未就绪，请查看 docker compose logs backend' }
Write-Host '游戏地址：http://<生产机IP>/'
