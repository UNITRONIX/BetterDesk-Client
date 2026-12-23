$exe = "F:\GitHub\BetterDesk-Client\flutter\build\windows\x64\runner\Release\betterdesk.exe"
$p = Start-Process -FilePath $exe -ArgumentList "--cm" -PassThru
Write-Output ("launched pid=" + $p.Id)
$alive = $false
for ($i = 0; $i -lt 9; $i++) {
    Start-Sleep -Seconds 5
    if ($p.HasExited) {
        Write-Output ("EXITED after " + (($i + 1) * 5) + "s code=" + $p.ExitCode)
        break
    }
    $p.Refresh()
    Write-Output ("t=" + (($i + 1) * 5) + "s alive=yes hwnd-title=[" + $p.MainWindowTitle + "]")
    $alive = $true
}
if ($alive -and -not $p.HasExited) {
    Write-Output ("STILL ALIVE at 45s pid=" + $p.Id)
    Stop-Process -Id $p.Id
    Start-Sleep -Seconds 2
    Write-Output ("terminated own pid=" + $p.Id)
}
$userPids = @(27308, 23076)
foreach ($u in $userPids) {
    $proc = Get-Process -Id $u -ErrorAction SilentlyContinue
    if ($proc) { Write-Output ("user instance pid=" + $u + " still running") }
    else { Write-Output ("user instance pid=" + $u + " NOT running (was it already gone?)") }
}