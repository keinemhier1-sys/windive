# Baut dist\Windive-Setup.exe: eine Datei mit Windive, Gehirn und Python.
#
#   .\clients\windive\build-installer.ps1
#
# Das Paket:
#   bin\windive.exe       die App (Release)
#   bin\brain-src\        das Gehirn (src\freefall dieses Repos)
#   brain\python\         Python mit allen Paketen des Gehirns, aus der
#                         installierten Freefall-Fassung (oder -Python angeben)
#   LICENSE.txt           MIT (Freefall) + Hinweis
# wird zu einer .tar.gz und steckt in windive-setup.exe (include_bytes);
# das Setup entpackt sie mit dem tar.exe von Windows nach
# %LOCALAPPDATA%\Programs\Windive und ruft `windive.exe --register` auf.

param(
    [string]$Python = "C:\Program Files\Freefall\brain\python",
    [string]$Target = "C:\ft",
    # Python mit pip, falls das Paket-Python keins hat.
    [string]$HostPython = "python"
)
$ErrorActionPreference = "Stop"
$repo = (Resolve-Path "$PSScriptRoot\..\..").Path
$env:Path = "$HOME\.cargo\bin;$env:Path"
# Kurzer Zielordner: Windows' 260-Zeichen-Grenze bricht sonst den Build.
$env:CARGO_TARGET_DIR = $Target

# cargo schreibt Fortschritt und Warnungen nach stderr; mit "Stop" wäre schon
# eine Warnung ein Abbruch. Entscheidend ist allein der Exitcode.
function Invoke-Cargo {
    $ErrorActionPreference = "Continue"
    & cargo @args 2>&1 | ForEach-Object { "$_" } | Where-Object { $_ -match "^(error|warning: unused)" -or $_ -match "Finished" }
    if ($LASTEXITCODE) { throw "cargo $args" }
}

if (-not (Test-Path "$Python\python.exe")) { throw "Kein Python unter $Python (Parameter -Python)." }

Write-Host "1/4 Windive bauen (Release) ..."
Push-Location "$repo\clients"
try { Invoke-Cargo build --release --locked -p windive } finally { Pop-Location }

Write-Host "2/4 Paket zusammenstellen ..."
$stage = Join-Path $Target "stage\Windive"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force "$stage\bin\brain-src", "$stage\brain" | Out-Null
Copy-Item "$Target\release\windive.exe" "$stage\bin\"
# robocopy: Exitcodes unter 8 sind Erfolg. __pycache__ wird beim Start neu
# erzeugt (oder gar nicht: das Gehirn läuft mit -B).
robocopy "$repo\src\freefall" "$stage\bin\brain-src\freefall" /E /XD __pycache__ /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -ge 8) { throw "robocopy brain-src" }
robocopy $Python "$stage\brain\python" /E /XD __pycache__ /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -ge 8) { throw "robocopy python" }
# Die Startwort-Einrichtung installiert numpy und onnxruntime mit pip. Das
# eingebettete Python, das Freefall auf GitHub baut, hat kein pip (das lokale
# Freefall-Python schon): fehlt es, kommt es hier dazu, sonst scheitert
# "Auf Startwort hören" bei jeder frischen Installation (17.12.2026).
$sp = "$stage\brain\python\Lib\site-packages"
if (-not (Test-Path "$sp\pip")) {
    & $HostPython -m pip install --quiet --disable-pip-version-check --no-deps --target $sp "pip==26.3"
    if ($LASTEXITCODE) { throw "pip nachrüsten" }
    & "$stage\brain\python\python.exe" -I -m pip --version
    if ($LASTEXITCODE) { throw "pip im Paket läuft nicht" }
}
$global:LASTEXITCODE = 0
$license = Get-Content "$repo\LICENSE" -Raw
@"
Windive
=======
Windive baut auf Freefall auf (https://github.com/walidboulanouar/freefall),
veröffentlicht unter der MIT-Lizenz:

$license

Das mitgelieferte Python (brain\python) steht unter der Python Software
Foundation License; die Pakete darin unter ihren eigenen Lizenzen.
Das Startwort-Modell „Hey Jarvis" (openWakeWord) wird erst bei Bedarf
geladen und steht unter CC BY-NC-SA 4.0: nur für den privaten Gebrauch.
"@ | Set-Content -Encoding utf8 "$stage\LICENSE.txt"

Write-Host "3/4 Packen ..."
$payload = Join-Path $Target "stage\windive-payload.tgz"
if (Test-Path $payload) { Remove-Item -Force $payload }
& "$env:SystemRoot\System32\tar.exe" -czf $payload -C $stage .
if ($LASTEXITCODE) { throw "tar" }

Write-Host "4/4 Setup bauen ..."
$env:WINDIVE_PAYLOAD = $payload
Push-Location "$repo\clients"
try { Invoke-Cargo build --release --locked -p windive-setup } finally { Pop-Location; Remove-Item Env:\WINDIVE_PAYLOAD }

New-Item -ItemType Directory -Force "$repo\dist" | Out-Null
Copy-Item "$Target\release\windive-setup.exe" "$repo\dist\Windive-Setup.exe" -Force
$mb = [math]::Round((Get-Item "$repo\dist\Windive-Setup.exe").Length / 1MB)
Write-Host "Fertig: $repo\dist\Windive-Setup.exe ($mb MB)"
