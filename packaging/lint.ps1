# Every PowerShell script, checked with PSScriptAnalyzer. Any finding fails.
$ErrorActionPreference = 'Stop'
# These scripts talk to a person or a build log, so Write-Host is what they mean.
$found = @(Get-ChildItem $PSScriptRoot -Recurse -Filter *.ps1 | ForEach-Object {
    Invoke-ScriptAnalyzer -Path $_.FullName -ExcludeRule PSAvoidUsingWriteHost
  })
# The part in C# is compiled here as well: a mistake in it would otherwise only show on Windows.
. "$PSScriptRoot/smoke/desk.ps1"
$found | ForEach-Object { "$($_.ScriptName):$($_.Line) $($_.Severity) $($_.RuleName): $($_.Message)" }
if ($found) { exit 1 }
'clean'
