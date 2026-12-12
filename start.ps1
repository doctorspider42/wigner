# Odpala cały stos: Ollama -> basal-serve -> [Chatterbox] -> [serwer mówców] -> asystent [+ widget / okno debug].
#   .\start.ps1 -Widget -Tts         # chmura + głos (Phonon wybiera CUDA, jeżeli jest zainstalowana)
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
    $ttsPort = 47801
    $phononDevice = if ($PSBoundParameters.ContainsKey("TtsDevice")) { $TtsDevice } else { "auto" }
    try { $ttsHealth = Invoke-RestMethod "http://127.0.0.1:$ttsPort/health" -TimeoutSec 2 }
    catch { $ttsHealth = $null }
    # Stary serwer CPU może nadal obsługiwać innego klienta po aktualizacji.
    if ($ttsHealth.engine -eq "phonon" -and $ttsHealth.device -eq "cpu" -and
        $ttsHealth.PSObject.Properties.Name -notcontains "fallback" -and $phononDevice -ne "cpu" -and
        (Test-Path "$PSScriptRoot\data\phonon-cuda\wigner-phonon-cuda.exe")) {
        $ttsPort = 47816
        try { $ttsHealth = Invoke-RestMethod "http://127.0.0.1:$ttsPort/health" -TimeoutSec 2 }
        catch { $ttsHealth = $null }
    }
    if (-not $ttsHealth) {
        # osobny venv (torch 2.6 / numpy<2 gryzą się z asystentem); asystent sam przejdzie na Chatterboxa, jak serwer wstanie
        $env:PYTHONIOENCODING = "utf-8"; $env:TQDM_DISABLE = "1"
        $ttsLog = if ($ttsPort -eq 47801) { "tts_server" } else { "tts_server_$ttsPort" }
        Start-Process "$PSScriptRoot\.venv-tts\Scripts\python.exe" -WindowStyle Hidden -ArgumentList @(
            "$PSScriptRoot\tts_server.py", "--port", $ttsPort, "--device", $TtsDevice, "--phonon-device", $phononDevice) `
            -RedirectStandardOutput "$PSScriptRoot\data\$ttsLog.log" -RedirectStandardError "$PSScriptRoot\data\$ttsLog.err"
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
if ($Tts) { $a += @("--tts-port", $ttsPort) }
if ($Model) { $a += @("--model", $Model) }   # inaczej mózg i model z data\settings.json (wybór z UI)
if ($Device -ge 0) { $a += @("--device", $Device) }
& $py @a
