# Puts what Splat Helper needs into the folder this file is in. Every download is checked before it is used.
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$set = '1'
$ready = Join-Path $here 'ready'
if ((Test-Path $ready) -and ((Get-Content $ready -Raw).Trim() -eq $set)) { exit 0 }

$curl = Join-Path $env:SystemRoot 'System32\curl.exe'
$tar = Join-Path $env:SystemRoot 'System32\tar.exe'
$tools = Join-Path $here 'tools'
$cache = Join-Path $here 'cache'
$env:UV_CACHE_DIR = Join-Path $cache 'uv'
$env:UV_PYTHON_INSTALL_DIR = Join-Path $here 'python'
$env:UV_NO_CONFIG = '1'
$env:UV_LINK_MODE = 'copy'
$env:SPLAT_TOOLS = $tools

function Fetch($name, $link, $sum) {
    $file = Join-Path $cache (Split-Path $link -Leaf)
    if (-not (Test-Path $file) -or (Get-FileHash $file -Algorithm SHA256).Hash -ne $sum) {
        Write-Host "`nDownloading $name"
        & $curl --fail --location --retry 3 --progress-bar --output $file $link
        if ($LASTEXITCODE) { throw "The download of $name didn't work. Check the internet connection, then open Splat Helper again." }
        if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $sum) { Remove-Item $file; throw "The download of $name was damaged. Open Splat Helper again." }
    }
    $to = Join-Path $tools $name.ToLower()
    New-Item -ItemType Directory -Force $to | Out-Null
    & $tar -xf $file -C $to
    if ($LASTEXITCODE) { throw "$name couldn't be unpacked." }
}
function Uv { & $script:uv @args; if ($LASTEXITCODE) { throw "Python couldn't be set up. Check the internet connection, then open Splat Helper again." } }

try {
    if (-not [Environment]::Is64BitOperatingSystem -or $env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { throw 'Splat Helper needs a 64-bit Intel or AMD computer.' }
    $card = ''
    $smi = Get-Command nvidia-smi -ErrorAction SilentlyContinue
    if ($smi) { $card = (& $smi.Source --query-gpu=name --format=csv,noheader | Select-Object -First 1) }
    $size = if ($card) { 'about 4 GB, and 12 GB of room' } else { 'about 500 MB, and 3 GB of room' }
    Write-Host "`nSetting up Splat Helper in $here"
    Write-Host $(if ($card) { "Found $card." } else { 'Found no NVIDIA card, so it will use Brush.' })
    Write-Host "This happens once. It downloads $size is needed."
    $need = if ($card) { 12GB } else { 3GB }
    if ((Get-Item $here).PSDrive.Free -lt $need) { throw 'There is not enough room on this disk. Move the Splat Helper folder to another one.' }
    foreach ($d in $tools, $cache) { New-Item -ItemType Directory -Force $d | Out-Null }

    Fetch 'uv' 'https://github.com/astral-sh/uv/releases/download/0.14.0/uv-x86_64-pc-windows-msvc.zip' '4599e5fcab7f4eb1c1524c2ead0a95f825971b5d32015cdc22477193b4b7e27f'
    if ($card) { Fetch 'COLMAP' 'https://github.com/colmap/colmap/releases/download/4.2.1/colmap-x64-windows-cuda.zip' 'e9c5cbd84c2ea986d2e970a2473fc2d2e6b34a2cdcf5d3df2765c319a63af881' }
    else { Fetch 'COLMAP' 'https://github.com/colmap/colmap/releases/download/4.2.1/colmap-x64-windows-nocuda.zip' 'c493d88cb4a43f21afba42cb55bf786e5434a0420e73db0ba1454c5d8b3686ae' }
    Fetch 'Brush' 'https://github.com/ArthurBrussee/brush/releases/download/v0.3.0/brush-app-x86_64-pc-windows-msvc.zip' 'b68e3e9cf052d51bf3ee30776fa5a364de7f2ba13b58443128ff797bb7bcfcd6'

    $script:uv = (Get-ChildItem $tools -Recurse -Filter uv.exe | Select-Object -First 1).FullName
    $python = Join-Path $here 'env\Scripts\python.exe'
    Write-Host "`nSetting up Python"
    # gsplat comes ready-made for Windows with exactly this Python and this PyTorch
    Uv venv --no-project --clear --python 3.10 --managed-python (Join-Path $here 'env')
    Uv pip install --python $python --only-binary :all: numpy==2.2.6 opencv-python-headless==5.1.0.95 scipy==1.15.3
    if ($card) {
        Write-Host "`nSetting up the trainer for the NVIDIA card. This is the biggest download."
        Uv pip install --python $python --only-binary :all: --index-url https://download.pytorch.org/whl/cu124 --extra-index-url https://pypi.org/simple torch==2.4.1+cu124
        Uv pip install --python $python --only-binary :all: ninja jaxtyping rich
        Uv pip install --python $python --only-binary :all: --no-deps 'https://docs.gsplat.studio/whl/gsplat/gsplat-1.5.3%2Bpt24cu124-cp310-cp310-win_amd64.whl'
        & $python -B (Join-Path $here 'maker\check.py')
        if ($LASTEXITCODE) {
            Write-Host "Our own trainer doesn't work with this card or its driver, so Brush will be used."
            Uv pip uninstall --python $python torch gsplat
        }
    }
    & $python -B -c 'import numpy, cv2'
    if ($LASTEXITCODE) { throw "Python was set up, but doesn't start." }
    Remove-Item $cache -Recurse -Force
    Set-Content $ready $set
    Write-Host "`nDone. If Windows asks about the network now, allow private networks: that lets your Mac reach this computer."
    exit 0
} catch {
    Write-Host "`n$($_.Exception.Message)" -ForegroundColor Red
    exit 1
}
