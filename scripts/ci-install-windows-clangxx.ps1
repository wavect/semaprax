$ErrorActionPreference = 'Stop'

# Use the same verified LLVM installation for the C and C++ test drivers.
$version = '22.1.8'
$asset = "LLVM-$version-win64.exe"
$sha256 = '16e5709785fef73c854646241c4a92c5cd574318d1b33c63330dd7721903e55c'
$installer = Join-Path $env:RUNNER_TEMP $asset
$destination = Join-Path $env:RUNNER_TEMP "semaprax-llvm-$version"

Invoke-WebRequest -Uri "https://github.com/llvm/llvm-project/releases/download/llvmorg-$version/$asset" `
    -OutFile $installer -MaximumRetryCount 3 -RetryIntervalSec 5
if ((Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash -ne $sha256) {
    throw "LLVM installer SHA-256 mismatch for $asset"
}
$install = Start-Process -FilePath $installer -ArgumentList "/S /D=$destination" -Wait -PassThru
if ($install.ExitCode -ne 0) {
    throw "LLVM installer exited with code $($install.ExitCode)"
}
$bin = Join-Path $destination 'bin'
$clang = Join-Path $bin 'clang.exe'
$clangxx = Join-Path $bin 'clang++.exe'
$clangBanner = & $clang --version
if ($LASTEXITCODE -ne 0 -or $clangBanner[0] -notmatch "^clang version $([regex]::Escape($version))\b") {
    throw "LLVM $version C compiler identity was not found at $clang"
}
$banner = & $clangxx --version
if ($LASTEXITCODE -ne 0 -or $banner[0] -notmatch "^clang version $([regex]::Escape($version))\b") {
    throw "LLVM $version compiler identity was not found at $clangxx"
}
$banner

$source = Join-Path $destination 'msvc-stl-probe.cpp'
$program = Join-Path $destination 'msvc-stl-probe.exe'
@'
#include <array>
int main() { return std::array<int, 1>{0}[0]; }
'@ | Set-Content -LiteralPath $source -Encoding ascii
& $clangxx '-std=c++17' '-Werror' $source '-o' $program
if ($LASTEXITCODE -ne 0) {
    throw 'Pinned Clang could not compile and link against the hosted Windows C++ headers'
}
& $program
if ($LASTEXITCODE -ne 0) {
    throw 'The Windows C++ toolchain probe could not run'
}

$bin | Out-File -FilePath $env:GITHUB_PATH -Encoding utf8 -Append
"CLANG=$clang" | Out-File -FilePath $env:GITHUB_ENV -Encoding utf8 -Append
"CXX=$clangxx" | Out-File -FilePath $env:GITHUB_ENV -Encoding utf8 -Append
"CLANGXX=$clangxx" | Out-File -FilePath $env:GITHUB_ENV -Encoding utf8 -Append
