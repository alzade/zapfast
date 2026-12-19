param(
    [switch]$Release,
    [switch]$Test,
    [string]$TargetDir
)

$env:OPENSSL_DIR = 'C:\Strawberry\c'
$env:OPENSSL_NO_VENDOR = '1'
if ($TargetDir) {
    $env:CARGO_TARGET_DIR = $TargetDir
}

if ($Test) {
    cargo test --locked --all-targets
} elseif ($Release) {
    cargo build --locked --release
} else {
    cargo build --locked
}
exit $LASTEXITCODE
