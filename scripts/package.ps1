# Builds wisp.exe and zips it with the English and Hindi models into dist.
param([string]$Version)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
& "$PSScriptRoot\download-models.ps1" -Hindi
cargo build --release --locked --manifest-path "$Root\Cargo.toml" --target-dir "$Root\target"
if ($LASTEXITCODE -ne 0) { throw "build failed" }

if (-not $Version) { $Version = "v" + (Select-String -Path "$Root\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value }
$stage = "$Root\dist\wisp-$Version-windows-x64"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force "$stage\models" | Out-Null
Copy-Item "$Root\target\release\wisp.exe", "$Root\README.md" $stage
Copy-Item "$Root\LICENSE" "$stage\LICENSE.txt"
Copy-Item "$Root\vendor\tinyasr\LICENSE" "$stage\LICENSE-tinyasr.txt"
foreach ($m in "silero_vad.onnx", "en-ru-uk.tzf", "hi-mr-ur.tzf") { Copy-Item "$Root\models\$m" "$stage\models" }
Compress-Archive -Force -Path "$stage\*" -DestinationPath "$stage.zip"
$mb = { param($p) [math]::Round((Get-ChildItem -Recurse -File $p | Measure-Object Length -Sum).Sum / 1MB, 1) }
Write-Output "$stage.zip : $(& $mb "$stage.zip") MB, $(& $mb $stage) MB unpacked"
