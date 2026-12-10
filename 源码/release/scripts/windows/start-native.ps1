$ErrorActionPreference = 'Stop'
$release = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$configDir = Join-Path $release 'config'
$runDir = Join-Path $release 'run'
$envFile = Join-Path $configDir '.env.native'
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
New-Item -ItemType Directory -Force -Path $runDir | Out-Null

$exe = Join-Path $release 'app\ag-server.exe'
$javaBin = if ($envMap.ContainsKey('JAVA_BIN')) { $envMap['JAVA_BIN'] } else { 'java' }
$jar = Join-Path $release 'app\ag-boot-0.1.0.jar'

Write-Host '[1/3] 启动后端（Rust ag-server 优先，缺失时回退 Java）...'
if (Test-Path $exe) {
    $dbHost = if ($envMap.ContainsKey('AG_DB_HOST')) { $envMap['AG_DB_HOST'] } else { '127.0.0.1' }
    $dbPort = if ($envMap.ContainsKey('AG_DB_PORT')) { $envMap['AG_DB_PORT'] } else { '5432' }
    $dbName = $envMap['AG_DB_NAME']
    $dbUser = $envMap['AG_DB_USER']
    $dbPass = $envMap['AG_DB_PASS']
    $env:AG_DB_URL = "postgres://${dbUser}:${dbPass}@${dbHost}:${dbPort}/${dbName}"
    $env:AG_BIND = '0.0.0.0:8080'
    $env:AG_CONFIG_DIR = (Join-Path $release 'app\config')
    if (-not $envMap.ContainsKey('AG_JWT_SECRET')) { throw '缺少 AG_JWT_SECRET，拒绝以默认密钥启动' }
    $p = Start-Process -FilePath $exe -WorkingDirectory $release `
        -RedirectStandardOutput (Join-Path $runDir 'backend.log') `
        -RedirectStandardError (Join-Path $runDir 'backend.err.log') `
        -WindowStyle Hidden -PassThru
} else {
    if (-not (Test-Path $jar)) { throw "找不到后端可执行文件：$exe / $jar" }
    $p = Start-Process -FilePath $javaBin -ArgumentList @('-jar', "`"$jar`"") -WorkingDirectory $release `
        -RedirectStandardOutput (Join-Path $runDir 'backend.log') `
        -RedirectStandardError (Join-Path $runDir 'backend.err.log') `
        -WindowStyle Hidden -PassThru
}
$p.Id | Set-Content -LiteralPath (Join-Path $runDir 'backend.pid') -Encoding ASCII

Write-Host '[2/3] 部署前端静态文件到 nginx...'
$nginxDir = $envMap['NGINX_DIR']
if (-not (Test-Path $nginxDir)) { throw "找不到 nginx 目录：$nginxDir" }
Copy-Item -LiteralPath (Join-Path $configDir 'nginx.native.conf') -Destination (Join-Path $nginxDir 'conf\nginx.conf') -Force
$htmlDir = Join-Path $nginxDir 'html'
if (Test-Path $htmlDir) { Remove-Item -LiteralPath $htmlDir -Recurse -Force }
Copy-Item -LiteralPath (Join-Path $release 'app\web') -Destination $htmlDir -Recurse -Force
Start-Process -FilePath (Join-Path $nginxDir 'nginx.exe') -ArgumentList "-p `"$nginxDir`"" -WorkingDirectory $nginxDir -WindowStyle Hidden

Write-Host '[3/3] 等待后端就绪...'
$ok = $false
for ($i = 0; $i -lt 60; $i++) {
    try {
        $r = Invoke-WebRequest -Uri 'http://127.0.0.1:8080/api/health' -UseBasicParsing -TimeoutSec 2
        if ($r.StatusCode -eq 200) { $ok = $true; break }
    } catch {
        try {
            $null = Invoke-WebRequest -Uri 'http://127.0.0.1:8080/api/cities' -UseBasicParsing -TimeoutSec 2
            $ok = $true; break
        } catch { Start-Sleep -Seconds 2 }
    }
}
if (-not $ok) { Write-Warning '后端 120 秒未就绪，请查看 run\backend.err.log' }
Write-Host '游戏地址：http://<生产机IP>/'
