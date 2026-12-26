# Puts what makes the splats into the folder this file is in. Every download is checked before it is used.
# For the window around it (SplatHelper.cs, or windows/src/tools.rs): a line "@0.25 Unpacking" says how far it is, and
# "! ..." what went wrong. Less than all of it: "cameras" works out where the camera was, "photos" only picks photos out of videos.
param([ValidateSet('all', 'cameras', 'photos')][string]$Level = 'all')
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$set = if ($Level -eq 'all') { '1' } else { "1 $Level" }
$ready = Join-Path $here 'ready'
if ((Test-Path $ready) -and ((Get-Content $ready -Raw).Trim() -eq $set)) { exit 0 }

function Say($part, $text) { Write-Output "@$part $text" }

$curl = Join-Path $env:SystemRoot 'System32\curl.exe'
$tar = Join-Path $env:SystemRoot 'System32\tar.exe'
$tools = Join-Path $here 'tools'
$cache = Join-Path $here 'cache'
$env:UV_CACHE_DIR = Join-Path $cache 'uv'
$env:UV_PYTHON_INSTALL_DIR = Join-Path $here 'python'
$env:UV_NO_CONFIG = '1'
$env:UV_LINK_MODE = 'copy'
$env:SPLAT_TOOLS = $tools

function Fetch($part, $name, $link, $sum) {
    Say $part "Downloading $name"
    $file = Join-Path $cache (Split-Path $link -Leaf)
    if (-not (Test-Path $file) -or (Get-FileHash $file -Algorithm SHA256).Hash -ne $sum) {
        & $curl --fail --location --retry 3 --silent --show-error --output $file $link
        if ($LASTEXITCODE) { throw "The download of $name didn't work. Check the internet connection, then try again." }
        if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $sum) { Remove-Item $file; throw "The download of $name was damaged. Try again." }
    }
    $to = Join-Path $tools $name.ToLower()
    New-Item -ItemType Directory -Force $to | Out-Null
    & $tar -xf $file -C $to
    if ($LASTEXITCODE) { throw "$name couldn't be unpacked." }
}
function Uv {
    # a virus scanner can hold on to a new file for a moment, so it gets more than one go
    foreach ($go in 1..3) { & $script:uv @args; if (-not $LASTEXITCODE) { return }; Start-Sleep 5 }
    throw "Python couldn't be set up. Check the internet connection, then try again."
}

try {
    if (-not [Environment]::Is64BitOperatingSystem -or $env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { throw 'Making splats needs a 64-bit Intel or AMD computer.' }
    $card = ''
    $smi = Get-Command nvidia-smi -ErrorAction SilentlyContinue
    if ($smi -and $Level -eq 'all') { $card = (& $smi.Source --query-gpu=name --format=csv,noheader | Select-Object -First 1) }
    if ($Level -eq 'all') { Write-Output $(if ($card) { "Found $card" } else { 'Found no NVIDIA card, so Brush will be used' }) }
    $need = if ($card) { 15GB } elseif ($Level -eq 'all') { 3GB } else { 1GB }
    if ((Get-Item $here).PSDrive.Free -lt $need) { throw 'There is not enough room on this disk. Choose another one.' }
    foreach ($d in $tools, $cache) { New-Item -ItemType Directory -Force $d | Out-Null }

    Fetch 0.01 'uv' 'https://github.com/astral-sh/uv/releases/download/0.14.0/uv-x86_64-pc-windows-msvc.zip' '4599e5fcab7f4eb1c1524c2ead0a95f825971b5d32015cdc22477193b4b7e27f'
    if ($card) { Fetch 0.03 'COLMAP' 'https://github.com/colmap/colmap/releases/download/4.2.1/colmap-x64-windows-cuda.zip' 'e9c5cbd84c2ea986d2e970a2473fc2d2e6b34a2cdcf5d3df2765c319a63af881' }
    elseif ($Level -ne 'photos') { Fetch 0.03 'COLMAP' 'https://github.com/colmap/colmap/releases/download/4.2.1/colmap-x64-windows-nocuda.zip' 'c493d88cb4a43f21afba42cb55bf786e5434a0420e73db0ba1454c5d8b3686ae' }
    if ($Level -eq 'all') { Fetch 0.12 'Brush' 'https://github.com/ArthurBrussee/brush/releases/download/v0.3.0/brush-app-x86_64-pc-windows-msvc.zip' 'b68e3e9cf052d51bf3ee30776fa5a364de7f2ba13b58443128ff797bb7bcfcd6' }

    $script:uv = (Get-ChildItem $tools -Recurse -Filter uv.exe | Select-Object -First 1).FullName
    $python = Join-Path $here 'env\Scripts\python.exe'
    Say 0.15 'Setting up Python'
    # gsplat comes ready-made for Windows with exactly this Python and this PyTorch
    Uv venv --no-project --clear --python 3.10 --managed-python (Join-Path $here 'env')
    Uv pip install --python $python --only-binary :all: numpy==2.2.6 opencv-python-headless==5.1.0.95 scipy==1.15.3
    if ($card) {
        Say 0.2 'Downloading PyTorch, the biggest part'
        Uv pip install --python $python --only-binary :all: --index-strategy unsafe-best-match --index-url https://download.pytorch.org/whl/cu124 --extra-index-url https://pypi.org/simple torch==2.4.1+cu124
        Say 0.85 'Downloading the trainer'
        Uv pip install --python $python --only-binary :all: setuptools==80.9.0 packaging ninja jaxtyping rich
        Uv pip install --python $python --only-binary :all: --no-deps 'https://github.com/nerfstudio-project/gsplat/releases/download/v1.5.3/gsplat-1.5.3%2Bpt24cu124-cp310-cp310-win_amd64.whl#sha256=62fae62e2cf233233527ba890fd322825476118edd4bd27a4e6cb36b1723003e'
        Say 0.92 'Trying the graphics card'
        & $python -B (Join-Path $here 'maker\check.py')
        if ($LASTEXITCODE) {
            Write-Output "Our own trainer doesn't work with this card or its driver, so Brush will be used."
            Uv pip uninstall --python $python torch gsplat
        }
    }
    Say 0.96 'Trying it out'
    & $python -B -c 'import numpy, cv2'
    if ($LASTEXITCODE) { throw "Python was set up, but doesn't start." }
    Remove-Item $cache -Recurse -Force
    Set-Content $ready $set
    Say 1 'Finished'
    exit 0
} catch {
    Write-Output "! $($_.Exception.Message)"
    exit 1
}
