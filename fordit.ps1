# Kiadható fordítás: a felhasználói mappa útvonala (benne a Windows-név) nem kerül az exébe.
# A környezeti változó felülírja a .cargo\config.toml kapcsolóit, ezért a crt-static itt is kell.
$env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+crt-static', "--remap-path-prefix=$env:USERPROFILE=~") -join [char]0x1f
Set-Location $PSScriptRoot
cargo build --release
exit $LASTEXITCODE