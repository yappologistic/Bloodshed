# Loads desk.cs. Bitmaps live outside the core of .NET, in files that differ between its versions, so
# whichever are there get named.
$core = Get-ChildItem "$PSHOME/ref" -Filter *.dll
$bitmaps = Get-ChildItem $PSHOME -Filter System.*.dll | Where-Object Name -Match '^System\.(Drawing\.Common|Private\.Windows\..+)\.dll$'
Add-Type -Path "$PSScriptRoot/desk.cs" -ReferencedAssemblies ($core.FullName + $bitmaps.FullName)
