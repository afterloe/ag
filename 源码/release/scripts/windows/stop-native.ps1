$ErrorActionPreference = 'Stop'
$release = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$runDir = Join-Path $release 'run'
$configDir = Join-Path $release 'config'
$envFile = Join-Path $configDir '.env.native'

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

$pidFile = Join-Path $runDir 'backend.pid'
$killed = $false
if (Test-Path $pidFile) {
    $pidValue = (Get-Content -LiteralPath $pidFile | Select-Object -First 1).Trim()
    $proc = Get-Process -Id $pidValue -ErrorAction SilentlyContinue
    if ($proc) { Write-Host "停止后端 PID $pidValue"; Stop-Process -Id $pidValue -Force; $killed = $true }
    Remove-Item -LiteralPath $pidFile -Force -ErrorAction SilentlyContinue
}

if (-not $killed) {
    # 未留 pid 时按进程名兜底：Rust ag-server.exe 优先，其次旧 Java jar
    $exe = Join-Path $release 'app\ag-server.exe'
    $targets = Get-CimInstance Win32_Process -Filter "Name='ag-server.exe'" -ErrorAction SilentlyContinue |
        Where-Object { $_.ExecutablePath -eq $exe -or $_.CommandLine -like "*$release*" }
    foreach ($t in $targets) { Write-Host "停止后端 PID $($t.ProcessId)"; Stop-Process -Id $t.ProcessId -Force -ErrorAction SilentlyContinue; $killed = $true }
}
if (-not $killed) {
    $targets = Get-CimInstance Win32_Process -Filter "Name='java.exe'" -ErrorAction SilentlyContinue |
        Where-Object { $_.CommandLine -like '*ag-boot-0.1.0.jar*' }
    foreach ($t in $targets) { Write-Host "停止后端 PID $($t.ProcessId)"; Stop-Process -Id $t.ProcessId -Force -ErrorAction SilentlyContinue }
}

if (Test-Path $envFile) {
    $envMap = Read-EnvFile $envFile
    $nginxDir = $envMap['NGINX_DIR']
    $nginxExe = Join-Path $nginxDir 'nginx.exe'
    if (Test-Path $nginxExe) {
        Write-Host '停止 nginx...'
        & $nginxExe -p "$nginxDir" -s stop 2>$null | Out-Null
    }
}
Write-Host '已停止后端与前端；PostgreSQL / Redis 服务保持运行，数据不丢。'
