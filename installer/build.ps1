# Builds Veyl Setup, and the zip with the same files:
#   powershell -ExecutionPolicy Bypass -File installer\build.ps1
# They land in target\dist. Set CARGO_TARGET_DIR to build elsewhere, for example
# while a Veyl from target\release is running.
param([string]$Out = "")
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Set-Location $root
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
if (-not $Out) { $Out = Join-Path $target 'dist' }
$version = ([regex]'(?m)^version = "([^"]+)"').Match((Get-Content -Raw Cargo.toml)).Groups[1].Value
$manifest = (Get-Content -Raw extension\manifest.json | ConvertFrom-Json).version
if ($manifest -ne $version) { throw "Cargo.toml says $version, extension\manifest.json says $manifest" }

cargo build --release --locked -p veyl-desktop -p veyl-host
if ($LASTEXITCODE) { throw 'cargo build failed' }

# What goes inside: the folder is also the zip.
$files = Join-Path $target "dist-files\Veyl-$version"
if (Test-Path $files) { Remove-Item -Recurse -Force $files }
New-Item -ItemType Directory -Force $files | Out-Null
Copy-Item (Join-Path $target 'release\veyl.exe'), (Join-Path $target 'release\veyl-host.exe'), installer\START-HERE.txt, LICENSE $files
Copy-Item -Recurse extension (Join-Path $files 'extension')

$env:VEYL_PAYLOAD = $files
try {
  cargo build --release --locked -p veyl-setup
  if ($LASTEXITCODE) { throw 'cargo build failed' }
} finally {
  Remove-Item Env:VEYL_PAYLOAD
}

New-Item -ItemType Directory -Force $Out | Out-Null
$setup = Join-Path $Out "Veyl-Setup-$version.exe"
$zip = Join-Path $Out "Veyl-$version-windows.zip"
Copy-Item (Join-Path $target 'release\veyl-setup.exe') $setup -Force
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive -Path $files -DestinationPath $zip
function Get-Sha256([string]$path) {
  $stream = [IO.File]::OpenRead($path)
  try { -join ([Security.Cryptography.SHA256]::Create().ComputeHash($stream) | ForEach-Object { $_.ToString('x2') }) }
  finally { $stream.Dispose() }
}
$sums = foreach ($f in $setup, $zip) { "$(Get-Sha256 $f)  $(Split-Path -Leaf $f)" }
$sums -join "`n" | Set-Content -NoNewline -Encoding ascii (Join-Path $Out 'SHA256SUMS.txt')
Get-ChildItem $Out | Select-Object Name, Length
