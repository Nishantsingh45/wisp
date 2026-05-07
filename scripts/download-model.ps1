#!/usr/bin/env pwsh
# Downloads the whisper-small q5_1 quantized model from HuggingFace.
# Verifies SHA-256 and skips the download if the file already exists with the right hash.

$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$ProjectRoot = Split-Path -Parent $ScriptDir
$ModelsDir = Join-Path $ProjectRoot "models"
$ModelFile = Join-Path $ModelsDir "ggml-small-q5_1.bin"
$ModelUrl  = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin"

# Expected SHA-256 from the HuggingFace upstream. If HF reuploads (they do, occasionally,
# when the ggml format is bumped), update this. To regenerate after verifying the file:
#   (Get-FileHash .\models\ggml-small-q5_1.bin -Algorithm SHA256).Hash.ToLower()
$ExpectedSha = "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb"

if (-not (Test-Path $ModelsDir)) {
    New-Item -ItemType Directory -Path $ModelsDir | Out-Null
}

if (Test-Path $ModelFile) {
    $existingHash = (Get-FileHash $ModelFile -Algorithm SHA256).Hash.ToLower()
    if ($existingHash -eq $ExpectedSha) {
        Write-Output "Model already present and verified: $ModelFile"
        exit 0
    }
    Write-Output "Existing model failed hash check, re-downloading..."
    Remove-Item $ModelFile -Force
}

Write-Output "Downloading $ModelUrl ..."
Write-Output "(~190 MB, this may take a few minutes)"

# Use BITS for resumable transfer if available, fall back to Invoke-WebRequest
try {
    Start-BitsTransfer -Source $ModelUrl -Destination $ModelFile -DisplayName "whisper-small q5_1"
} catch {
    Write-Output "BITS unavailable, falling back to Invoke-WebRequest..."
    Invoke-WebRequest -Uri $ModelUrl -OutFile $ModelFile -UseBasicParsing
}

$actualHash = (Get-FileHash $ModelFile -Algorithm SHA256).Hash.ToLower()
Write-Output "Downloaded SHA-256: $actualHash"

if ($actualHash -ne $ExpectedSha) {
    Write-Warning "Hash mismatch! Expected $ExpectedSha, got $actualHash."
    Write-Warning "This may be a benign upstream reupload. Update the ExpectedSha in this script after verifying the file."
    Write-Warning "Keeping the file at $ModelFile so you can inspect it."
    exit 1
}

Write-Output "Model downloaded and verified: $ModelFile"
