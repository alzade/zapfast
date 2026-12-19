param(
    [string]$Remote = 'fork',
    [string]$Branch = '',
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'

if ((git remote) -notcontains $Remote) {
    throw "Remote '$Remote' tidak ada."
}
$url = (git remote get-url $Remote).Trim()
if ($url -match 'crmne/zapfast') {
    throw "Remote '$Remote' adalah upstream resmi. Push ke fork, bukan upstream."
}

if (-not $Branch) {
    $Branch = (git rev-parse --abbrev-ref HEAD).Trim()
    if ($Branch -eq 'HEAD') {
        throw 'Detached HEAD: tentukan -Branch.'
    }
}

$dirty = git status --porcelain
if ($dirty) {
    throw "Working tree tidak bersih:`n$dirty"
}

$secretPatterns = @(
    '-----BEGIN [A-Z ]*PRIVATE KEY-----',
    'AKIA[0-9A-Z]{16}',
    'gh[pousr]_[A-Za-z0-9]{20,}',
    'sk_live_[A-Za-z0-9]+',
    'xox[baprs]-[A-Za-z0-9-]+',
    'ZAPFAST_MCP_TOKEN\s*[:=]\s*\S+'
)
foreach ($pattern in $secretPatterns) {
    $hits = git grep -I -n -E -e $pattern -- .
    if ($LASTEXITCODE -eq 0 -and $hits) {
        throw "Kemungkinan rahasia di tracked files:`n$hits"
    }
}

$arguments = @('push')
if ($DryRun) {
    $arguments += '--dry-run'
}
$arguments += $Remote
$arguments += "HEAD:refs/heads/$Branch"
Write-Host ("git " + ($arguments -join ' '))
git @arguments
exit $LASTEXITCODE
