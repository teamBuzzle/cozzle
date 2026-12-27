# Runs the install block of docs/AGENT_INSTALL.md (section 4) as it stands there, with stand-ins for the
# release: the right checksum installs, a wrong one leaves nothing, an existing folder is not touched.
#   check-install.ps1 [-Real]    -Real: then also install the latest release, downloaded from GitHub
# Everything happens in a temporary folder. Keep this file ASCII: Windows PowerShell 5.1 misreads the rest.
param([switch] $Real)
$ErrorActionPreference = 'Stop'

function Fail($text) { throw "check-install: $text" }

$page = Get-Content -Raw -Encoding UTF8 (Join-Path $PSScriptRoot '../docs/AGENT_INSTALL.md')
$blocks = @([regex]::Matches($page, '(?ms)^```powershell\r?\n(.*?)^```') |
  ForEach-Object { $_.Groups[1].Value } | Where-Object { $_ -match 'Expand-Archive' })
if ($blocks.Count -ne 1) { Fail "expected one install block in the page, found $($blocks.Count)" }
$block = [scriptblock]::Create($blocks[0])
# A console runs pasted statements one by one, and an error in one does not stop the next.
if ($block.Ast.EndBlock.Statements.Count -ne 1) { Fail 'the install block must be a single statement' }

$work = Join-Path ([IO.Path]::GetTempPath()) "cozzle-check-$([guid]::NewGuid())"
$standIn = Join-Path $work 'release'
$standInZip = 'cozzle-v1.10.0-windows-x86_64.zip'
$saved = @{}
foreach ($key in 'LOCALAPPDATA', 'TEMP', 'TMP') { $saved[$key] = [Environment]::GetEnvironmentVariable($key) }

# The release from $standIn. Any other address than the release's own fails.
function Invoke-RestMethod($Uri) {
  if ($Uri -cne 'https://api.github.com/repos/teamBuzzle/cozzle/releases/latest') { Fail "asked for $Uri" }
  [pscustomobject]@{ tag_name = 'v1.10.0' }
}
function Invoke-WebRequest($Uri, $OutFile, [switch] $UseBasicParsing) {
  $base = 'https://github.com/teamBuzzle/cozzle/releases/download/v1.10.0/'
  if (-not $Uri.StartsWith($base)) { Fail "asked for $Uri" }
  Copy-Item (Join-Path $standIn $Uri.Substring($base.Length)) $OutFile
}

# A user folder of its own, with a space and a Korean letter in its name.
function New-User($case) {
  $user = Join-Path $work "$case $([char]0xD55C)"
  $env:LOCALAPPDATA = Join-Path $user 'Local'
  $env:TEMP = $env:TMP = Join-Path $user 'Temp'
  New-Item -ItemType Directory $env:LOCALAPPDATA, $env:TEMP | Out-Null
  Join-Path (Join-Path $env:LOCALAPPDATA 'Programs') 'cozzle'
}
function Set-Sums($line) { [IO.File]::WriteAllText((Join-Path $standIn 'SHA256SUMS.txt'), "$line`n") }
# Runs the block, which must stop with an error like $expected.
function Test-Stops($expected) {
  $said = $null
  try { & $block | Out-Null } catch { $said = "$_" }
  if ($said -notlike $expected) { Fail "expected an error like '$expected', got '$said'" }
}

try {
  New-Item -ItemType Directory $standIn, (Join-Path $work 'files') | Out-Null
  foreach ($exe in 'cozzle.exe', 'cozzle-cli.exe') { Set-Content (Join-Path (Join-Path $work 'files') $exe) "new $exe" }
  Compress-Archive (Join-Path (Join-Path $work 'files') '*') (Join-Path $standIn $standInZip)
  $good = (Get-FileHash -Algorithm SHA256 (Join-Path $standIn $standInZip)).Hash.ToLower()

  $folder = New-User 'right'
  Set-Sums "$good  $standInZip"
  $said = & $block
  if ($said -notlike 'Installed: *cozzle.exe (v1.10.0)') { Fail "unexpected output: $said" }
  foreach ($exe in 'cozzle.exe', 'cozzle-cli.exe') {
    if ((Get-Content (Join-Path $folder $exe)) -cne "new $exe") { Fail "$exe was not installed" }
  }
  'PASS: the right checksum installs'

  foreach ($line in "$('0' * 64)  $standInZip", "$good  another-file.zip") {
    $folder = New-User "wrong $($line.Length)"
    Set-Sums $line
    Test-Stops 'checksum mismatch'
    if (Get-ChildItem -Force $env:LOCALAPPDATA) { Fail 'a wrong checksum left something installed' }
  }
  'PASS: a wrong checksum stops and leaves nothing installed'

  $folder = New-User 'existing'
  Set-Sums "$good  $standInZip"
  New-Item -ItemType Directory $folder | Out-Null
  Set-Content (Join-Path $folder 'cozzle.exe') 'old'
  Test-Stops '*exists already'
  if ("$(Get-ChildItem -Force -Name $folder)" -cne 'cozzle.exe' -or (Get-Content (Join-Path $folder 'cozzle.exe')) -cne 'old') {
    Fail 'an existing install was changed'
  }
  'PASS: an existing install is not replaced'

  if ($Real) {
    # The block's own web calls. Only the API call gets a token, when there is one: runners share the
    # small number of requests GitHub allows without it.
    Remove-Item function:Invoke-WebRequest
    function Invoke-RestMethod($Uri) {
      $headers = @{}
      if ($env:GITHUB_TOKEN) { $headers.Authorization = "Bearer $env:GITHUB_TOKEN" }
      Microsoft.PowerShell.Utility\Invoke-RestMethod $Uri -Headers $headers
    }
    $folder = New-User 'real'
    # Three tries for the network; a checksum that does not match fails at once.
    for ($try = 1; ; $try++) {
      try { $said = & $block; break } catch {
        if ($try -eq 3 -or "$_" -eq 'checksum mismatch') { throw }
        "RETRY: $_"
        Start-Sleep 15
      }
    }
    foreach ($exe in 'cozzle.exe', 'cozzle-cli.exe') {
      if ((Get-Item (Join-Path $folder $exe)).Length -lt 1MB) { Fail "$exe of the release is too small" }
    }
    "PASS: the latest release: $said"
  }
} finally {
  foreach ($key in $saved.Keys) { [Environment]::SetEnvironmentVariable($key, $saved[$key]) }
  if (Test-Path $work) { Remove-Item -Recurse -Force $work }
}
