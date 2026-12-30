$ErrorActionPreference = 'Stop'
# Local fallback when MSVC is unavailable. Run from a fresh PowerShell process.
Set-Location -LiteralPath $PSScriptRoot
$zig = Join-Path $PSScriptRoot 'target\tooling\ziglang'
if (!(Test-Path -LiteralPath "$zig\zig.exe")) { throw 'Install ziglang==0.13.0 in target/tooling first (see README)' }
$bin = Join-Path $PSScriptRoot 'target\windows\tools'
New-Item -ItemType Directory -Force -Path $bin | Out-Null
rustc +stable-gnu --edition=2024 scripts/zig-dlltool.rs -o "$bin\dlltool.exe"
if ($LASTEXITCODE) { throw 'Zig import library helper failed' }
$env:PATH = "$bin;$zig;$env:PATH"
$env:ZIG_GLOBAL_CACHE_DIR = Join-Path $PSScriptRoot 'target\zig-cache'
$env:CARGO_TARGET_DIR = Join-Path $PSScriptRoot 'target\windows'
$env:CC = 'zig cc -target x86_64-windows-gnu'
$env:AR = 'zig ar'
$env:CRATE_CC_NO_DEFAULTS = '1'
$env:CFLAGS = '-O1 -ffunction-sections -fdata-sections'
$env:LIBSQLITE3_SYS_USE_PKG_CONFIG = '0'
$rustbin = Join-Path (rustc +stable-gnu --print sysroot) 'lib\rustlib\x86_64-pc-windows-gnu\bin'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = Join-Path $rustbin 'rust-lld.exe'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS = '-C linker-flavor=ld.lld'
cargo fmt --all --check
if ($LASTEXITCODE -ne 0) { throw 'rustfmt failed' }
cargo +stable-gnu test --locked --offline
if ($LASTEXITCODE -ne 0) { throw 'Tests failed' }
cargo +stable-gnu clippy --locked --offline --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { throw 'Clippy failed' }
cargo +stable-gnu build --locked --offline --release
if ($LASTEXITCODE -ne 0) { throw 'Release failed' }
& .\target\windows\release\sql-witness.exe demo --show-keys
if ($LASTEXITCODE -ne 0) { throw 'Demo failed' }
