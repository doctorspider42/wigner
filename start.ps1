# Odpala cały stos: Ollama -> basal-serve -> [Chatterbox] -> [serwer mówców] -> asystent [+ widget / okno debug].
#   .\start.ps1 -Widget -Tts         # chmura na pulpicie + głos (Supertonic na CPU — VRAM zostaje dla bramki)
#   .\start.ps1 -Ui                  # okno debug
#   .\start.ps1 -Device 4            # wymuś mikrofon (inaczej: ostatni wybrany w UI, data\settings.json)
param([int]$Device = -1, [string]$Venv = "$PSScriptRoot\.venv", [string]$Model = "",
      [switch]$Ui, [switch]$Widget, [switch]$Tts, [ValidateSet("auto", "cuda", "cpu")][string]$TtsDevice = "cpu")

# Już chodzi (np. drugi raz Alt+Space → Wigner)? Zamiast drugiej kopii pokaż ustawienia.
$busUp = $false
try { $c = New-Object Net.Sockets.TcpClient; $busUp = $c.ConnectAsync("127.0.0.1", 47800).Wait(300); $c.Close() } catch {}
if ($busUp -and -not $Ui) {
    Start-Process "$PSScriptRoot\ui\target\release\wigner-widget.exe" -ArgumentList "--prefs"
    exit
}

$py = "$Venv\Scripts\python.exe"
function Start-WignerOllama([int]$Port) {
    $oldHost = $env:OLLAMA_HOST
    $oldModels = $env:OLLAMA_MODELS
    try {
        $env:OLLAMA_HOST = "127.0.0.1:$Port"
        $models = [Environment]::GetEnvironmentVariable("OLLAMA_MODELS", "User")
        # Po przeniesieniu modeli launcher może nadal dziedziczyć starą ścieżkę.
        if ($models -and (Test-Path -LiteralPath $models -PathType Container)) {
            $env:OLLAMA_MODELS = $models
        }
        Start-Process ollama -ArgumentList serve -WindowStyle Hidden -ErrorAction Stop
    } finally {
        $env:OLLAMA_HOST = $oldHost
        $env:OLLAMA_MODELS = $oldModels
    }
}

function Get-WignerModels([int]$Port) {
    $url = "http://127.0.0.1:$Port/api/tags"
    try { return Invoke-RestMethod $url -TimeoutSec 5 -ErrorAction Stop }
    catch {
        Start-WignerOllama $Port
        for ($attempt = 0; $attempt -lt 30; $attempt++) {
            Start-Sleep -Seconds 1
            try { return Invoke-RestMethod $url -TimeoutSec 2 -ErrorAction Stop } catch {}
        }
        throw "Ollama nie odpowiada na porcie $Port"
    }
}
try { Invoke-RestMethod http://127.0.0.1:8000/health -TimeoutSec 2 | Out-Null }
catch {
    $basalModel = "basal-2.0-4.5b:q5_k_m"
    $port = 11434
    if ((Get-WignerModels $port).models.name -notcontains $basalModel) {
        $port = 11439
        if ((Get-WignerModels $port).models.name -notcontains $basalModel) {
            throw "Ollama nie widzi modelu $basalModel. Sprawdź OLLAMA_MODELS."
        }
    }
    Start-Process "$Venv\Scripts\basal-serve.exe" -WindowStyle Hidden -ArgumentList @(
        "--model", "$PSScriptRoot\models\basal-2.0-4.5B-GGUF", "--mode", "ollama",
        "--ollama-model", $basalModel, "--ollama-url", "http://127.0.0.1:$port", "--host", "127.0.0.1", "--port", "8000")
    do { Start-Sleep 1; try { $ok = Invoke-RestMethod http://127.0.0.1:8000/health -TimeoutSec 2 } catch { $ok = $null } } until ($ok)
}
if ($Tts) {
    try { Invoke-RestMethod http://127.0.0.1:47801/health -TimeoutSec 2 | Out-Null }
    catch {
        # osobny venv (torch 2.6 / numpy<2 gryzą się z asystentem); asystent sam przejdzie na Chatterboxa, jak serwer wstanie
        $env:PYTHONIOENCODING = "utf-8"; $env:TQDM_DISABLE = "1"
        Start-Process "$PSScriptRoot\.venv-tts\Scripts\python.exe" -WindowStyle Hidden -ArgumentList @(
            "$PSScriptRoot\tts_server.py", "--device", $TtsDevice) `
            -RedirectStandardOutput "$PSScriptRoot\data\tts_server.log" -RedirectStandardError "$PSScriptRoot\data\tts_server.err"
    }
}
# Kto mówi (Nemotron 3 Diarization) — jeśli jest venv; asystent sam włączy mówców, jak serwer wstanie
if (Test-Path "$PSScriptRoot\.venv-diar\Scripts\python.exe") {
    try { Invoke-RestMethod http://127.0.0.1:47802/health -TimeoutSec 2 | Out-Null }
    catch {
        $env:PYTHONIOENCODING = "utf-8"; $env:TQDM_DISABLE = "1"
        Start-Process "$PSScriptRoot\.venv-diar\Scripts\python.exe" -WindowStyle Hidden -ArgumentList @("$PSScriptRoot\diar_server.py") `
            -RedirectStandardOutput "$PSScriptRoot\data\diar_server.log" -RedirectStandardError "$PSScriptRoot\data\diar_server.err"
    }
}
function Start-Ui([string]$name) {
    $exe = "$PSScriptRoot\ui\target\release\$name.exe"
    if (-not (Test-Path $exe)) { cargo build --release --manifest-path "$PSScriptRoot\ui\Cargo.toml" -p $name }
    Start-Process $exe   # samo się podłączy, jak asystent wystawi szynę zdarzeń (127.0.0.1:47800)
}
if ($Ui) { Start-Ui "wigner-debug" }
if ($Widget) { Start-Ui "wigner-widget" }
$env:PYTHONIOENCODING = "utf-8"
$a = @("$PSScriptRoot\assistant.py")
if ($Model) { $a += @("--model", $Model) }   # inaczej mózg i model z data\settings.json (wybór z UI)
if ($Device -ge 0) { $a += @("--device", $Device) }
& $py @a
