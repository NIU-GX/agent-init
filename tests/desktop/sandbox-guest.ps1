param([Parameter(Mandatory)][ValidateSet('claude','antigravity','codex')][string]$Agent)
$ErrorActionPreference = 'Stop'
if ($env:USERNAME -ne 'WDAGUtilityAccount') {
    throw 'Run this script inside Windows Sandbox.'
}
Set-Location C:\results
$code = 1
Start-Transcript -LiteralPath C:\results\sandbox.log
try {
    # 从 Python 官方安装器准备独立解释器。
    $installer = Join-Path $env:TEMP 'python-installer.exe'
    Invoke-WebRequest -UseBasicParsing 'https://www.python.org/ftp/python/3.12.10/python-3.12.10-amd64.exe' -OutFile $installer
    $signature = Get-AuthenticodeSignature -LiteralPath $installer
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch 'Python Software Foundation') {
        throw 'Invalid Python installer signature.'
    }
    $p = Start-Process -FilePath $installer -ArgumentList '/quiet InstallAllUsers=0 TargetDir=C:\Python Include_test=0 Include_launcher=0' -Wait -PassThru -WindowStyle Hidden
    if ($p.ExitCode) { throw "Python installation failed: $($p.ExitCode)" }
    $env:PYTHONUTF8 = '1'
    $env:PYTHONUNBUFFERED = '1'
    & C:\Python\python.exe -m pip install trustme==1.2.1 certifi pillow
    if ($LASTEXITCODE) { throw 'Python dependency installation failed.' }
    if ($Agent -eq 'codex' -and !(Get-Command winget.exe -ErrorAction SilentlyContinue)) {
        Install-PackageProvider -Name NuGet -Force | Out-Null
        Install-Module Microsoft.WinGet.Client -Scope CurrentUser -Repository PSGallery -Force
        Repair-WinGetPackageManager -AllUsers
    }
    $p = Start-Process -FilePath C:\fixture\setup.exe -ArgumentList '/S /D=C:\TokenMatrix' -Wait -PassThru -WindowStyle Hidden
    if ($p.ExitCode) { throw "NSIS installation failed: $($p.ExitCode)" }
    $env:DESKTOP_EXECUTABLE = (Get-Item -LiteralPath 'C:\TokenMatrix\agent-init.exe').FullName
    Add-Content -LiteralPath "$env:SystemRoot\System32\drivers\etc\hosts" -Value "`n127.0.0.1 token-matrix.com" -Encoding ascii
    $env:DESKTOP_TEST_MODE = 'fixture'
    $env:DESKTOP_RUNNER_TYPE = 'windows-sandbox'
    & C:\Python\python.exe C:\fixture\tests\desktop\installed.py $Agent
    $code = $LASTEXITCODE
} catch {
    Write-Host ($_ | Out-String)
} finally {
    Stop-Transcript
    Set-Content -LiteralPath C:\results\exit-code.tmp -Encoding ascii -Value $code
    Move-Item -LiteralPath C:\results\exit-code.tmp -Destination C:\results\exit-code.txt
    shutdown.exe /s /t 0
}
