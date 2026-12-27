# Puts the licence notices for the installer in dist. Needs cargo-about.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$dist = New-Item -ItemType Directory -Force (Join-Path $root 'dist')

cargo about generate --locked --fail `
    --manifest-path (Join-Path $root 'Cargo.toml') `
    --config (Join-Path $PSScriptRoot 'about.toml') `
    --output-file (Join-Path $dist 'THIRD-PARTY-NOTICES.txt') `
    (Join-Path $PSScriptRoot 'about.hbs')
if ($LASTEXITCODE) { throw "cargo about failed with exit code $LASTEXITCODE" }

# cargo-about falls back to a blank licence when it can't read a library's own one.
$blank = @(Select-String -Path (Join-Path $dist 'THIRD-PARTY-NOTICES.txt') -Pattern '<(year|owner|copyright holders?)>')
if ($blank.Count -ne 1) {
    throw "Expected one blank copyright line, for seahash, but found $($blank.Count). Check the warnings above and about.toml."
}

# Rust comes with the notices for its standard library.
$sysroot = rustc --print sysroot
if ($LASTEXITCODE) { throw "rustc failed with exit code $LASTEXITCODE" }
Copy-Item (Join-Path $sysroot 'share/doc/rust/COPYRIGHT-library.html') (Join-Path $dist 'RUST-NOTICES.html')
