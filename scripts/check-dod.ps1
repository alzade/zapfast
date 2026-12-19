$env:OPENSSL_DIR = 'C:\Strawberry\c'
$env:OPENSSL_NO_VENDOR = '1'
$env:RUSTDOCFLAGS = '-D warnings'

$commands = @(
    @('cargo', 'fmt', '--all', '--check'),
    @('cargo', 'clippy', '--locked', '--all-targets', '--', '-D', 'warnings'),
    @('cargo', 'clippy', '--locked', '--all-targets', '--all-features', '--', '-D', 'warnings'),
    @('cargo', 'test', '--locked', '--all-targets', '--all-features'),
    @('cargo', 'doc', '--locked', '--all-features', '--no-deps'),
    @('cargo', 'audit'),
    @('cargo', 'deny', 'check')
)

foreach ($command in $commands) {
    $executable = $command[0]
    $arguments = $command[1..($command.Length - 1)]
    Write-Output ("==> " + ($command -join ' '))
    & $executable @arguments
    if ($LASTEXITCODE -ne 0) {
        Write-Output ("FAILED: " + ($command -join ' '))
        exit $LASTEXITCODE
    }
}
Write-Output 'ALL CHECKS PASSED'
exit 0
