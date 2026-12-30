# Downloads the speech model into models and checks its SHA-256.
#   .\scripts\download-models.ps1          English (also Russian, Ukrainian)
#   .\scripts\download-models.ps1 -Hindi   adds Hindi (also Marathi, Urdu)
param([switch]$Hindi)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"  # Invoke-WebRequest is many times slower with it

$Base = "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models"
$Dir = Join-Path (Split-Path -Parent $PSScriptRoot) "models"
$Files = [ordered]@{
    "silero_vad.onnx" = "f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31"
    "en-ru-uk.tzf"    = "78ab8bfdf294829dcc804ec9403283bb9ce4e69483ea59812c49ea5934b7ee69"
}
if ($Hindi) { $Files["hi-mr-ur.tzf"] = "8b936c34c4aa1857425c016e5e304db87419129d3509835fd539ade5ddd4a133" }

New-Item -ItemType Directory -Force $Dir | Out-Null
foreach ($name in $Files.Keys) {
    $file = Join-Path $Dir $name
    if ((Test-Path $file) -and (Get-FileHash $file -Algorithm SHA256).Hash -eq $Files[$name]) {
        Write-Output "$name is already there"
        continue
    }
    Write-Output "downloading $name"
    # Unpacked under a temporary name, so that a broken download never looks like a model.
    $gz = "$file.gz.part"; $tmp = "$file.part"
    try {
        Invoke-WebRequest "$Base/$name.gz" -OutFile $gz -UseBasicParsing
        $in = New-Object IO.Compression.GZipStream ([IO.File]::OpenRead($gz)), ([IO.Compression.CompressionMode]::Decompress)
        try {
            $out = [IO.File]::Create($tmp)
            try { $in.CopyTo($out) } finally { $out.Dispose() }
        } finally { $in.Dispose() }
        $hash = (Get-FileHash $tmp -Algorithm SHA256).Hash
        if ($hash -ne $Files[$name]) { throw "${name}: wrong SHA-256 $hash" }
        Move-Item -Force $tmp $file
    } finally {
        Remove-Item $gz, $tmp -ErrorAction SilentlyContinue
    }
}
Write-Output "models are in $Dir"
