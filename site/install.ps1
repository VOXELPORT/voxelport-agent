# Installs the VoxelPort agent for the current user.  irm https://cli.voxelport.in/agent/install.ps1 | iex
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$base = if ($env:VOXELPORT_BASE) { $env:VOXELPORT_BASE } else { 'https://cli.voxelport.in/agent/download' }
$file = 'voxelport-agent-windows-x64.exe'
if (-not [Environment]::Is64BitOperatingSystem) { throw 'The VoxelPort agent needs 64-bit Windows.' }
$dir = Join-Path $env:LOCALAPPDATA 'Programs\VoxelPortAgent'
New-Item -ItemType Directory -Force $dir | Out-Null
$new = Join-Path $dir 'voxelport-agent.new'
Write-Host 'Downloading VoxelPort agent...'
Invoke-WebRequest -UseBasicParsing "$base/$file" -OutFile $new
$sums = (Invoke-WebRequest -UseBasicParsing "$base/SHA256SUMS").Content
if ($sums -is [byte[]]) { $sums = [Text.Encoding]::UTF8.GetString($sums) }
$want = ($sums -split "`n" | Where-Object { $_.Trim().EndsWith(" $file") } | Select-Object -First 1) -split '\s+' | Select-Object -First 1
if (-not $want -or (Get-FileHash -Algorithm SHA256 $new).Hash -ne $want.ToUpper()) {
    Remove-Item $new -Force
    throw 'The download did not match its checksum. Nothing was installed.'
}
Move-Item -Force $new (Join-Path $dir 'voxelport-agent.exe')
$path = [Environment]::GetEnvironmentVariable('Path', 'User')
if (-not (($path -split ';') -contains $dir)) {
    [Environment]::SetEnvironmentVariable('Path', ($(if ($path) { "$path;" }) + $dir), 'User')
    $env:Path += ";$dir"
}
Write-Host "Installed to $dir"
Write-Host ''
Write-Host 'Next:'
Write-Host '  voxelport-agent            link this computer and run your tunnels'
Write-Host '  voxelport-agent install    start it when you sign in to Windows'
