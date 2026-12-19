"""Zawsze-słuchający asystent: mikrofon -> Silero VAD -> Whisper -> bufor 365 dni -> basal (bramka) -> Claude -> głos.

  python assistant.py --list-devices
  python assistant.py --device 4
  python assistant.py --wav test.wav --no-tts      # test z pliku zamiast mikrofonu
"""
from __future__ import annotations

import argparse
import collections
import dataclasses
import difflib
import io
import json
import os
import queue
import re
import sqlite3
import subprocess
import sys
import threading
import time
import wave
from pathlib import Path

import httpx
import numpy as np

import asr
import brain
from sound_events import SoundDetector, TimedSound, align_sounds, marked_text
import fast
import integrations
import gemini_video
import agent_sessions
import reminders
import situation
import speakers
import standing
import transcript_privacy
import perms
import events
import gate
import remote_compute
import remote_audio
import remote_whisper
from interjections import Interjections, Spontaneous, level_of
from mic_audio import MicPipeline, MicSettings
from datetime import datetime

from transcript import Transcript

SR = 16000
CHUNK = 512                     # 32 ms — rozmiar ramki Silero VAD przy 16 kHz
# Wczesny podgląd szybkich akcji (tylko w trakcie sytuacji): przy krótkiej pauzie w środku wypowiedzi
# Whisper bierze samą końcówkę (od poprzedniej pauzy) i sprawdza frazy. Bramka i mózg dalej dostają
# całe wypowiedzi po zwykłej ciszy (--silence-ms), więc ich kontekst się nie zmienia.
PEEK_SILENCE_MS = 280
# Ile dźwięku SPRZED wykrycia mowy doklejamy do wypowiedzi. Silero łapie start dopiero po kilku ramkach mowy,
# a ciche początki („no…”, „a ja…”) przy 0,32 s potrafiły się ucinać („aki”, „o i poprzedni”).
PREROLL_CHUNKS = 16   # 16 × 32 ms ≈ 0,5 s
PEEK_MAX_S = 3.0
DATA = Path(__file__).parent / "data"

# Whisper lubi zmyślać w ciszy / szumie — to są jego klasyki po polsku
HALLUCINATIONS = ("amara.org", "napisy", "dziękuję za obejrzenie", "za oglądanie", "prawa zastrzeżone", "subskryb", "zapraszam na kolejny",
                  "do zobaczenia w następnym", "transkrypcja", "tłumaczenie")
# Samo „Dziękuję.” bywa wynikiem krótkiego stuknięcia. Sprawdzamy, czy w nagraniu
# jest co najmniej 192 ms ciągłej, wyraźnie wykrytej mowy (6 ramek Silero po 32 ms).
THANKS_SPEECH_FRAMES = 6
THANKS_SPEECH_THRESHOLD = 0.75

sys.stdout.reconfigure(encoding="utf-8")


def log(icon: str, msg: str):
    try:
        print(f"{time.strftime('%H:%M:%S')} {icon} {msg}", flush=True)
    except (OSError, ValueError):
        pass   # konsola rodzica zniknęła (np. odpalony z aktualizatora) — log i tak idzie na szynę
    events.bus.emit("log", icon=icon.strip(), msg=msg)


# ---------------------------------------------------------------- ASR
def load_whisper(name: str, device: str, clean: bool = False) -> asr.Engine:
    """Model mowy z asr_models.json (Whisper albo Cohere) — nazwa to id z manifestu albo stara nazwa Whispera."""
    try:
        return asr.load(name, device, log=lambda m: log("🧠", m), clean=clean)
    except Exception as e:
        raise SystemExit(f"Model mowy nie wstał: {e}")


@dataclasses.dataclass
class SpeechPrefix:
    """Surowe fragmenty jednej wypowiedzi, bez publikacji i bez wykonywania poleceń."""
    model: asr.Engine
    offset: int = 0
    segments: list = dataclasses.field(default_factory=list)
    running: bool = False

    def append(self, chunk, words):
        offset = self.offset / SR
        parts = self.model.segments(chunk, language="pl", word_times=words)
        self.segments.extend(shift_segments(parts, offset))
        self.offset += len(chunk)


def shift_segments(parts, offset):
    return [asr.Segment(p.start + offset, p.end + offset, p.text, p.no_speech_prob, p.avg_logprob,
                        [asr.Word(w.start + offset, w.end + offset, w.word) for w in (p.words or [])])
            for p in parts]


def transcribe(model, audio: np.ndarray, context: str | None = None, *, word_times=False, prefix=None) -> str:
    """`context` — podpowiedź dla Whispera (ostatnia odpowiedź asystenta) TYLKO w trybie rozmowy:
    pomaga rozpoznać krótkie kontynuacje („a teraz zapal”). Na stałe by szkodziła — hotwords=imię
    sprawiało, że Whisper wstawiał imię wszędzie."""
    offset = prefix.offset if prefix and prefix.model is model else 0
    segs = model.segments(audio[offset:], language="pl", context=context if model.supports_context else None,
                          word_times=word_times)
    if offset:
        segs = prefix.segments + shift_segments(segs, offset / SR)
    # pewność Whispera (najsłabszy kawałek): bełkot ma ~-1, wyraźna mowa ~-0,3 — patrz UNSURE_LP
    transcribe.last_lp = min((s.avg_logprob for s in segs), default=0.0)
    text = " ".join(s.text.strip() for s in segs if s.no_speech_prob < 0.8).strip()
    # kawałki z czasami (względem początku nagrania) — do podziału wypowiedzi między mówców
    transcribe.last_parts = [(s.start, s.end, s.text.strip()) for s in segs if s.no_speech_prob < 0.8 and s.text.strip()]
    transcribe.last_words = [(w.start, w.end, w.word) for s in segs if s.no_speech_prob < 0.8
                             for w in (s.words or [])] if word_times else []
    raw = " ".join(s.text.strip() for s in segs).strip()
    why = None
    if not raw:
        why = "pusto"
    elif not text:
        why = "cisza wg Whispera (no_speech_prob)"
    elif any(h in text.lower() for h in HALLUCINATIONS):
        why = "typowa halucynacja Whispera"
    elif sum(c.isalpha() for c in text) >= 4 and text.upper() == text:
        why = "same wielkie litery („KONIEC!”) — napisy z filmów, nie mowa"
    if why:
        events.bus.emit("asr_dropped", raw=raw, why=why,
                        no_speech=[round(s.no_speech_prob, 2) for s in segs])
        return ""
    return text


def has_sustained_speech(model, audio: np.ndarray) -> bool:
    from torch import from_numpy

    model.reset_states()
    consecutive = 0
    for start in range(0, len(audio) - CHUNK + 1, CHUNK):
        frame = from_numpy(audio[start:start + CHUNK])
        if model(frame, SR).item() < THANKS_SPEECH_THRESHOLD:
            consecutive = 0
            continue
        consecutive += 1
        if consecutive >= THANKS_SPEECH_FRAMES:
            return True
    return False


# ---------------------------------------------------------------- jedna instancja + wyjątki do logu
def is_wigner_server(process, key: str, root: Path) -> bool:
    # start.ps1 może uruchomić serwer przez junction (F: → G:). Sprawdzamy
    # właściwy skrypt lub launcher, nie dowolny argument z nazwą projektu.
    for arg in process.cmdline()[:2]:
        path = Path(arg)
        if path.name.lower() not in (key, key + ".exe"):
            continue
        if not path.is_absolute():
            path = Path(process.cwd()) / path
        if path.resolve().is_relative_to(root):
            return True
    return False


def single_instance():
    """Dwa asystenty naraz = oba słuchają, oba odpowiadają (tak powstała „pętla”). Blokujemy plikiem."""
    DATA.mkdir(exist_ok=True)
    f = open(DATA / "assistant.lock", "a+")
    f.seek(0)
    try:
        if sys.platform == "win32":
            import msvcrt
            msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl
            fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        f.seek(0)
        pid = f.read().strip() or "?"
        raise SystemExit(f"Asystent już działa (PID {pid}). Zamknij tamten, zanim odpalisz drugi.")
    f.seek(0)
    f.truncate()
    f.write(str(os.getpid()))
    f.flush()
    return f


def install_crash_logging():
    """Nieobsłużone wyjątki (też z wątków) lądują w logu sesji z pełnym tracebackiem."""
    import traceback

    def hook(exc_type, exc, tb, thread=None):
        events.bus.emit("crash", thread=thread or "main", error=repr(exc),
                        traceback="".join(traceback.format_exception(exc_type, exc, tb)))

    old = sys.excepthook

    def sys_hook(t, e, tb):
        hook(t, e, tb)
        old(t, e, tb)

    sys.excepthook = sys_hook
    old_th = threading.excepthook

    def th_hook(a):
        hook(a.exc_type, a.exc_value, a.exc_traceback, a.thread.name if a.thread else None)
        old_th(a)

    threading.excepthook = th_hook


# ---------------------------------------------------------------- ustawienia + urządzenia
SETTINGS = DATA / "settings.json"
_SETTINGS_LOCK = threading.Lock()


def load_settings() -> dict:
    try:
        return json.loads(SETTINGS.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}


def save_settings(**changes):
    with _SETTINGS_LOCK:
        st = load_settings()
        st.update(changes)
        pending = SETTINGS.with_suffix(".tmp")
        pending.write_text(json.dumps(st, ensure_ascii=False, indent=2), encoding="utf-8")
        pending.replace(SETTINGS)


def input_devices() -> list[dict]:
    """MME dla dotychczasowych ustawień oraz wejścia WASAPI w formacie urządzenia."""
    import sounddevice as sd
    try:
        default = sd.query_devices(kind="input")["index"]
    except Exception:
        default = None
    hosts = sd.query_hostapis()
    return [{"index": i, "name": d["name"], "host": hosts[d["hostapi"]]["name"], "default": i == default}
            for i, d in enumerate(sd.query_devices())
            if d["max_input_channels"] > 0 and (d["hostapi"] == 0 or hosts[d["hostapi"]]["name"] == "Windows WASAPI")]


def output_devices() -> list[dict]:
    import sounddevice as sd
    hosts = sd.query_hostapis()
    host = next((i for i, h in enumerate(hosts) if h["name"] == "Windows WASAPI"), sd.default.hostapi)
    return [{"index": i, "name": d["name"], "host": hosts[host]["name"],
             "default": i == hosts[host]["default_output_device"]}
            for i, d in enumerate(sd.query_devices()) if d["hostapi"] == host and d["max_output_channels"] > 0]


def voice_stream(device, samplerate, dtype):
    import sounddevice as sd
    extra = sd.WasapiSettings(auto_convert=True) if device and device["host"] == "Windows WASAPI" else None
    return sd.OutputStream(device=device["index"] if device else None, extra_settings=extra,
                           samplerate=samplerate, channels=1, dtype=dtype)


# ---------------------------------------------------------------- przerywanie (barge-in)
def norm_words(text: str) -> list[str]:
    """Małe litery, bez polskich znaków i interpunkcji — żeby „Dość!” == „dosc” i echo się zgadzało."""
    import unicodedata
    t = unicodedata.normalize("NFKD", text.lower().replace("ł", "l"))
    t = "".join(c for c in t if not unicodedata.combining(c))
    return re.findall(r"[a-z0-9]+", t)


GREETINGS = {"hej", "ej", "okej", "ok", "halo", "sluchaj", "no", "a", "dobra"}


# „Wigner?”, „Wigner, halo?”, „Wigner, słyszysz?” — samo wołanie, bez treści
CALL_WORDS = GREETINGS | {"i", "co", "ty", "tam", "jestes", "slyszysz", "sluchasz", "prosze", "no", "hallo", "halo", "noo",
                          "w", "sensie", "ciebie", "tobie", "do", "to", "bylo", "mowie", "mowilem", "mowilam",
                          "chodzi", "chodzilo", "mi", "o", "tez", "ze", "wlasnie", "przeciez"}
RECALL_S = 60.0   # tyle sekund wstecz szukamy prośby, którą bramka odrzuciła
# W oknie rozmowy bramka nie ma szans na bełkocie („jednak zaświeć” → „Właś wiedziałeś po obrotach”, p=0.05).
# Jak Whisper sam jest niepewny, a słów jest kilka, decyzję oddajemy mózgowi — on czyta po brzmieniu,
# a na szum mówi [CISZA]. Pomiar na 100 nagraniach: bełkotliwe polecenia ~-1,0, wyraźne „Dupa.” -0,57.
UNSURE_LP = -0.8
# Tryb debug w widgecie: ile może trwać etap, zanim podświetli go na czerwono [s]
STAGE_BUDGET = {"whisper": 1.0, "bramka": 1.0, "kolejka": 0.5, "mózg": 3.0, "skrót": 0.2, "głos": 1.5, "akcja": 1.0}
WARM_EVERY_S = 60.0          # co tyle sprawdzamy, czy coś nie stygnie
GATE_IDLE_S = 10 * 60        # basal trzyma model w VRAM 30 min (keep_alive) — pingujemy dużo wcześniej


def name_only(text: str, named: str) -> bool:
    """Wypowiedź to samo imię (plus „halo”, „słyszysz?”) — człowiek woła, bo nie zareagowaliśmy."""
    return all(w == named or w in CALL_WORDS for w in norm_words(text))


def addressed_by_name(text: str, threshold: float = 0.66) -> str | None:
    """Czy wypowiedź zaczyna się od imienia asystenta (do 2 pierwszych słów, po „hej”/„okej”).
    Rozmyte, bo Whisper przekręca: „Wigran”, „Wignerze”, „Vigner”. Zwraca usłyszane słowo albo None."""
    name = norm_words(gate.ASSISTANT_NAME)
    if not name:
        return None
    words = [w for w in norm_words(text) if w not in GREETINGS][:2]
    for w in words:
        if len(w) >= 4 and difflib.SequenceMatcher(None, w, name[0]).ratio() >= threshold:
            return w
    return None


# Sprawdzamy całą komendę: „zamknij okno” i „nie przestawaj” nie uciszają głosu.
STOP_COMMAND = re.compile(
    r"(?:(?:prosze|juz|no|dobra|ej|hej) )*"
    r"(?:stop+|dosc|przestan(?: (?:mowic|gadac))?|wystarczy|starczy|cisza|cicho|"
    r"(?:zamknij|zatkaj) (?:sie|gebe|morde)|utkaj(?: sie)?|zamilcz|nie (?:mow|gadaj)|"
    r"basta|niewazne|spokoj|koniec|halt)(?: (?:juz|prosze))*"
)


def stop_command(text: str) -> bool:
    words = norm_words(text)
    name = norm_words(gate.ASSISTANT_NAME)
    return bool(STOP_COMMAND.fullmatch(" ".join(w for w in words if w not in name)))


BARGE_MIN_RMS = 0.006
BARGE_THRESHOLD = 0.8
FOLLOWUP_S = gate.FOLLOWUP_S   # okno rozmowy po odpowiedzi asystenta: bramka z niższym progiem   # poniżej — cisza w pokoju, nie ma czego słuchać


# ---------------------------------------------------------------- TTS
TTS_URL = "http://127.0.0.1:47801"   # tts_server.py (Chatterbox, osobny venv)


def split_sentences(text: str) -> list[str]:
    """Na zdania, żeby pierwsze zagrało, zanim reszta się wygeneruje. Krótkie skleja z następnym."""
    parts = [p.strip() for p in re.split(r"(?<=[.!?…])\s+", text) if p.strip()]
    out: list[str] = []
    for p in parts:
        if len(out) > 1 and len(out[-1]) < 25:   # pierwszy kawałek zostaje krótki — od niego zależy, kiedy padnie pierwsze słowo
            out[-1] += " " + p
        else:
            out.append(p)
    return out or [text]


def chatterbox_ok(http: httpx.Client) -> dict | None:
    try:
        r = http.get(f"{TTS_URL}/health", timeout=1.0)
        return r.json() if r.status_code == 200 else None
    except (httpx.HTTPError, ValueError):
        return None


def queue_iter(q: queue.Queue):
    """Zdania z kolejki aż do None — tak strumień od Claude'a zasila mowę."""
    while (s := q.get()) is not None:
        yield s


def speech_tempo(pcm: np.ndarray, sr: int, speed: float) -> np.ndarray:
    """Zmień tempo mono float32 bez zmiany wysokości głosu."""
    if speed == 1.0 or not pcm.size:
        return pcm
    import av

    graph = av.filter.Graph()
    graph.threads = 1  # pula wątków dla każdego zdania jest droższa niż sam filtr
    source = graph.add_abuffer(sample_rate=sr, format="flt", layout="mono", channels=1)
    tempo = graph.add("atempo", str(speed))
    sink = graph.add("abuffersink")
    source.link_to(tempo)
    tempo.link_to(sink)
    graph.configure()
    frame = av.AudioFrame.from_ndarray(pcm.reshape(1, -1), format="flt", layout="mono")
    frame.sample_rate = sr
    frame.pts = 0
    source.push(frame)
    source.push(None)
    chunks = []
    while True:
        try:
            chunks.append(sink.pull().to_ndarray().ravel())
        except av.error.EOFError:
            return np.concatenate(chunks) if chunks else pcm


def speak_chatterbox(sentences, http: httpx.Client, on_play=lambda s: None, stop: threading.Event | None = None,
                     first_steps: int = 5, wait_for_voice=lambda: None, on_finished=lambda: None, device=None,
                     gain=lambda: 1.0, tempo=lambda: 1.0):
    """Synteza zdanie po zdaniu w tle + odtwarzanie z amplitudą dla chmury (zdarzenia `voice`).
    `sentences` może być generatorem, który dopiero się zapełnia (strumień od Claude'a).
    `gain()` = głośność 0–1, czytana co blok, więc suwak działa w trakcie zdania."""
    q: queue.Queue = queue.Queue(maxsize=2)

    def enqueue(item):
        while stop is None or not stop.is_set():
            try:
                q.put(item, timeout=0.05)
                return
            except queue.Full:
                continue

    def producer():
        try:
            for i, s in enumerate(sentences):
                if stop is not None and stop.is_set():
                    break
                t0 = time.perf_counter()
                # pierwsze zdanie: mniej kroków syntezy => szybciej pierwszy dźwięk; resztę i tak
                # generujemy w trakcie mówienia, więc dostaje pełną jakość
                r = http.post(f"{TTS_URL}/tts", json={"text": s, "steps": first_steps if i == 0 else None}, timeout=180)
                r.raise_for_status()
                sr = int(r.headers["X-Sample-Rate"])
                pcm = np.frombuffer(r.content, dtype=np.float32)
                try:
                    pcm = speech_tempo(pcm, sr, tempo())
                except Exception as exc:
                    events.bus.emit("error", msg=f"Tempo mowy: {exc} — odtwarzam w oryginalnym tempie")
                events.bus.emit("tts_chunk", i=i, text=s, engine="serwer", synth_s=round(time.perf_counter() - t0, 2),
                                audio_s=round(len(pcm) / sr, 2))
                enqueue((sr, pcm, s))
        except Exception as e:
            enqueue(e)
        enqueue(None)

    threading.Thread(target=producer, daemon=True).start()
    stream = None
    try:
        cut = False
        while not cut and (stop is None or not stop.is_set()):
            try:
                item = q.get(timeout=0.05)
            except queue.Empty:
                continue
            if item is None:
                break
            if isinstance(item, Exception):
                raise item
            if stop is not None and stop.is_set():
                break
            sr, pcm, sentence = item
            # Podejrzenie wtrącenia może wstrzymać kolejny fragment, ale nie przeciąć słowa.
            wait_for_voice()
            if stop is not None and stop.is_set():
                break
            on_play(sentence)
            if stream is None or stream.samplerate != sr:
                if stream is not None:
                    stream.close()
                stream = voice_stream(device, sr, "float32")
                stream.start()
            block = max(1, sr // 30)  # ~30 Hz dla chmury; też tak często sprawdzamy „przerwij”
            for i in range(0, len(pcm), block):
                if stop is not None and stop.is_set():
                    cut = True
                    break
                b = pcm[i:i + block]
                events.bus.emit("voice", rms=round(float(np.sqrt(np.mean(b * b))), 5))
                g = gain()
                stream.write((b if g >= 0.999 else b * np.float32(g)).reshape(-1, 1))   # blokuje w tempie odtwarzania
            else:
                on_finished()
    finally:
        if stream is not None:
            if stop is not None and stop.is_set():
                stream.abort()   # wyrzuć bufor — cisza natychmiast, a nie po dograniu reszty
            else:
                stream.stop()
            stream.close()


def speak_sapi(text: str, stop: threading.Event | None = None, device=None, volume: int = 100):
    """Paulina z SAPI. Na `stop` ubijamy PowerShella — milknie od razu."""
    ps = ("$ErrorActionPreference='Stop'; [Console]::InputEncoding=[Text.Encoding]::UTF8; "
          "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; "
          f"try {{ $s.SelectVoice('Microsoft Paulina Desktop') }} catch {{}}; $s.Rate = 1; $s.Volume = {max(0, min(100, int(volume)))}; ")
    if device:
        ps += "$wav = New-Object IO.MemoryStream; $s.SetOutputToWaveStream($wav); "
    ps += "$s.Speak([Console]::In.ReadToEnd()); $s.Dispose(); "
    if device:
        ps += "$wav.WriteTo([Console]::OpenStandardOutput())"
    with subprocess.Popen(["powershell", "-NoProfile", "-Command", ps], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)) as p:
        payload = text.encode("utf-8")
        while True:
            if stop is not None and stop.is_set():
                p.kill()
                p.communicate()
                return
            try:
                audio, _ = p.communicate(payload, timeout=0.05)
                break
            except subprocess.TimeoutExpired:
                payload = None
        if p.returncode:
            raise RuntimeError(f"SAPI zakończyło się kodem {p.returncode}")
    if device:
        with wave.open(io.BytesIO(audio)) as wav, voice_stream(device, wav.getframerate(), "int16") as stream:
            while stop is None or not stop.is_set():
                chunk = wav.readframes(max(1, wav.getframerate() // 30))
                if not chunk:
                    return
                stream.write(np.frombuffer(chunk, dtype="<i2").reshape(-1, 1))
            stream.abort()


# ---------------------------------------------------------------- główna pętla
@dataclasses.dataclass
class DictationSwitch:
    armed: bool
    owner: object


@dataclasses.dataclass
class ListeningSwitch:
    enabled: bool


def microphone_blocks(assistant):
    previous = None
    while True:
        item = assistant.audio_q.get()
        if item is None:
            return
        if isinstance(item, (DictationSwitch, ListeningSwitch)):
            yield item, None, None, False
            continue
        if not assistant.can_listen:
            continue
        if isinstance(item, np.ndarray):  # plik WAV / test segmentera
            yield item, None, None, time.time() < assistant.mute_until
            continue
        pipeline, data, reference, muted = item
        if pipeline is not assistant.mic_pipeline:
            continue
        if previous is not pipeline:
            assistant.reset_segmenter = True
            assistant.barge_ring.clear()
            previous = pipeline
        for speech, full in pipeline.process(data, assistant.mic_settings):
            yield speech, full, reference, muted


@dataclasses.dataclass
class ReplyAudio:
    spontaneous_token: threading.Event | None = None
    trace: dict | None = None
    brain_start: float = dataclasses.field(default_factory=time.perf_counter)
    chat_t: float = dataclasses.field(default_factory=time.time)
    sentences: queue.Queue = dataclasses.field(default_factory=queue.Queue)
    stopped: threading.Event = dataclasses.field(default_factory=threading.Event)
    done: threading.Event = dataclasses.field(default_factory=threading.Event)
    played: list[str] = dataclasses.field(default_factory=list)
    script: list[str] = dataclasses.field(default_factory=list)
    finished_sentences: int = 0
    resume_after: ReplyAudio | None = None
    pending_tools: int = 0
    reading: bool = False

    def continuation(self):
        old = self.resume_after
        while old is not None:
            remaining = old.script[old.finished_sentences:]
            if remaining:
                resumed = ReplyAudio(chat_t=old.chat_t, script=remaining, resume_after=old.resume_after)
                for sentence in remaining:
                    resumed.sentences.put(sentence)
                resumed.sentences.put(None)
                return resumed
            old = old.resume_after
        return None


@dataclasses.dataclass
class InterjectionTurn:
    timestamp: float
    reason: str | None = None
    token: threading.Event | None = None


@dataclasses.dataclass
class UserTurn:
    text: str
    route: str
    trace: dict | None
    marks: list
    timestamp: float
    image_jpeg: str | None = None
    overlapped_playback: list[str] | None = None


def playback_echo(text, spoken):
    words = norm_words(text)
    reference = norm_words(spoken)
    if not words or not reference:
        return False
    # Whisper może zmienić końcówkę lub zgubić pojedyncze słowo z głośnika.
    match = difflib.SequenceMatcher(None, words, reference, autojunk=False)
    return sum(block.size for block in match.get_matching_blocks()) >= 0.8 * len(words)


class Assistant:
    def __init__(self, args):
        self.args = args
        self.store = Transcript(DATA / "transcript.db")
        self.store.on_add = lambda line, caption, to_me: events.bus.emit("chat_line", **self.chat_item(line.t, line.who, caption or line.text, to_me))
        self.store.on_mark = lambda t: events.bus.emit("chat_mark", t=t)
        try:
            privacy = transcript_privacy.settings(**(load_settings().get("transcript_privacy") or {}))
        except (TypeError, ValueError, AttributeError):
            privacy = transcript_privacy.settings()
        self.transcript_privacy = transcript_privacy.TranscriptPrivacy(
            privacy, self.emit_privacy_test, self.emit_privacy_preview,
        )
        self.transcript_erased_at = 0.0
        self.http = httpx.Client(timeout=120)
        config = load_settings()
        hosts, enabled = remote_compute.settings(config, DATA)
        self.whisper_host = config.get("remote_whisper", "")
        self.remote_asr_model = remote_whisper.selected_model(config)
        if hosts and "basal_hosts" not in config:
            save_settings(basal_hosts=hosts, remote_basal=enabled)
        self.gate_pool = remote_compute.GatePool(self.emit_remote)
        self.gate_http = remote_compute.GateClient(self.gate_pool, timeout=20)
        self.gate_background_lock = threading.Lock()
        self.audio_q = queue.Queue()
        self.listening = bool(args.wav or load_settings().get("listening", True))
        self.gate_pool.configure(enabled, self.listening, hosts)
        self.pause_requested = threading.Event()
        self.listening_since = time.time()
        self.whisper = None             # aktywny silnik mowy (asr.Engine — Whisper albo Cohere)
        self.asr_busy = None            # postęp pobierania modelu mowy do UI
        self.asr_job = None
        self.asr_switching = None
        self.asr_pending = None         # Cohere rozgrzewający się obok słuchającego silnika
        self.sound_detector = None
        threading.Thread(target=self.load_sound_detector, daemon=True, name="yamnet").start()
        self.mic_settings = MicSettings(**load_settings().get("mic_processing", {}))
        self.mic_pipeline = None
        self.mute_until = 0.0           # nie słuchamy, gdy asystent mówi (inaczej gada sam ze sobą)
        self.busy = threading.Lock()    # jedna odpowiedź Claude'a naraz
        self.turns = queue.Queue()
        self.order_active = None  # (sesja, anulowanie), chronione przez store.lock
        self.audio_replies = queue.Queue()
        self.generation_lock = threading.Lock()
        self.generating_audio = None
        self.playing_audio = None
        self.tts_lock = threading.Lock()
        self.mic_lock = threading.RLock()
        self.stream = None
        self.device: int | None = args.device
        self.output_pref = load_settings().get("output_device")
        self.reset_segmenter = False
        self.heard_at = time.time()   # koniec ostatniej wypowiedzi — do pomiaru „od końca pytania do głosu”
        self.last_spoke_end = 0.0      # kiedy asystent skończył mówić — okno rozmowy
        self.last_reply = ""
        self.seg_no = 0          # numer bieżącego segmentu mowy (wczesny podgląd ↔ pełny segment)
        self.seg_closed = 0      # ostatni segment, który poszedł już do on_segment
        self.peek_fired = 0      # segment, w którym podgląd już wcisnął klawisz (bez dubla na końcu)
        self.dictation_jobs = queue.Queue()
        self.seg_start_t = 0.0   # kiedy zaczął się bieżący segment mowy
        self.last_press = (0.0, "", "")   # (kiedy, klawisze, „fast” | „brain”) — blokada dubla między ścieżkami
        self.perm_pending: dict[str, dict] = {}   # id → prośba o zgodę (tryb agenta)
        self.perm_lock = threading.Lock()
        self.perm_resolved_at = 0.0
        self.situations = situation.Store(DATA / "situation.json")   # [SYTUACJA] od mózgu — kontekst bramki + szybkie akcje
        # przerywanie: w trakcie mówienia mikrofon zbiera ostatnie ~2,5 s do pierścienia
        self.stop_speaking = threading.Event()
        self.interrupted: str | None = None
        self.echo_until = 0.0
        self.played: list[str] = []
        self.barge_reviews = queue.Queue(maxsize=8)
        threading.Thread(target=self.review_barge_loop, daemon=True, name="barge-review").start()
        self.barge_pause_until = 0.0
        self.barge_active = False
        self.barge_ring: collections.deque = collections.deque(maxlen=int(2.5 * SR / CHUNK))
        self.asr_lock = threading.Lock()   # Whisper: segmenter i nasłuch przerwań nie naraz
        # trwały proces Claude'a: start CLI (3-6 s) płacimy raz, nie przy każdym pytaniu
        self.codex_models: list[str] = []
        self.mcp_status: dict | None = None
        self.operator_task: str | None = None
        self.operating = False
        self.voice_pref: dict = dict(load_settings().get("voice") or {})   # {"style","speed","steps","volume"}
        self.voice_refresh = threading.Event()
        self.audio_refresh = threading.Event()
        # szybkie komendy (fast.py): proste polecenia od razu, bez mózgu — opcja, domyślnie wyłączona
        self.parallel_fast = threading.Lock()
        self.fast_on = bool(load_settings().get("fast_actions", False))
        settings = load_settings()
        level = level_of(settings.get("interjection_level"))
        self.interjections = Interjections(settings.get("interjections") is True, settings.get("media_corrections") is True, level)
        self.interjections.spontaneous = Spontaneous(settings.get("spontaneous") is True, level)
        self.voice_on = bool(load_settings().get("voice_replies", True))   # wył. = odpowiedzi tylko jako napisy
        # Philips Hue (jeśli sparowane: python hue.py pair) — opis domu trafia do promptu mózgu
        self.hue = None
        self.hue_state: dict = {"state": "idle"}
        brain.EXTRA_PROMPTS.append(lambda: self.hue.describe() if self.hue else "")
        try:
            import hue as hue_mod
            self.hue = hue_mod.Hue.from_settings()
            if self.hue:
                self.hue.refresh()
                log("💡", f"Hue: {len(self.hue.lights)} lamp, {len(self.hue.groups)} pokoi/stref")
        except Exception as e:
            log("💡", f"Hue niedostępne: {e}")
            self.hue = None
        # kto mówi: serwer diaryzacji (diar_server.py, osobny venv) + imiona nadawane przez mózg
        self.speakers = speakers.Speakers(DATA / "speakers.json")
        self.speakers_checked = 0.0
        self.last_voice = ""
        self.who_prefix = ""
        self.tagged_keys: set = set()
        self.heard_lines: list[gate.Line] = []
        self.writer = standing.Writer(log)
        self.watchers: list[tuple[dict, re.Pattern | None]] = []
        self.watchers_mtime = None
        self.watchers_lock = threading.Lock()
        Transcript.human_label = staticmethod(self.speakers.label)
        brain.EXTRA_PROMPTS.append(self.speakers_prompt)
        if h := self.speakers.health():
            log("👥", f"Rozpoznawanie mówców: {h.get('model', '?')} na {h.get('device', '?')}, "
                      f"opóźnienie {h.get('latency_ms', '?')} ms, znani: {self.speakers.roster() or 'nikt'}")
        else:
            log("👥", "Rozpoznawanie mówców wyłączone (diar_server.py nie działa) — wszyscy to „człowiek”")
        self.session = self._new_session(args.brain, args.model, args.effort, args.thinking)
        self.session.warm()
        threading.Thread(target=self._fetch_codex_models, daemon=True, name="codex-models").start()
        events.bus.emit("status", msg="ładuję Silero VAD")
        from silero_vad import VADIterator, load_silero_vad
        self.vad = VADIterator(load_silero_vad(onnx=True), threshold=0.5, sampling_rate=SR,
                               min_silence_duration_ms=args.silence_ms, speech_pad_ms=200)
        # Osobny stan, żeby weryfikacja zapisanego segmentu nie resetowała VAD mikrofonu.
        self.segment_vad = load_silero_vad(onnx=True)
        self.gate_at = 0.0
        if self.listening:
            self.whisper = self.load_speech_model()
            self.emit_remote()
            events.bus.emit("status", msg="rozgrzewam basala")
            try:
                gate.judge([], gate.Line(t=time.time(), text="test"), client=self.gate_http)
                self.gate_at = time.time()
            except httpx.HTTPError as e:
                log("⚠️", f"Bramka przy starcie: {e}")
        threading.Thread(target=self.keep_warm, daemon=True, name="keep-warm").start()
        if not args.wav:
            import conversation_memory

            def idle():
                state = events.bus.state
                return (state["ready"] and not self.busy.locked()
                        and not any(state[k] for k in ("vad", "thinking", "speaking")))

            def watch_mcp():
                while True:
                    time.sleep(2)
                    try:
                        session = self.session
                        brain.refresh_mcp(session, lambda: session is self.session and idle())
                    except Exception as e:
                        log("⚠️", f"odświeżanie MCP: {type(e).__name__}")

            threading.Thread(target=watch_mcp, daemon=True, name="mcp-watch").start()
            threading.Thread(target=self.spontaneous_loop, daemon=True, name="spontaneous").start()
            threading.Thread(target=conversation_memory.maintain, daemon=True, name="conversation-memory",
                             args=(self.store, idle, lambda msg: log("⚠️", msg))).start()
        events.bus.emit("fast_config", enabled=self.fast_on)
        self.emit_interjections()
        events.bus.emit("overlay_config", enabled=bool(load_settings().get("takeover_overlay", True)))
        events.bus.emit("chat_mic", armed=False)
        self.emit_listening()
        self.emit_transcript_privacy()
        events.bus.emit("voice_replies_config", enabled=self.voice_on)
        events.bus.emit("profile", **brain.load_profile())
        self.emit_brain_perms()
        self.emit_situation()
        self.emit_speakers()
        threading.Thread(target=self.dictation_loop, daemon=True, name="chat-dictation").start()
        threading.Thread(target=self.response_loop, daemon=True, name="response-queue").start()
        threading.Thread(target=self.playback_loop, daemon=True, name="reply-playback").start()
        events.bus.emit("ready")
        log("🟢", f"Gotowy. Bramka: basal, próg {gate.THRESHOLD}. Mózg: {self.brain_label()} (trwała sesja, strumień)")

    # --- audio -> segmenty mowy
    @property
    def can_listen(self):
        return self.listening and not self.pause_requested.is_set()

    def speech_engine(self, name, clean=False):
        if asr.resolve(name)["id"] == remote_whisper.MODEL and not self.args.wav:
            engine = remote_whisper.RoutedWhisper(self.args.whisper_device, lambda s: log("👂", s), self.emit_remote)
            host = self.selected_whisper_host()
            engine.select(host, self.remote_asr_model)
            try:
                engine.prepare()
            except Exception:
                engine.close()
                raise
            return engine
        return asr.load(name, self.args.whisper_device, log=lambda s: log("🧠", s), clean=clean)

    def selected_whisper_host(self):
        return next((h for h in self.gate_pool.status()["hosts"] if h["host"] == self.whisper_host), None)

    def load_speech_model(self):
        """Silnik na start (i po włączeniu nasłuchu). Cohere bez czekania na kompilację: jeśli karta
        zmieści dwie kopie, słucha tymczasowy serwer bez kompilacji, a skompilowany rozgrzewa się obok
        i przejmuje dopiero gotowy (żadne zdanie nie trafia w kompilację)."""
        m = asr.resolve(self.args.whisper)
        clean = bool(load_settings().get("asr_clean", False))
        events.bus.emit("status", msg=f"ładuję {m['name']}")
        if m["engine"] != "cohere" or self.args.wav:
            return self.speech_engine(self.args.whisper, clean)
        how, short = asr.switch_plan(m)
        if how == "blocked":
            fb = next((x for x in asr.status() if x["engine"] == "faster-whisper" and x["installed"]), None)
            msg = f"Za mało wolnej pamięci karty na {m['name']} (brakuje ~{short} GB)"
            if fb is not None:
                log("⚠️", f"{msg} — słucham przez {fb['name']}")
                events.bus.emit("error", msg=f"{msg} — słucham przez {fb['name']}. Wybierz mniejszy model w Preferencjach → Słuch.")
                return load_whisper(fb["id"], self.args.whisper_device, clean=clean)
            log("⚠️", f"{msg} — próbuję mimo to, będzie wolno")
        if how == "parallel":
            try:
                temp = asr.load(m["id"], self.args.whisper_device, log=lambda s: log("🧠", s), clean=clean, compile_=False)
            except Exception as e:
                raise SystemExit(f"Model mowy nie wstał: {e}")
            self.asr_switching = m["id"]
            threading.Thread(target=self._bring_up, args=(m,), daemon=True, name="asr-bring-up").start()
            return temp
        eng = load_whisper(m["id"], self.args.whisper_device, clean=clean)
        threading.Thread(target=lambda: (time.sleep(1), self.watch_warmup()), daemon=True).start()
        return eng

    def _bring_up(self, m: dict) -> bool:
        """Skompilowany silnik rozgrzewa się obok słuchającego i podmienia go dopiero gotowy."""
        try:
            new = asr.load(m["id"], self.args.whisper_device, log=lambda s: log("🧠", s),
                           clean=bool(load_settings().get("asr_clean", False)))
        except Exception as e:
            log("⚠️", f"{m['name']} (skompilowany) nie wstał: {e} — zostaje obecny silnik")
            events.bus.emit("error", msg=f"{m['name']} nie wstał: {e}")
            self.asr_switching = None
            self.emit_asr()
            return False
        self.asr_pending = new
        t0 = time.time()
        try:
            while new.warmup() is not None and time.time() - t0 < 900:
                if not self.listening:
                    new.close()
                    return False
                self.emit_asr()
                time.sleep(2)
            with self.asr_lock:
                old, self.whisper = self.whisper, new
            if old is not None:
                old.close()
            log("👂", f"{m['name']} rozgrzany ({time.time() - t0:.0f} s) — przejmuje słuchanie")
            return True
        finally:
            self.asr_pending = None
            self.asr_switching = None
            self.emit_asr()

    # --- modele mowy (asr_models.json): pobieranie, usuwanie, przełączanie bez restartu
    def emit_asr(self):
        try:
            models = asr.status(asr.resolve(self.args.whisper)["id"])
        except Exception as e:
            models = []
            log("⚠️", f"Lista modeli mowy: {e}")
        eng = getattr(self, "asr_pending", None) or getattr(self, "whisper", None)
        try:
            w = eng.warmup() if eng is not None else None
        except Exception:
            w = None
        events.bus.emit("asr_models", models=models, active=asr.resolve(self.args.whisper)["id"], busy=self.asr_busy,
                        switching=self.asr_switching, clean=bool(load_settings().get("asr_clean", False)),
                        warming=list(w) if w else None)

    def watch_warmup(self):
        """Cohere rozgrzewa kubełki w tle (do kilku minut przy pustym cache) — pokazujemy postęp w UI."""
        if getattr(self, "_warm_watch", False):
            return
        self._warm_watch = True

        def run():
            try:
                while (eng := self.whisper) is not None and eng.warmup() is not None:
                    self.emit_asr()
                    time.sleep(3)
                self.emit_asr()
            except Exception:
                pass
            finally:
                self._warm_watch = False
        threading.Thread(target=run, daemon=True, name="asr-warmup").start()

    def asr_install(self, model_id: str):
        if self.asr_job is not None:
            events.bus.emit("error", msg="Już coś pobieram — poczekaj albo anuluj")
            return
        try:
            asr.find(model_id)
        except KeyError as e:
            events.bus.emit("error", msg=str(e))
            return
        self.asr_busy = {"id": model_id, "stage": "start", "frac": 0.0, "done_gb": 0.0, "total_gb": 0.0}
        self.emit_asr()
        log("⬇️", f"Pobieram model mowy {model_id}")
        p = subprocess.Popen([sys.executable, str(Path(__file__).parent / "asr.py"), "install", model_id, "--json"],
                             stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                             creationflags=asr.NO_WINDOW, text=True, encoding="utf-8", errors="replace")
        self.asr_job = p
        err = None
        last = 0.0
        for line in p.stdout:
            try:
                j = json.loads(line)
            except ValueError:
                continue
            if j.get("event") == "progress":
                self.asr_busy = {k: j.get(k) for k in ("id", "stage", "frac", "done_gb", "total_gb")}
                if time.time() - last > 0.5:
                    last = time.time()
                    events.bus.emit("asr_progress", **self.asr_busy)
            elif j.get("event") == "error":
                err = j.get("msg")
        code = p.wait()
        cancelled = self.asr_job is None
        self.asr_job = None
        self.asr_busy = None
        if cancelled:
            log("⏹️", f"Pobieranie {model_id} anulowane")
        elif code or err:
            log("⚠️", f"Pobieranie {model_id} nie wyszło: {err or code}")
            events.bus.emit("error", msg=f"Pobieranie modelu mowy: {err or code}")
        else:
            log("✅", f"Model mowy {model_id} zainstalowany")
        self.emit_asr()

    def asr_cancel(self):
        p, self.asr_job = self.asr_job, None
        if p is not None and p.poll() is None:
            # całe drzewo — uv i hf odpalają własne podprocesy
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(p.pid)], capture_output=True, creationflags=asr.NO_WINDOW)

    def asr_remove(self, model_id: str):
        if model_id == asr.resolve(self.args.whisper)["id"]:
            events.bus.emit("error", msg="Nie usunę modelu, którego teraz używam — najpierw przełącz na inny")
            return
        asr.remove(model_id, log=lambda m: log("🗑️", m))
        self.emit_asr()

    def asr_use(self, model_id: str):
        """Nowy model wstaje obok starego; stary słucha do chwili podmiany."""
        try:
            m = asr.find(model_id)
        except KeyError as e:
            events.bus.emit("error", msg=str(e))
            return
        if not asr.status() or not next(x for x in asr.status() if x["id"] == model_id)["installed"]:
            events.bus.emit("error", msg=f"{m['name']} nie jest pobrany")
            return
        cur = getattr(self.whisper, "id", "") if self.whisper is not None else ""
        try:
            active = asr.find(cur) if cur else None
        except KeyError:
            active = None
        how, short = asr.switch_plan(m, active)
        if how == "blocked":
            events.bus.emit("error", msg=f"Za mało wolnej pamięci karty na {m['name']} (brakuje ~{short} GB). Wybierz mniejszy model.")
            return
        prev = self.args.whisper
        self.asr_switching = model_id
        self.emit_asr()
        clean = bool(load_settings().get("asr_clean", False))
        try:
            if getattr(self, "listening", True) and not self.args.wav:
                if how == "parallel" and m["engine"] == "cohere":
                    # obecny silnik słucha, aż nowy skończy rozgrzewkę
                    if not self._bring_up(m):
                        raise RuntimeError("nie wstał")
                elif how == "parallel":
                    new = self.speech_engine(model_id, clean)
                    with self.asr_lock:
                        old, self.whisper = self.whisper, new
                    if old is not None:
                        old.close()
                else:
                    # dwa się nie zmieszczą: zdania czekają w kolejce, aż nowy wstanie, potem rozgrzewa się w ciszy
                    log("👂", f"{m['name']}: karta nie zmieści dwóch modeli naraz — przełączam bez nakładki")
                    with self.asr_lock:
                        old, self.whisper = self.whisper, None
                        if old is not None:
                            old.close()
                        try:
                            self.whisper = self.speech_engine(model_id, clean)
                        except Exception:
                            self.whisper = self.speech_engine(prev, clean)
                            raise
                    self.watch_warmup()
            self.args.whisper = model_id
            self.emit_remote()
            save_settings(asr_model=model_id)
            log("👂", f"Słucham teraz przez {m['name']}")
        except Exception as e:
            self.args.whisper = prev
            log("⚠️", f"Przełączenie na {m['name']} nie wyszło: {e}")
            events.bus.emit("error", msg=f"{m['name']} nie wstał: {e}")
        finally:
            self.asr_switching = None
            self.emit_asr()

    def asr_set_clean(self, on: bool):
        save_settings(asr_clean=on)
        if isinstance(self.whisper, asr.CohereEngine):
            self.whisper.clean = on
        self.emit_asr()

    def load_sound_detector(self):
        try:
            self.sound_detector = SoundDetector()
        except Exception as e:
            log("⚠️", f"Detektor odgłosów niedostępny: {e}")

    def dictation_loop(self):
        while True:
            started, audio = self.dictation_jobs.get()
            try:
                with self.asr_lock:
                    if not self.can_listen or started != self.listening_since:
                        continue
                    if isinstance(audio, bool):
                        events.bus.emit("chat_mic", armed=audio)
                    else:
                        test = self.transcript_privacy.test
                        text = transcribe(self.whisper, audio)
                        if text and self.can_listen:
                            if not self.consume_privacy_phrase(text, test):
                                events.bus.emit("chat_dictation", text=text)
            except Exception as exc:
                events.bus.emit("error", msg=f"Dyktowanie: {exc}")
            finally:
                self.dictation_jobs.task_done()

    def segmenter(self):
        preroll: list[np.ndarray] = []
        cur: list[np.ndarray] | None = None
        lvl: list[np.ndarray] = []
        overlap = []  # listy zdań odtwarzanych w trakcie bieżącego segmentu
        peek_from, peeked = 0, False   # wczesny podgląd: od którego kawałka końcówka, czy ta pauza już sprawdzona
        peek_samples = PEEK_SILENCE_MS * SR / 1000
        privacy_preview_at = 0
        prefix = None
        pause_cut = 0
        listen_pre = collections.deque(maxlen=PREROLL_CHUNKS)
        listen_cur = []
        samples = 0
        pending = []

        def flush_before(cutoff):
            for item in pending[:]:
                if item.sample < cutoff:
                    self.record_sound(item.event, item.wall_start)
                    pending.remove(item)

        dictation_owner = None
        def flush_dictation():
            if cur:
                self.dictation_jobs.put((self.listening_since, np.concatenate(cur)))
                cur.clear()

        for chunk, listen, reference, muted in microphone_blocks(self):
            if isinstance(chunk, ListeningSwitch):
                if not chunk.enabled:
                    dictation_owner = None
                    cur, preroll, lvl, overlap = None, [], [], []
                    prefix = None
                    listen_cur.clear()
                    listen_pre.clear()
                    pending.clear()
                    self.seg_closed = self.seg_no
                    self.vad.reset_states()
                    if self.sound_detector:
                        self.sound_detector.reset()
                self.apply_listening(chunk.enabled)
                continue
            if not self.can_listen:
                continue
            if isinstance(chunk, DictationSwitch):
                if chunk.armed and dictation_owner is None:
                    self.interjections.cancel()
                    dictation_owner = chunk.owner
                elif not chunk.armed and chunk.owner == dictation_owner:
                    flush_dictation()
                    dictation_owner = None
                else:
                    continue
                self.dictation_jobs.put((self.listening_since, chunk.armed))
                if cur is not None:
                    events.bus.emit("vad", active=False)
                cur, preroll, overlap = None, [], []
                listen_cur.clear()
                listen_pre.clear()
                self.vad.reset_states()
                continue
            if (self.reset_segmenter or muted) and dictation_owner is not None:
                flush_dictation()
            if self.reset_segmenter:   # zmieniono mikrofon
                overlap.clear()
                flush_before(float("inf"))
                if self.sound_detector:
                    if tail := self.sound_detector.finish_burp():
                        self.record_sound(tail)
                    self.sound_detector.reset()
                self.reset_segmenter = False
                if cur is not None:
                    events.bus.emit("vad", active=False)
                cur, preroll, lvl = None, [], []
                listen_pre.clear()
                listen_cur.clear()
                self.vad.reset_states()
            samples += len(chunk)
            lvl.append(chunk)
            if len(lvl) >= 2:  # ~64 ms => ~15 Hz dla UI
                a = np.concatenate(lvl)
                lvl = []
                events.bus.emit("level", rms=round(float(np.sqrt(np.mean(a * a))), 5),
                                peak=round(float(np.max(np.abs(a))), 4), muted=muted)
            if dictation_owner is not None and not muted:
                ev = self.vad(chunk)
                if cur is None:
                    preroll = (preroll + [chunk])[-PREROLL_CHUNKS:]
                    if ev and "start" in ev:
                        cur, preroll = preroll, []
                        events.bus.emit("vad", active=True)
                else:
                    cur.append(chunk)
                    if ev and "end" in ev:
                        flush_dictation()
                        cur = None
                        events.bus.emit("vad", active=False)
                    elif len(cur) >= 64:  # ~2 s: split at the quietest boundary in the last half-second
                        cut = min(range(48, 64), key=lambda i: np.mean(cur[i] ** 2))
                        self.dictation_jobs.put((self.listening_since, np.concatenate(cur[:cut])))
                        del cur[:cut]
                continue
            if self.sound_detector:
                try:
                    sounds = self.sound_detector.feed(chunk)
                except Exception as e:
                    self.sound_detector = None
                    log("⚠️", f"Detektor odgłosów wyłączony: {e}")
                else:
                    for sound in sounds:
                        # YAMNet ocenia poprzednie 15 600 próbek. Bez pomiaru granic
                        # środkiem tego okna przybliżamy położenie krótkiego odgłosu.
                        ago = sound.start_ago_s - sound.duration_s / 2 if sound.duration_s else 7800 / SR
                        pending.append(TimedSound(sound, samples - round(ago * SR), time.time() - sound.start_ago_s))
            if muted:
                overlap.clear()
                flush_before(float("inf"))
                if cur is not None:
                    events.bus.emit("vad", active=False)
                cur, preroll = None, []
                listen_pre.clear()
                listen_cur.clear()
                self.vad.reset_states()
                continue
            if reference and self.barge_active and self.played is reference[0]:
                self.barge_ring.append((chunk, listen))
            ev = self.vad(chunk)
            if cur is None:
                if listen is not None:
                    listen_pre.append(listen)
                preroll = (preroll + [chunk])[-PREROLL_CHUNKS:]
                if pending:
                    flush_before(samples - sum(map(len, preroll)))
                if ev and "start" in ev:
                    cur = preroll[:]
                    listen_cur = list(listen_pre)
                    self.seg_no += 1
                    self.interjections.begin_segment()
                    media_peek_at = samples + 4 * SR
                    prefix = SpeechPrefix(self.whisper) if isinstance(self.whisper, (asr.WhisperEngine, remote_whisper.RoutedWhisper)) else None
                    pause_cut = 0
                    self.seg_start_t = time.time()
                    privacy_preview_at = samples + SR
                    peek_from, peeked = 0, False
                    events.bus.emit("vad", active=True)
            else:
                cur.append(chunk)
                if listen is not None:
                    listen_cur.append(listen)
                v = self.vad
                test = self.transcript_privacy.test
                if (samples >= media_peek_at and self.interjections.can_overlap() and not overlap
                        and not self.barge_active and not getattr(self, "peeking", False)
                        and test is None and not (ev and "end" in ev)):
                    media_peek_at = samples + 4 * SR
                    self.peek_media(np.concatenate(cur[-(8 * SR // CHUNK):]), self.seg_no)
                if (test is not None and samples >= privacy_preview_at and not overlap
                        and not getattr(self, "peeking", False) and not (ev and "end" in ev)):
                    privacy_preview_at = samples + int(1.5 * SR)
                    recent = cur[-(8 * SR // CHUNK):]
                    self.peeking = True
                    threading.Thread(target=self.peek_privacy_test, args=(np.concatenate(recent), self.seg_no, test),
                                     daemon=True, name="privacy-preview").start()
                if v.triggered and v.temp_end:   # cisza w środku wypowiedzi (jeszcze nie jej koniec)
                    if not overlap and not self.barge_active and not peeked and v.current_sample - v.temp_end >= peek_samples and not (ev and "end" in ev):
                        peeked = True
                        pause_cut = len(cur)
                        self.maybe_peek(cur, peek_from)
                        peek_from = len(cur)
                else:
                    # Dopiero wznowienie mowy potwierdza, że cisza była wewnętrzną pauzą.
                    if (pause_cut and prefix and not overlap and test is None and not self.barge_active
                            and v.triggered and not (ev and "end" in ev)):
                        self.prefetch_speech(prefix, cur, pause_cut, self.seg_no, bool(pending))
                    pause_cut = 0
                    peeked = False
                # Whisper obsługuje długie wejście w oknach. Granica okna ASR
                # nie kończy tury człowieka.
                if ev and "end" in ev:
                    events.bus.emit("vad", active=False)
                    self.seg_closed = self.seg_no
                    speech = np.concatenate(cur)
                    start = samples - len(speech)
                    flush_before(start)
                    sounds = [((item.sample - start) / SR, item) for item in pending]
                    pending.clear()
                    listening = np.concatenate(listen_cur) if len(listen_cur) == len(cur) else None
                    try:
                        if overlap:
                            self.on_segment(speech, listening, sounds, playback=overlap)
                        else:
                            self.on_segment(speech, listening, sounds, prefix=prefix)
                    finally:
                        if not self.interjections.quiet.is_set():
                            self.interjections.finish_segment(True)
                    prefix = None
                    overlap = []
                    listen_cur.clear()
                    listen_pre.clear()
                    cur, preroll = None, []
            if cur is not None and reference:
                if not overlap or reference[0] is not overlap[-1][0] or reference[1] != overlap[-1][1]:
                    overlap.append(reference)
        flush_before(float("inf"))
        if self.sound_detector and (tail := self.sound_detector.finish_burp()):
            self.record_sound(tail)

    def record_sound(self, sound, started=None, inline=False):
        if started is None:
            started = time.time() - sound.start_ago_s
        if not inline:
            self.store.add(f"[{sound.caption}]", who=Transcript.SOUND, t=started)
        events.bus.emit("sound_detected", label=sound.label, caption=sound.caption,
                        score=round(sound.score, 3), duration_s=sound.duration_s, inline=inline)
        if sound.duration_s is None:
            return
        try:
            for watcher, _ in self.refresh_watchers():
                if watcher["pattern"] == standing.BURP_PATTERN:
                    values = {"czas": datetime.fromtimestamp(started).strftime("%Y-%m-%d %H:%M:%S"),
                              "dlugosc": sound.duration_s}
                    cols = watcher["columns"]
                    rows = [[values[c] for c in cols]]
                    self.writer.put(watcher["file"], [standing.BURP_COLUMNS[c] for c in cols], rows)
                    events.bus.emit("watch_hit", name=watcher["name"], file=watcher["file"], rows=rows)
        except Exception as e:
            log("💥", f"Strażnik beknięć: {e}")

    # --- wczesny podgląd szybkich akcji
    def prefetch_speech(self, prefix, cur, cut, seg, words):
        if prefix.running or cut * CHUNK - prefix.offset < 18 * SR or getattr(self, "peeking", False):
            return
        audio = np.concatenate(cur[prefix.offset // CHUNK:cut])
        prefix.running = True

        def run():
            try:
                with self.asr_lock:
                    if (self.can_listen and self.whisper is prefix.model and self.seg_closed < seg
                            and self.seg_no == seg and self.transcript_privacy.test is None):
                        prefix.append(audio, words)
            except Exception as exc:
                # Nie przesuwaj granicy. Końcowe rozpoznanie ponowi brakujący fragment.
                log("⚠️", f"Wstępne rozpoznanie mowy: {type(exc).__name__}")
            finally:
                prefix.running = False

        threading.Thread(target=run, daemon=True, name="speech-prefix").start()

    def peek_media(self, audio, seg):
        policy = self.interjections
        token = policy.pending
        policy.recheck_media()

        def current():
            return (self.interjections is policy and policy.pending is token and policy.can_overlap()
                    and self.can_listen and self.seg_no == seg and self.seg_closed < seg
                    and self.transcript_privacy.test is None and not self.barge_active)

        def run():
            try:
                with self.asr_lock:
                    if not current():
                        return
                    parts = self.whisper.segments(audio, language="pl", context=None, word_times=False)
                    text = " ".join(p.text.strip() for p in parts
                                    if p.no_speech_prob < 0.8 and p.avg_logprob >= UNSURE_LP)
                if not current() or not text:
                    return
                if self.transcript_privacy.matches(text) or addressed_by_name(text):
                    policy.cancel()
                    return
                if policy.check_background(text) and policy.background(self.gate_http, text) and current():
                    policy.confirm_media(token)
                    log("📺", "W tle słychać media — można mówić")
            except Exception as exc:
                log("📺", f"Pominięto ocenę tła ({type(exc).__name__})")
            finally:
                self.peeking = False

        self.peeking = True
        threading.Thread(target=run, daemon=True, name="media-preview").start()

    def maybe_peek(self, cur: list, start: int):
        """Krótka pauza w środku wypowiedzi: jeśli trwa sytuacja z akcjami, sprawdź w tle samą końcówkę."""
        sit = self.situations.get()
        if self.transcript_privacy.test is not None or not sit or not sit.actions or start >= len(cur) or getattr(self, "peeking", False):
            return   # poprzedni podgląd jeszcze mieli — przy ciągłej gadce do sali nie robimy Whisperowi korka
        tail = np.concatenate(cur[start:])[-int(PEEK_MAX_S * SR):]
        self.peeking = True
        threading.Thread(target=self.peek, args=(tail, self.seg_no, start == 0, time.time()),
                         daemon=True, name="peek").start()

    def peek(self, audio: np.ndarray, seg: int, whole: bool, t_pause: float):
        """Whisper na końcówce i dopasowanie fraz. Jednowyrazowe („dalej”) tylko, gdy to cała dotychczasowa
        wypowiedź — w środku gadki do sali („idziemy… dalej… z tematem”) czeka na jej pełny koniec."""
        try:
            self._peek(audio, seg, whole, t_pause)
        finally:
            self.peeking = False

    def peek_privacy_test(self, audio: np.ndarray, seg: int, test):
        try:
            with self.asr_lock:
                if not self.can_listen or self.seg_closed >= seg or self.transcript_privacy.test is not test:
                    return
                text = transcribe(self.whisper, audio)
                # Wynik wstępny ma dotrzeć przed końcowym także wtedy, gdy właśnie skończyła się mowa.
                if text and self.can_listen:
                    self.transcript_privacy.preview(text, test)
        except Exception as exc:
            events.bus.emit("error", msg=f"Podgląd próby hasła: {type(exc).__name__}")
        finally:
            self.peeking = False

    def _peek(self, audio: np.ndarray, seg: int, whole: bool, t_pause: float):
        t0 = time.perf_counter()
        with self.asr_lock:   # pełny segment czeka na ten sam zamek, więc zawsze widzi, czy podgląd już wcisnął
            if self.transcript_privacy.test is not None or not self.can_listen or self.seg_closed >= seg:
                return   # wypowiedź się już skończyła — zajmie się nią zwykła ścieżka
            text = transcribe(self.whisper, audio, None)
            sit = self.situations.get()
            if self.transcript_privacy.test is not None or self.transcript_privacy.matches(text) or not self.can_listen or not text or not sit:
                return
            act = sit.match(text, gate.ASSISTANT_NAME)
            if not act:
                return
            core = [w for w in fast.norm_words(re.split(r"[.,!;:…]+", text.strip().rstrip(".,!;:… "))[-1])
                    if w not in situation.FILLERS and not (len(w) >= 4 and fast._like(w, fast.norm_words(gate.ASSISTANT_NAME)[:1], 0.6))]
            if len(core) < 2 and not whole:
                log("  ", f"👀 podgląd: „{text}” → {act.keys}, ale jedno słowo w środku wypowiedzi — czekam na jej koniec")
                return
            if self.dup_of_brain(act.keys):
                self.peek_fired = seg
                return
            try:
                self.do_action(act.keys)
            except Exception as e:  # noqa: BLE001
                log("💥", f"podgląd {act.keys}: {e}")
                return
            self.last_press = (time.time(), act.keys, "fast")
            self.peek_fired = seg
        ms = (time.time() - t_pause) * 1000 + PEEK_SILENCE_MS
        log("🎬", f"podgląd: „{text}” → {act.keys}  [{ms:.0f} ms od końca polecenia, whisper {(time.perf_counter() - t0) * 1000:.0f} ms]")
        events.bus.emit("fast", what=f"{act.phrases[0]} → {act.keys}", say="", kind="situation")
        self.store.add(f"(wcisnąłem {act.keys})", who="asystent")

    # --- segment -> tekst -> bramka -> (może) Claude
    def in_conversation(self) -> float | None:
        """Ile sekund minęło od odpowiedzi asystenta, jeśli jesteśmy w oknie rozmowy (inaczej None)."""
        ago = time.time() - self.last_spoke_end
        return ago if ago < FOLLOWUP_S else None

    def save_segment(self, audio: np.ndarray, listen=None) -> str:
        """Ostatnie 100 wypowiedzi jako WAV — żeby dało się odsłuchać, co naprawdę padło."""
        d = DATA / "segments"
        d.mkdir(exist_ok=True)
        path = d / f"{time.strftime('%Y%m%d-%H%M%S')}-{int(time.time() * 1000) % 1000:03d}.wav"
        with wave.open(str(path), "wb") as w:
            w.setnchannels(1)
            w.setsampwidth(2)
            w.setframerate(SR)
            w.writeframes((np.clip(audio, -1, 1) * 32767).astype(np.int16).tobytes())
        if listen is not None:
            archive = d / "odsluch"
            archive.mkdir(exist_ok=True)
            with wave.open(str(archive / path.name), "wb") as w:
                w.setparams((1, 2, 48000, 0, "NONE", ""))
                w.writeframes((np.clip(listen, -1, 1) * 32767).astype("<i2").tobytes())
        for old in sorted(d.glob("*.wav"))[:-100]:
            (d / "odsluch" / old.name).unlink(missing_ok=True)
            old.unlink(missing_ok=True)
        return path.name

    def on_segment(self, audio: np.ndarray, listen=None, sounds=(), playback=None, prefix=None):
        if not self.can_listen:
            return
        self.heard_at = time.time()
        captured_test = self.transcript_privacy.test
        protected = self.transcript_privacy.active
        dur = len(audio) / SR
        if dur < 0.4 and not protected:
            if not self.args.wav:
                self.interjections.finish_segment(False)
            for _, item in sounds:
                self.record_sound(item.event, item.wall_start)
            events.bus.emit("segment_dropped", dur_s=round(dur, 2), why="za krótki (<0,4 s)")
            return
        conv = 0.0 if playback else self.in_conversation()
        try:
            wav_name = None if protected else self.save_segment(audio, listen)
        except OSError:
            wav_name = None
        segment = {"dur_s": round(dur, 2), "wav": wav_name, "conversation_s": round(conv, 1) if conv is not None else None}
        if not protected:
            events.bus.emit("segment", **segment)
        t0 = time.perf_counter()
        # kontekst tylko dla dłuższych wypowiedzi: na krótkich/cichych Whisper z podpowiedzią zmyśla
        # („Wszystkie prawa zastrzeżone.” zamiast „tam.”), na dłuższych pomaga („Uyglar” -> „Wigner”)
        context = (f"{gate.ASSISTANT_NAME}: {self.last_reply}"
                   if conv is not None and self.last_reply and dur >= 1.5 else None)
        diar: dict = {}
        dthread = None
        if captured_test is None and self.speakers_on():   # leci równolegle z Whisperem — zwykle kończy szybciej
            dthread = threading.Thread(target=lambda: diar.update(turns=self.speakers.diarize(audio)),
                                       daemon=True, name="diar")
            dthread.start()
        waiting = time.perf_counter()
        with self.asr_lock:
            if not self.can_listen:
                return
            locked = time.perf_counter()
            if captured_test is not None or not prefix or prefix.model is not self.whisper:
                prefix = None
            text = transcribe(self.whisper, audio, context, word_times=bool(sounds), prefix=prefix)
            recognized = text
            parts = transcribe.last_parts
            lp = transcribe.last_lp
            if gate.norm_words(text) == ["dziekuje"] and not has_sustained_speech(self.segment_vad, audio):
                if not protected:
                    events.bus.emit("asr_dropped", raw=text, why="samo „dziękuję” bez ciągłej mowy")
                text = ""
            marks = align_sounds(text, transcribe.last_words, sounds) if sounds and text else []
        asr_ms = (time.perf_counter() - t0) * 1000
        if not self.can_listen:
            return
        reference = " ".join(played[count - 1] for played, count in playback or [] if count)
        if playback and playback_echo(text, reference):
            if not protected:
                events.bus.emit("asr", text="", dur_s=round(dur, 2), ms=round(asr_ms, 1))
            return
        check_background = (not self.args.wav and not captured_test and not playback
                            and self.interjections.check_background(text))
        if not self.args.wav and not check_background:
            self.interjections.finish_segment(bool(text or captured_test))
        if self.consume_privacy_phrase(recognized, captured_test):
            events.bus.emit("asr", text="", dur_s=round(dur, 2), ms=round(asr_ms, 1))
            return
        diar_wait = time.perf_counter()
        if dthread is not None and text:
            dthread.join(timeout=3.0)
        events.bus.emit("asr_timing", dur_s=round(dur, 2), prefetched_s=round(prefix.offset / SR, 2) if prefix else 0,
                        lock_ms=round((locked - waiting) * 1000), asr_ms=round(asr_ms),
                        diar_wait_ms=round((time.perf_counter() - diar_wait) * 1000))
        if not self.can_listen:
            return
        if protected:
            events.bus.emit("segment", **segment)
        self.who_prefix = ""
        overlap = playback[-1][0] if playback else None
        if overlap is not None and not self.perm_pending and stop_command(text):
            events.bus.emit("asr", text=text, dur_s=round(dur, 2), ms=round(asr_ms, 1))
            self.interrupt(f"usłyszałem „{text}”", expected_played=playback[-1][0])
            return
        with self.perm_lock:
            pending_count = len(self.perm_pending)
            pending_id = next(iter(self.perm_pending), None)
        decision = perms.voice_decision(text) if text and pending_id else None
        turns = diar.get("turns")
        voice = self.single_voice(turns)
        known = bool(voice and (self.speakers.name_of(voice) or self.is_boss(voice)))
        if voice != getattr(self, "last_voice", ""):
            self.last_voice = voice
            self.emit_brain_perms()
        if decision and pending_count > 1:
            events.bus.emit("status", msg="Kilka próśb o zgodę. Wybierz właściwą w oknie.")
            return
        for _, item in sounds:
            self.record_sound(item.event, item.wall_start, inline=bool(marks) and not decision)
        if decision:
            marks = []
        events.bus.emit("asr", text=text, caption=marked_text(text, marks) if marks else None,
                        dur_s=round(dur, 2), ms=round(asr_ms, 1))
        if not text:
            return
        self.trace = {"text": text, "heard": self.heard_at, "vad_s": self.args.silence_ms / 1000,
                      "asr_s": asr_ms / 1000, "gate_s": 0.0, "gate_at": time.time(), "route": "po imieniu"}
        history = self.store.since(gate.CONTEXT_SECONDS, speech_only=True)
        if decision:
            log("🎤", self.who_prefix + text)
            if decision != "deny" and not self.is_boss(voice):
                events.bus.emit("status", msg="Nie rozpoznałem głosu szefa. Potwierdź w oknie.")
                return
            self.perm_resolve(pending_id, decision, via="głosem")
            return
        self.trace["voice_id"] = voice
        line = self.add_heard(text, turns, parts, marks)
        if not self.args.wav:
            self.interjections.spontaneous.heard(line.t)
        self.watch_heard(self.heard_lines)
        self.maybe_tag_speakers()
        sit = self.situations.get()
        # Sytuacja z szybkimi akcjami (np. prezentacja): całe zdanie to przygotowana fraza („dalej”) =>
        # klawisze od razu, bez bramki, bez mózgu i bez mówienia. Działa niezależnie od przełącznika
        # szybkich komend — te akcje mózg ustawił sam, na wyraźną sytuację, i same wygasają.
        if sit and (act := sit.match(text, gate.ASSISTANT_NAME)):
            if self.peek_fired == self.seg_closed:
                log("🎤", self.who_prefix + text)
                log("  ", f"🎬 {act.keys} już wciśnięte podglądem — bez dubla")
                return
            self.run_situation_action(text, act, dur, asr_ms)
            return
        # Skrót: „Wigner, …” (też przekręcone przez Whispera) => bez bramki, od razu do mózgu.
        # Bramka na zapchanym GPU potrafi liczyć 4-11 s; jeśli to jednak nie do nas, mózg odpowie [CISZA].
        # Tryb rozmowy: tuż po odpowiedzi asystenta zdanie bez imienia to najpewniej ciąg dalszy
        # („a teraz zapal”) — też bez bramki; mózg widzi kontekst i w razie czego powie [CISZA].
        named = addressed_by_name(text)
        if named:
            reason = f"po imieniu („{named}”)"
            log("🎤", self.who_prefix + text)
            log("  ", f"🟩 {reason} — bez bramki  [audio {dur:.1f}s, whisper {asr_ms:.0f} ms]")
            events.bus.emit("gate", text=text, p=1.0, directed=True, threshold=gate.THRESHOLD,
                            signals={"po_imieniu": 1.0}, ms=0.0)
            self.route = f"{reason} — na pewno do Ciebie"
            self.trace["route"] = reason
            self.mark_heard()
            missed = [(line.t - t, txt) for t, txt in getattr(self, "missed", []) if line.t - t <= RECALL_S]
            if named and name_only(text, named):
                # „zgaś światło” → (bramka: nie do mnie) → „Wigner?” = to było do ciebie, zrób to
                self.route = (f"samo wołanie po imieniu („{text}”) — człowiek woła Cię, bo pewnie przed chwilą "
                              "nie zareagowałeś na jego prośbę")
                log("  ", f"↩️ samo wołanie — mózg sprawdzi, czy nie przegapiłem prośby ({len(missed)} przemilczanych w {RECALL_S:.0f} s)")
            if missed:
                self.route += (". Przed chwilą przemilczałeś (uznane za „nie do Ciebie”): "
                               + "; ".join(f"„{txt}” ({ago:.0f} s temu)" for ago, txt in missed))
            self.missed = []
            if self.try_fast(text, self.trace):
                return
            self.enqueue_turn(UserTurn(text, self.route, self.trace, [], line.t, overlapped_playback=overlap))
            return
        # „Dziękuję.”, „Dzień dobry.”, „test, test” — nic do zrobienia (i ulubione halucynacje Whispera)
        if gate.courtesy_only(text):
            log("🎤", self.who_prefix + text)
            log("  ", f"⬜ sama grzeczność / test — nie budzę mózgu  [audio {dur:.1f}s, whisper {asr_ms:.0f} ms]")
            events.bus.emit("gate", text=text, p=0.0, directed=False, threshold=gate.THRESHOLD,
                            signals={"grzecznosc": 1.0}, ms=0.0)
            return
        thr = gate.threshold_for(conv is not None)
        try:
            v = gate.judge(history, line, client=self.gate_http, conversation=conv is not None,
                           situation=sit.text if sit else None,
                           actions=[f"{' / '.join(a.phrases)} → {a.keys}" for a in sit.actions] if sit and sit.actions else None)
            self.gate_at = time.time()
            self.trace.update(gate_s=v.latency_ms / 1000, gate_at=time.time(),
                              route=f"bramka p={v.p:.2f}" + (" (rozmowa)" if conv is not None else ""))
        except httpx.HTTPError as e:
            # bramka zamuliła (np. VRAM zapchany przez inne programy) — awaryjnie po imieniu:
            # „Wigner, …” to praktycznie pewne „do mnie”, reszty nie zgadujemy.
            # w oknie rozmowy oddajemy decyzję mózgowi (on widzi kontekst i powie [CISZA])
            if not self.can_listen:
                return
            named = gate.ASSISTANT_NAME.lower() in text.lower() or conv is not None
            log("💥", f"Bramka nie odpowiedziała ({type(e).__name__}) — "
                      f"{'imię albo rozmowa, odpowiadam awaryjnie' if named else 'brak imienia, pomijam'}: {text}")
            events.bus.emit("gate", text=text, p=1.0 if named else 0.0, directed=named, threshold=thr,
                            signals={"awaryjnie": 1.0 if named else 0.0}, ms=0.0)
            events.bus.emit("error", msg=f"bramka (basal): {type(e).__name__}")
            if named:
                self.route = "bramka nie działała, a to okno rozmowy albo padło imię — oceń sam"
                self.enqueue_turn(UserTurn(text, self.route, self.trace, [], line.t, overlapped_playback=overlap))
            return
        s = v.signals
        if not self.can_listen:
            return
        eligible = not self.args.wav and conv is None and overlap is None and lp >= UNSURE_LP and not sit
        if check_background:
            media = (not known and not v.directed and s["phone"] < 0.45
                     and self.interjections.background(self.gate_http, text))
            self.interjections.finish_segment(not media)
            if media:
                self.interjections.since = max(self.interjections.since, line.t)
                log("📺", "Rozpoznano media w tle — zachowuję pytanie do wszystkich")
                events.bus.emit("gate", text=text, p=round(v.p, 4), directed=False, threshold=thr,
                                signals={**s, "background_media": 1.0}, ms=round(v.latency_ms, 1))
                return
        if (eligible and v.directed and self.voice_on and not self.args.no_tts
                and self.interjections.group_question(text, v)):
            # „Kojarzy ktoś...?” potrafi minimalnie przekroczyć próg zwykłej rozmowy.
            v.directed = False
            s["group_question"] = 1.0
            log("💬", "Pytanie do wszystkich — sprawdzam wtrącenie")
        events.bus.emit("gate", text=text, p=round(v.p, 4), directed=v.directed, threshold=thr,
                        signals={k: round(float(x), 4) for k, x in (s or {}).items()}, ms=round(v.latency_ms, 1))
        mark = ("🟩 DO MNIE" if v.directed else "⬜ nie do mnie") + (f" (rozmowa, {conv:.0f} s, próg {thr})" if conv is not None else "")
        log("🎤", self.who_prefix + text)
        log("  ", f"{mark}  p={v.p:.2f} (dir {s['directed']:.2f} ast {s['to_assistant']:.2f} "
                  f"odp {s['reply_to_human']:.2f} tel {s['phone']:.2f})  "
                  f"[audio {dur:.1f}s, whisper {asr_ms:.0f} ms, basal {v.latency_ms:.0f} ms]")
        with open(DATA / "gate_log.jsonl", "a", encoding="utf-8") as f:   # materiał do późniejszej kalibracji
            f.write(json.dumps({"t": line.t, "text": text, "p": v.p, "signals": s, "situation": sit.text if sit else None,
                                "context": [(round(line.t - h.t), h.who, h.text) for h in history]},
                               ensure_ascii=False) + "\n")
        # Basal w tym samym żądaniu wskazał szybką akcję („poproszę następne przeźrocze”, „podgłośnij”) —
        # wykonujemy od razu, bez mózgu (~0,5 s basala zamiast ~3 s mózgu). Próg: gate.action_fires.
        if sit and v.action is not None and v.action < len(sit.actions):
            act = sit.actions[v.action]
            if gate.action_fires(v):
                if self.peek_fired == self.seg_closed:
                    log("  ", f"🎬 basal: {act.keys} — już wciśnięte podglądem, bez dubla")
                    return
                log("  ", f"🎬 basal: „{text}” → {act.keys} (akcja {v.action_p:.2f}, do mnie {v.p:.2f}) — bez mózgu")
                self.run_situation_action(text, act, dur, asr_ms, via="basal")
                return
            log("  ", f"👀 basal: może {act.keys} (akcja {v.action_p:.2f}, do mnie {v.p:.2f}) — za mało pewne, decyduje zwykła ścieżka")
        if not v.directed and conv is not None and lp < UNSURE_LP and len(norm_words(text)) >= 2:
            log("  ", f"↪️ okno rozmowy + niepewny Whisper (pewność {lp:.2f}) — niech mózg oceni po brzmieniu")
            self.route = (f"okno rozmowy ({conv:.0f} s po Twojej odpowiedzi), klasyfikator odrzucił (p={v.p:.2f}), "
                          f"ale rozpoznawanie mowy było bardzo niepewne ({lp:.2f}) — to może być przekręcony dalszy ciąg "
                          "rozmowy. Zaraz po Twojej akcji (zgaszenie, pauza, minutnik) taki bełkot to najczęściej jej "
                          "cofnięcie albo poprawka („jednak zapal”, „z powrotem”, „nie, w salonie”) — szukaj w nim brzmienia "
                          "takich słów. Jeśli coś takiego słychać, zrób to; jeśli to zwykły szum albo coś bez związku — "
                          f"{brain.SILENT}")
            self.enqueue_turn(UserTurn(text, self.route, self.trace, list(self.heard_lines), line.t, overlapped_playback=overlap))
            return
        if not v.directed:
            self.missed = [m for m in getattr(self, "missed", []) if line.t - m[0] <= RECALL_S] + [(line.t, text)]
            if eligible:
                self.consider_interjection(history, line, v, known=known)
        if v.directed:
            self.missed = []
            self.route = (f"okno rozmowy ({conv:.0f} s po Twojej odpowiedzi), klasyfikator p={v.p:.2f}" if conv is not None
                          else f"klasyfikator bez imienia, p={v.p:.2f} przy progu {thr} — "
                          + ("pewne" if v.p >= 0.6 else "niepewne, łatwo o pomyłkę"))
            if self.try_fast(text, self.trace):
                self.mark_heard()
                return
            self.enqueue_turn(UserTurn(text, self.route, self.trace, list(self.heard_lines), line.t, overlapped_playback=overlap))

    def emit_interjections(self):
        events.bus.emit("interjections_config", enabled=self.interjections.enabled, media=self.interjections.media,
                        spontaneous=self.interjections.spontaneous.enabled, level=self.interjections.level)

    def spontaneous_loop(self):
        while True:
            time.sleep(2)
            try:
                self.spontaneous_tick()
            except Exception as exc:
                log("⚠️", f"Zagadywanie: {type(exc).__name__}: {exc}")

    def spontaneous_allowed(self):
        state = events.bus.state
        return (self.interjections.spontaneous.enabled and self.can_listen and self.voice_on
                and not self.args.no_tts and not self.operating and not self.perm_pending
                and not self.situations.get() and not self.transcript_privacy.test
                and state["ready"] and not any(state.get(k) for k in ("vad", "speaking", "muted", "dictating"))
                and self.interjections.quiet.is_set() and not self.tts_lock.locked()
                and not self.turns.unfinished_tasks and not self.dictation_jobs.unfinished_tasks)

    def spontaneous_tick(self):
        policy = self.interjections
        auto = policy.spontaneous
        if (not auto.enabled or self.busy.locked() or self.audio_replies.unfinished_tasks
                or events.bus.state["thinking"] or policy.lock.locked() or policy.pending is not None
                or not self.spontaneous_allowed() or not self.busy.acquire(blocking=False)):
            return
        try:
            now = time.time()
            since = max(self.listening_since, self.last_spoke_end, self.transcript_erased_at)
            reason = auto.opportunity(now, since)
            if not reason or auto is not self.interjections.spontaneous or not self.spontaneous_allowed():
                return
            log("💬", f"Zagadywanie: {reason} — ocena w sesji rozmowy")
            if self.answer_streaming(1, turn=InterjectionTurn(now, reason, auto.token)):
                auto.delivered(now)
                policy.next_try = max(policy.next_try, time.monotonic() + policy.cooldown)
        finally:
            self.busy.release()

    def consider_interjection(self, history, line, verdict, *, known=False):
        policy = self.interjections
        if (not verdict.directed and verdict.addressee in ("osoba", "siebie")
                and verdict.signals["phone"] < 0.45 and len(norm_words(line.text)) >= 3):
            policy.spontaneous.candidate = line.t
        if not policy.enabled:
            return

        def idle():
            state = events.bus.state
            return (policy is self.interjections and self.can_listen
                    and ((policy.quiet.is_set() and not state["vad"]) or policy.media_playing())
                    and self.voice_on and not self.args.no_tts and not self.perm_pending
                    and not self.operating and not self.situations.get() and not self.transcript_privacy.test
                    and line.t > max(self.transcript_erased_at, self.last_spoke_end, self.listening_since)
                    and state["ready"] and not any(state[k] for k in ("thinking", "speaking", "muted"))
                    and not self.busy.locked() and not self.tts_lock.locked()
                    and self.turns.empty() and self.audio_replies.empty())

        def review(prompt, system):
            import tempfile
            engine = self.session.kind
            model = (next((m for m in speakers.CODEX_TAG_MODELS if m in self.codex_models), self.session.model)
                     if engine == "codex" else speakers.TAG_MODEL)
            with tempfile.TemporaryDirectory() as folder:
                return speakers.ask_once(prompt, system, Path(folder), brain._clean_env(), model=model,
                                         engine=engine, timeout=13, text_only=True)

        def speak(text, token):
            if token.is_set() or not idle() or not self.busy.acquire(blocking=False):
                return
            try:
                t = time.time()
                self.say_stream([text], chat_t=t, interjection=token)
                with self.store.lock:
                    if t > self.transcript_erased_at and self.last_spoke_end >= t and self.played == [text]:
                        self.store.add(text, who="asystent", t=t)
            finally:
                self.busy.release()

        policy.since = max(policy.since, self.listening_since, self.transcript_erased_at)
        policy.schedule(history, line, verdict, self.gate_http, idle, review, speak,
                        lambda error: log("💬", f"Wtrącenie pominięte ({error})"), known=known)

    # ------------------------------------------------------------------ czat w widgecie

    def chat_label(self, who: str) -> str:
        """Kto mówił, po ludzku („Józef”), albo "" gdy nie wiadomo / nie dotyczy."""
        if who in ("mikrofon", "asystent", Transcript.SOUND, Transcript.TYPED):
            return ""
        sp = getattr(self, "speakers", None)
        try:
            return sp.label(who) if sp is not None else ""
        except Exception:   # noqa: BLE001 — etykieta to ozdobnik
            return ""

    def chat_item(self, t: float, who: str, text: str, to_me: bool) -> dict:
        kind = {"asystent": "assistant", Transcript.SOUND: "sound", Transcript.TYPED: "typed"}.get(who, "heard")
        return {"t": t, "kind": kind, "who": self.chat_label(who), "text": text, "to_me": bool(to_me)}

    def mark_heard(self):
        """Na pewno do asystenta (padło imię / fraza sytuacji) — od razu do wątku czatu."""
        for ln in getattr(self, "heard_lines", None) or []:
            self.store.mark_to_me(ln.t)

    def emit_chat_history(self, before: float | None = None, limit: int = 150, everything: bool = False):
        with self.store.lock:
            rows, more = self.store.history(before, max(1, min(int(limit), 500)), everything)
            events.bus.emit("chat_history", items=[self.chat_item(t, w, x, m) for t, w, x, m in rows],
                            before=before, more=more, all=everything)

    def emit_transcript_privacy(self):
        events.bus.emit("transcript_privacy", **self.transcript_privacy.config)

    def emit_privacy_test(self, result):
        events.bus.emit("privacy_test", result=result)

    def emit_privacy_preview(self, text, partial):
        events.bus.emit("privacy_test_preview", text=text, partial=partial)

    def consume_privacy_phrase(self, text, test):
        discard, seconds = self.transcript_privacy.inspect(text, test)
        if seconds is not None:
            self.forget_transcript(seconds)
        return discard

    def forget_transcript(self, seconds):
        now = time.time()
        cutoff = now - seconds
        with self.store.lock:
            self.missed = []
            self.heard_lines = []
            self.last_reply = ""
            self.last_spoke_end = 0.0
            self.operator_task = None
            with self.generation_lock:
                self.transcript_erased_at = now
                self.stop_speaking.set()
                self.interrupted = "usunięto transkrypcję"
                if self.generating_audio is not None:
                    self.generating_audio.stopped.set()
                    self.active_session.interrupt()
            if active := getattr(self, "order_active", None):
                worker, cancel = active
                cancel.set()
                worker.interrupt()
            old = self.session
            fresh = self._new_session(old.kind, old.model, old.effort, old.thinking)
            self.session = fresh
            old.interrupt()
            threading.Thread(target=lambda: (self.busy.acquire(), self.busy.release(), old.stop()),
                             daemon=True, name="privacy-session-stop").start()
            try:
                deleted = self.store.forget_since(cutoff, DATA / "transcript_full.txt")
                events.bus.emit("transcript_erased", since=cutoff, seconds=seconds, deleted=deleted)
                message = (f"Usunięte wpisy: {deleted}. Zakres: ostatnie {seconds} s." if deleted
                           else f"Brak wpisów do usunięcia w ostatnich {seconds} s.")
                title = "Usunięto transkrypcję" if deleted else "Hasło rozpoznane"
            except (OSError, sqlite3.Error) as exc:
                events.bus.emit("transcript_erase_failed")
                events.bus.emit("error", msg=f"Nie udało się usunąć transkrypcji: {exc}")
                title = "Błąd kasowania transkrypcji"
                message = "Hasło rozpoznane. Usunięcia historii nie udało się potwierdzić."
        fresh.warm()
        if not self.args.wav:
            threading.Thread(target=self.notify_privacy_result, args=(title, message),
                             daemon=True, name="privacy-feedback").start()

    @staticmethod
    def notify_privacy_result(title, message):
        from pc_tools import notify
        try:
            notify(title, message, silent=True)
        except Exception as exc:
            events.bus.emit("error", msg=f"Powiadomienie o transkrypcji: {exc}")

    def chat_text(self, text: str, image_jpeg: str | None = None):
        """Wiadomość wpisana w czacie widgetu: na pewno do nas — bez bramki, jak „Wigner, …”."""
        text = " ".join(text.split())[:2000]
        if image_jpeg is not None:
            import base64
            if not isinstance(image_jpeg, str) or len(image_jpeg) > 7_000_000:
                raise ValueError("Obraz przekracza limit rozmiaru.")
            if not base64.b64decode(image_jpeg, validate=True).startswith(b"\xff\xd8\xff"):
                raise ValueError("Niepoprawny obraz JPEG.")
            text = f"[Obraz] {text}".rstrip()
        if not text:
            return
        line = self.store.add(text, who=Transcript.TYPED, to_me=True)
        self.interjections.spontaneous.heard(line.t)
        log("⌨️", text)
        self.missed = []
        route = "napisane na klawiaturze w czacie widgetu — na pewno do Ciebie"
        if not image_jpeg and self.try_fast(text):
            return
        with self.generation_lock:
            overlap = self.played if self.playing_audio is not None else None
        if overlap is not None and stop_command(text) and self.interrupt(text, expected_played=overlap, typed=True):
            return
        self.enqueue_turn(UserTurn(text, route, None, [], line.t, image_jpeg, overlap))

    def enqueue_turn(self, turn):
        self.interjections.cancel()
        self.turns.put(turn)
        if self.busy.locked() or self.barge_active:
            events.bus.emit("respond_queued", why="wypowiedź w kolejce")

    def response_loop(self):
        while True:
            turn = self.turns.get()
            try:
                with self.busy:
                    if turn.timestamp <= self.transcript_erased_at:
                        continue
                    self.answer_streaming(1, turn=turn)
                    if isinstance(turn, InterjectionTurn):
                        continue
                    while self.operator_task and not self.interrupted:
                        task, self.operator_task = self.operator_task, None
                        self.operate(task, turn)
            except Exception as exc:
                events.bus.emit("error", msg=f"odpowiedź: {exc}")
            finally:
                self.turns.task_done()

    def playback_loop(self):
        while True:
            audio = self.audio_replies.get()
            try:
                while audio is not None:
                    try:
                        if audio.chat_t <= self.transcript_erased_at:
                            break
                        self.say_stream(queue_iter(audio.sentences), chat_t=audio.chat_t, audio=audio,
                                        interjection=audio.spontaneous_token)
                    finally:
                        audio.done.set()
                    if audio.stopped.is_set():
                        break
                    audio = audio.continuation()
            except Exception as exc:
                events.bus.emit("error", msg=f"odczyt odpowiedzi: {exc}")
            finally:
                self.audio_replies.task_done()

    def answer_streaming(self, rounds: int, session=None, prompt: str | None = None, turn=None):
        """Claude pisze -> ReplyStream tnie na zdania -> kolejka -> mowa. Pierwsze zdanie leci
        do syntezy, zanim Claude skończy pisać resztę. `session`/`prompt` — np. operator pulpitu."""
        erased_at = self.transcript_erased_at
        self.t_brain = time.perf_counter()
        # ślad opóźnień tylko dla odpowiedzi na wypowiedź (nie operator / przypomnienie / runda 2)
        interject = isinstance(turn, InterjectionTurn)
        token = turn.token if interject else None
        if interject:
            if turn.timestamp <= erased_at:
                return
            # Ta sama sesja, bez zapasowego procesu i bez uprawnień wiadomości z klawiatury.
            session = self.session
            sit = self.situations.get()
            prompt = brain.conversation_prompt(self.store, DATA, situation=sit.describe() if sit else None,
                                               through=turn.timestamp, interject=True, spontaneous=turn.reason,
                                               keen=self.interjections.level)
            turn = None
        tr = turn.trace if turn else None
        if tr is not None:
            tr["brain_at"] = time.time()
            try:
                tr["cold"] = (session or self.session)._needs_restart()
            except Exception:
                tr["cold"] = None
        self.cur_trace = tr
        if prompt is None:
            sit = self.situations.get()
            prompt = brain.conversation_prompt(
                self.store, DATA, turn.route if turn else getattr(self, "route", None),
                sit.describe() if sit else None, through=turn.timestamp if turn else None,
                current=turn.text if turn else None)
            if turn:
                prompt.instructions += "\n" + self.turn_source(turn)
        audio = ReplyAudio(trace=tr, brain_start=self.t_brain, spontaneous_token=token)
        def on_sentence(sentence):
            if turn and turn.overlapped_playback is not None:
                # Generowanie tur jest szeregowe: tekst poprzedniej odpowiedzi jest już kompletny.
                with self.generation_lock:
                    old = self.playing_audio
                    if old is not None and self.played is turn.overlapped_playback and not old.stopped.is_set():
                        audio.resume_after = old
                        old.stopped.set()
                turn.overlapped_playback = None
            audio.script.append(sentence)
            if token is None:
                audio.sentences.put(sentence)

        def on_tag(tag):
            if not interject and not audio.stopped.is_set():
                self.handle_tag(tag)

        stream = brain.ReplyStream(on_sentence=on_sentence, on_tag=on_tag, strip_laughter=interject)
        reply_t = audio.chat_t
        with self.generation_lock:
            if erased_at != self.transcript_erased_at:
                self.cur_trace = None
                events.bus.emit("brain_end", reply="", silent=True, secs=0)
                return
            self.generating_audio = audio
            self.active_session = session or self.session
            self.interrupted = None
        events.bus.emit("brain_start", round=rounds)
        self.audio_replies.put(audio)

        def on_text(chunk):
            if erased_at == self.transcript_erased_at and not audio.stopped.is_set():
                stream.feed(chunk)

        try:
            info: dict
            try:
                sess = session or self.session
                info = sess.ask_stream(prompt, on_text, image_jpeg=turn.image_jpeg if turn else None,
                                       cancelled=audio.stopped)
                info["mode"] = "sesja"
                if info["is_error"] and not stream.spoken and not self.interrupted:
                    raise RuntimeError(f"Claude zwrócił błąd ({info['subtype']}): {info['text'][:200]}")
            except Exception as e:
                log("💥", f"Sesja Claude'a: {e}")
                events.bus.emit("error", msg=f"sesja Claude'a: {e}")
                if stream.spoken or stream.silent or audio.stopped.is_set() or erased_at != self.transcript_erased_at or session is not None or (turn and turn.image_jpeg):
                    info = {"text": " ".join(stream.spoken), "error": repr(e), "mode": "sesja (przerwana)", "secs": None}
                else:   # zapas: stary, jednorazowy claude -p
                    dbg: dict = {}
                    try:
                        if isinstance(prompt, brain.ConversationPrompt):
                            prompt = prompt.render()  # jednorazowy proces nie zna historii sesji
                        reply, dt = brain.ask(self.store, DATA, debug=dbg, cancelled=audio.stopped, prompt=prompt)
                    except Exception as e2:
                        reply, dt, dbg = "", 0.0, {"error": repr(e2)}
                    stream.feed(reply)
                    info = {**dbg, "text": reply, "secs": round(dt, 2), "mode": "jednorazowy (zapas)", "error": repr(e)}
            if erased_at == self.transcript_erased_at:
                stream.close()
                # Automatyczna uwaga czeka na całą decyzję. Nowa mowa ma pierwszeństwo.
                if (token is not None and not token.is_set() and not audio.stopped.is_set()
                        and not info.get("error") and not info.get("is_error") and self.spontaneous_allowed()
                        and session is self.session and time.time() - reply_t < 30):
                    for sentence in audio.script:
                        audio.sentences.put(sentence)
        finally:
            audio.sentences.put(None)
            with self.generation_lock:
                self.generating_audio = None
        if erased_at != self.transcript_erased_at:
            self.cur_trace = None
            events.bus.emit("brain_end", reply="", silent=True, secs=0)
            return
        # Nie kopiuj całej historii do logu i bufora powtórek UI przy każdej turze.
        if isinstance(prompt, brain.ConversationPrompt):
            prompt = prompt.sent
        preview = prompt if len(prompt) <= 8_000 else f"[… pominięto {len(prompt) - 8_000} znaków …]\n{prompt[-8_000:]}"
        events.bus.emit("brain_debug", round=rounds, prompt=preview, stdout=info.get("text", ""),
                        returncode=0 if not info.get("error") else 1, name=gate.ASSISTANT_NAME,
                        **{k: v for k, v in info.items() if k not in ("text", "streamed", "stdout", "prompt", "name")})
        if token is not None or audio.stopped.is_set():
            audio.done.wait()
        spoken = " ".join(audio.played) if token is not None or audio.stopped.is_set() else " ".join(stream.spoken)
        secs = info.get("secs") or round(time.perf_counter() - self.t_brain, 2)
        events.bus.emit("brain_end", reply="" if stream.silent else spoken, silent=stream.silent or not spoken, secs=secs)
        if tr is not None:
            try:
                self.emit_latency(tr, info, silent=stream.silent)
            except Exception as e:  # noqa: BLE001 — debug nie może zepsuć odpowiedzi
                log("⚠️", f"pomiar opóźnień: {type(e).__name__}: {e}")
        self.cur_trace = None
        if token is not None and (not spoken or erased_at != self.transcript_erased_at):
            log("💬", "Zagadywanie: model wybrał ciszę" if stream.silent else "Zagadywanie: pominięto odczyt")
            return
        if audio.stopped.is_set():
            # Claude ma wiedzieć, że go uciszono — inaczej przy następnym pytaniu dokończy wykład
            log("🤖", f"{spoken} [przerwane]   (Claude: pierwsze słowo {info.get('ttft_s')} s)")
            self.store.add(f"{spoken} [przerwane przez człowieka]".strip(), who="asystent", t=reply_t)
        elif stream.silent:
            log("🤐", f"Claude uznał, że to nie do niego ({secs} s)")
            # gdyby człowiek zaraz dodał „Wigner, to do ciebie” — mózg dostanie to zdanie z powrotem
            if turn:
                self.missed = getattr(self, "missed", []) + [(turn.timestamp, turn.text)]
        elif spoken:
            u = info.get("usage") or {}
            fresh, hit, made = u.get("input_tokens", 0), u.get("cache_read_input_tokens", 0), u.get("cache_creation_input_tokens", 0)
            cache = f", cache {hit / max(1, fresh + hit + made):.0%} z {fresh + hit + made} tok." if (fresh or hit or made) else ""
            log("🤖", f"{spoken}   (Claude: pierwsze słowo {info.get('ttft_s')} s, całość {secs} s, {info.get('mode')}{cache})")
            self.store.add(spoken, who="asystent", t=reply_t)
        if turn and (spoken or audio.stopped.is_set()):
            for line in turn.marks:
                self.store.mark_to_me(line.t)
        if (not turn and not interject) or self.operator_task:
            audio.done.wait()
        return spoken

    def try_fast(self, text: str, tr: dict | None = None) -> bool:
        """Lokalna komenda może minąć trwający odczyt, ale nie inne akcje."""
        if not self.fast_on or self.barge_active or self.parallel_fast.locked():
            return False
        concurrent = self.busy.locked()
        if not concurrent and (self.audio_replies.unfinished_tasks or self.turns.unfinished_tasks):
            return False
        t0 = time.perf_counter()
        f = fast.match(text, gate.ASSISTANT_NAME)
        if f is None:
            return False
        if concurrent:
            with self.generation_lock:
                audio = self.generating_audio
                if (f.kind not in ("timer", "volume", "media") or not audio or not audio.reading
                        or audio.stopped.is_set() or self.operating or self.perm_pending
                        or not self.turns.empty() or self.playing_audio):
                    return False
        if f.kind == "hue":
            if not self.hue:
                return False
            try:
                self.hue.resolve(f.args["target"])   # nieznany pokój → niech mózg dopyta
            except Exception:
                return False
        lock = self.parallel_fast if concurrent else self.busy
        if not lock.acquire(blocking=False):
            return False
        if tr is not None:
            tr.update(fast=f.what, fast_s=time.perf_counter() - t0)
        log("⚡", f"szybka komenda: {f.what} — „{f.say}”")
        events.bus.emit("fast", what=f.what, say=f.say, kind=f.kind)
        try:
            threading.Thread(target=self.run_fast, args=(f, tr, concurrent), daemon=True, name="fast").start()
        except RuntimeError:
            lock.release()
            raise
        return True

    def run_fast(self, f, tr: dict | None, concurrent=False):
        """Akcja w tle i od razu „Już gaszę.” — mówimy, zanim mostek odpowie."""
        try:
            if tr is not None:
                tr["brain_at"] = time.time()
            if not concurrent:
                self.cur_trace = tr

            def act():
                t0 = time.perf_counter()
                try:
                    if f.kind == "hue":
                        self.light(f.args["target"], f.args["command"])
                        return
                    if f.kind == "timer":
                        self.start_timer(f.args["secs"], f.args["what"])
                    else:
                        import pc_tools
                        if f.kind == "media":
                            pc_tools.media(f.args["action"])
                        elif f.kind == "volume":
                            pc_tools.volume(**f.args)
                    if tr is not None:
                        tr.setdefault("action", (f.kind, time.time(), time.perf_counter() - t0))
                except Exception as e:  # noqa: BLE001
                    log("💥", f"szybka komenda {f.what}: {e}")
                    events.bus.emit("error", msg=f"szybka komenda {f.what}: {e}")

            a = threading.Thread(target=act, daemon=True, name="fast-act")
            a.start()
            if concurrent:
                # Oddzielny ślad i flaga przerwania. TTS nadal ma jeden kanał.
                self.say_stream([f.say], audio=ReplyAudio(trace=tr))
            else:
                self.say(f.say)
            a.join(timeout=5)
            self.store.add(f.say, who="asystent")   # mózg zobaczy w transkrypcji, że to już zrobione
            if tr is not None:
                try:
                    self.emit_latency(tr, {"ttft_s": 0.0}, silent=False)
                except Exception as e:  # noqa: BLE001
                    log("⚠️", f"pomiar opóźnień: {type(e).__name__}: {e}")
        finally:
            if concurrent:
                self.parallel_fast.release()
            else:
                self.cur_trace = None
                self.busy.release()

    def ask_situation(self, text: str):
        """„Co teraz robisz?” z okna: mózg odpowiada samym tagiem [SYTUACJA …] (nic nie mówi na głos)."""
        events.bus.emit("situation_asking", text=text)
        with self.busy:   # nie wchodzimy w trwającą odpowiedź
            before = self.situations.get()
            prompt = (f"Użytkownik wpisał w ustawieniach (nie powiedział tego na głos), co teraz robi: „{text}”.\n"
                      "Ustaw sytuację tagiem [SYTUACJA <minuty> | <opis> | <fraza>, <fraza> = <klawisze>; …]. "
                      "Opis pisz jak zwykle (do kogo zwykle mówi i jak brzmią polecenia do Ciebie). Dobierz krótkie, "
                      "jednoznaczne frazy i bezpieczne klawisze do programów, których się do tego zwykle używa w Windows "
                      "(do zoomu: ctrl+plus / ctrl+minus); jeśli pasuje, użyj też muzyka:… / głośność:… / światło:… "
                      "z listy w zasadach. Jeśli szybkie akcje nie mają tu sensu, daj sam opis. "
                      "Odpowiedz WYŁĄCZNIE tym jednym tagiem, bez żadnego zdania — nic nie zostanie powiedziane na głos.")
            try:
                self.answer_streaming(1, prompt=prompt)
            except Exception as e:  # noqa: BLE001
                log("💥", f"sytuacja z okna: {type(e).__name__}: {e}")
            if self.situations.get() is before:
                events.bus.emit("error", msg="mózg nie ustawił sytuacji — spróbuj opisać to inaczej")
        events.bus.emit("situation_asking", text="")

    def refresh_brain_soon(self, why: str, delay: float = 2.0):
        """Nowa sesja mózgu (prompt systemowy się zmienił), ale nie przy każdym kliknięciu: czekamy,
        aż przez `delay` s nic się nie zmieni — klikanie po szybkich wyborach nie restartuje sesji 5 razy."""
        t = getattr(self, "_refresh_timer", None)
        if t:
            t.cancel()
        self._refresh_timer = threading.Timer(delay, self.session._refresh)
        self._refresh_timer.daemon = True
        self._refresh_timer.start()
        log("  ", f"↻ nowa sesja mózgu za {delay:.0f} s ({why})")

    def do_action(self, spec: str):
        """Szybka akcja sytuacji (postać kanoniczna z situation.safe_action): klawisz, muzyka, głośność, światło."""
        import pc_tools
        kind, arg = situation.split_action(spec)
        if kind == "klawisz":
            pc_tools.press(arg)
        elif kind == "muzyka":
            pc_tools.media({"pauza": "play_pause", "następny": "next", "poprzedni": "previous"}[arg])
        elif kind == "głośność":
            if arg in ("wycisz", "odcisz"):
                pc_tools.volume(mute=arg == "wycisz")
            elif arg[0] in "+-":
                pc_tools.volume(change=int(arg))
            else:
                pc_tools.volume(set=int(arg))
        elif kind == "światło":
            cmd, _, room = arg.partition("@")
            command = {"zgaś": "wyłącz", "zapal": "włącz", "przyciemnij": "jasność 30", "rozjaśnij": "jasność 100"}.get(cmd, cmd)
            if self.hue is None:
                raise RuntimeError("Hue niesparowane")
            threading.Thread(target=self.light, args=(room or "wszystkie", command), daemon=True, name="hue").start()
        else:
            raise ValueError(f"nieznana akcja {spec}")

    def dup_of_brain(self, keys: str) -> bool:
        """Mózg wcisnął te same klawisze w trakcie bieżącej wypowiedzi (odpowiadając na jej początek)?"""
        t, k, src = self.last_press
        if src == "brain" and k == keys and t >= self.seg_start_t - 0.3:
            log("  ", f"🎬 {keys} pominięte — mózg wcisnął to samo {time.time() - t:.1f} s temu")
            return True
        return False

    # --- zgody dla mózgu w trybie agenta (perm_server.py → tu → widget + głos)
    def single_voice(self, turns):
        slots = {t.slot for t in turns or ()}
        if len(slots) != 1 or not self.speakers.epoch:
            return ""
        slot = slots.pop()
        return speakers.who_for(self.speakers.epoch, slot) if slot >= 0 else ""

    def active_boss(self, bp):
        boss = bp["boss"]
        return boss if self.speakers.epoch and boss.startswith(f"głos:{self.speakers.epoch}:") else ""

    def is_boss(self, voice):
        return bool(voice) and voice == self.active_boss(brain.brain_perms())

    def turn_source(self, turn: UserTurn) -> str:
        if turn.trace is None:  # tylko chat_send tworzy turę bez śladu ASR
            source = "czat użytkownika"
        else:
            source = "głos szefa" if self.is_boss(turn.trace.get("voice_id")) else "głos niezweryfikowany"
        return "Metadane bieżącej tury: " + source

    def emit_brain_perms(self):
        bp = brain.brain_perms()
        voice = self.last_voice
        events.bus.emit("brain_perms", web=bp["web"], agent=bp["agent"], dir=bp["dir"], mode=bp["mode"],
                        boss=self.active_boss(bp), last_voice=voice, voice_label=self.speakers.label(voice) if voice else "",
                        rules=[perms.rule_label(r) for r in bp["rules"]])

    def perm_ask(self, rid: str, tool: str, inp: dict):
        bp = brain.brain_perms()
        if any(perms.matches(r, tool, inp) for r in bp["rules"]):
            log("🔓", f"Zgoda z reguły „zawsze”: {tool} {perms.summary(tool, inp)['detail'][:80]}")
            events.bus.emit("perm_done", id=rid, decision="allow", why="reguła")
            return
        sm = perms.summary(tool, inp)
        rule = perms.rule_for(tool, inp)
        req = {"id": rid, "tool": tool, "input": inp, "rule": rule, "t": time.time(), **sm}
        with self.perm_lock:
            self.perm_pending[rid] = req
            log("🔐", f"Prośba o zgodę: {sm['title']} {sm['detail'][:120]}")
            events.bus.emit("perm_request", id=rid, tool=tool, title=sm["title"], detail=sm["detail"], note=sm["note"],
                            always=perms.rule_label(rule) if rule else None)
        threading.Thread(target=self.say, args=(f"Potrzebuję zgody: {sm['spoken']}.",), daemon=True, name="perm-say").start()

    def perm_resolve(self, rid: str, decision: str, via: str = "w okienku"):
        with self.perm_lock:
            req = self.perm_pending.pop(rid, None)
            if req is not None:
                self.perm_resolved_at = time.monotonic()
        if req is None:
            return   # już rozstrzygnięte (np. klik po odpowiedzi głosem)
        if decision == "always" and req.get("rule"):
            rules = brain.brain_perms()["rules"]
            if req["rule"] not in rules:
                save_settings(perm_rules=rules + [req["rule"]])
            self.emit_brain_perms()
        elif decision == "always":
            decision = "allow"
        icon = "🔓" if decision in ("allow", "always") else "🔒"
        log(icon, f"Zgoda {via}: {decision} — {req['title']} {req['detail'][:80]}")
        events.bus.emit("perm_done", id=rid, decision=decision, via=via)

    def emit_situation(self):
        events.bus.emit("situation", **self.situations.event())

    def run_situation_action(self, text: str, act, dur: float, asr_ms: float, via: str = "tekst"):
        """Fraza z bieżącej sytuacji => akcja (klawisz, muzyka, głośność, światło). Po cichu: na prezentacji
        z głośników nie ma lecieć „Dalej.”. Do transkrypcji trafia notka, żeby mózg i bramka widziały, że zrobione.
        `via` = „tekst” (fraza pasuje dosłownie, bez bramki) albo „basal” (wskazał ją w bramce)."""
        self.mark_heard()
        if via == "tekst":
            log("🎤", self.who_prefix + text)
            log("  ", f"🎬 akcja sytuacji: {act.keys}  [audio {dur:.1f}s, whisper {asr_ms:.0f} ms, bez bramki i mózgu]")
            events.bus.emit("gate", text=text, p=1.0, directed=True, threshold=gate.THRESHOLD,
                            signals={"sytuacja": 1.0}, ms=0.0)
        if self.dup_of_brain(act.keys):
            return
        t0 = time.perf_counter()
        try:
            self.do_action(act.keys)
        except Exception as e:  # noqa: BLE001
            log("💥", f"akcja sytuacji {act.keys}: {e}")
            events.bus.emit("error", msg=f"akcja sytuacji {act.keys}: {e}")
            return
        self.last_press = (time.time(), act.keys, "fast")
        ms = (time.perf_counter() - t0) * 1000
        events.bus.emit("fast", what=f"{act.phrases[0]} → {act.keys}", say="", kind="situation")
        self.store.add(f"(wcisnąłem {act.keys})", who="asystent")
        tr = getattr(self, "trace", None)
        self.trace = None
        if tr is not None:
            tr.update(fast=f"sytuacja: {act.keys}", fast_s=0.0, brain_at=time.time(),
                      action=("klawisze", time.time(), ms / 1000))
            try:
                self.emit_latency(tr, {"ttft_s": 0.0}, silent=True)
            except Exception as e:  # noqa: BLE001
                log("⚠️", f"pomiar opóźnień: {type(e).__name__}: {e}")

    def start_timer(self, secs: int, what: str):
        log("⏲️", f"Minutnik {secs} s: {what}")
        events.bus.emit("timer", secs=secs, what=what)
        reminders.add(what, time.time() + secs, kind="minutnik")   # trwały — przeżyje restart
        self.emit_reminders()

    def emit_latency(self, tr: dict, info: dict, silent: bool):
        """Tryb debug: rozkład opóźnienia od końca mowy do pierwszego dźwięku / akcji."""
        speech_end = tr["heard"] - tr["vad_s"]
        stages = [("cisza", tr["vad_s"], "czekanie, aż skończysz mówić (--silence-ms)"),
                  ("whisper", tr["asr_s"], ""),
                  ("bramka", tr["gate_s"], tr["route"]),
                  ("kolejka", max(0.0, tr["brain_at"] - tr["gate_at"]), "mózg kończył poprzednią odpowiedź")]
        ttft = info.get("ttft_s")
        note = f"zimny start sesji: {tr['cold']}" if tr.get("cold") else ""
        if tr.get("fast"):
            stages.append(("skrót", tr.get("fast_s", 0.0), f"szybka komenda: {tr['fast']} (bez mózgu)"))
            if tr.get("audio_at"):
                stages.append(("głos", max(0.0, tr["audio_at"] - tr["brain_at"]), "synteza potwierdzenia"))
        elif ttft is not None:
            stages.append(("mózg", float(ttft), note or "do pierwszego słowa"))
            first_tok = tr["brain_at"] + float(ttft)
            if tr.get("audio_at"):
                stages.append(("głos", max(0.0, tr["audio_at"] - first_tok), "synteza pierwszego zdania"))
        elif info.get("secs"):
            stages.append(("mózg", float(info["secs"]), note))
        end = tr.get("audio_at")
        if act := tr.get("action"):
            stages.append(("akcja", act[2], f"{act[0]} (po {act[1] - speech_end:.1f} s od końca mowy)"))
            end = min(end, act[1]) if end else act[1]
        end = end or time.time()
        out = []
        for name, s, why in stages:
            if name == "bramka" and s > 2.5 and "imieniu" not in why:
                why += " — zimna: basal wczytywał model do VRAM"
            out.append({"name": name, "s": round(s, 3), "slow": s > STAGE_BUDGET.get(name, 99), "note": why})
        events.bus.emit("latency", text=tr["text"], total_s=round(end - speech_end, 2), silent=silent, stages=out)
        slow = [f"{x['name']} {x['s']:.1f} s" for x in out if x["slow"]]
        log("⏱️", f"{end - speech_end:.1f} s od końca mowy" + (f" — wolno: {', '.join(slow)}" if slow else ""))

    def keep_warm(self):
        """Zimne starty poza ścieżką pytania. Basal po 30 min bez ruchu wypada z VRAM (4 s na powrót),
        a sesja mózgu po 30 min była odświeżana dopiero przy następnym pytaniu (+7 s) — więc:
        co minutę, gdy cisza, pingujemy bramkę i odświeżamy sesję w tle."""
        while True:
            time.sleep(WARM_EVERY_S)
            try:
                self._warm_tick()
            except Exception as e:  # noqa: BLE001 — podgrzewanie nie może położyć wątku
                log("⚠️", f"podgrzewanie: {type(e).__name__}: {e}")

    def _warm_tick(self):
        """Jeden obrót podgrzewania (co minutę, tylko gdy cisza)."""
        if self.busy.locked():
            return
        now = time.time()
        if self.can_listen and now - self.gate_at > GATE_IDLE_S:
            with self.gate_background_lock:
                if self.can_listen:
                    try:
                        t0 = time.perf_counter()
                        gate.judge([], gate.Line(t=now, text="test"), client=self.gate_http)
                        self.gate_at = time.time()
                        events.bus.emit("warm", what="bramka", ms=round((time.perf_counter() - t0) * 1000))
                    except Exception as e:  # noqa: BLE001 — to tylko podgrzewanie
                        events.bus.emit("warm", what="bramka", error=str(e))
        sess = self.session
        try:
            why = sess._needs_restart() if getattr(sess, "proc", None) is not None else None
        except Exception:
            why = None
        # mózg tylko, gdy ktoś tu ostatnio bywa (w nocy nie palimy tur na rozgrzewkę co 30 min)
        if why and not self.busy.locked() and now - getattr(self, "heard_at", 0) < 3 * 3600:
            events.bus.emit("warm", what="mózg", why=why)
            sess._refresh()

    def say_stream(self, sentences, always: bool = False, chat_t: float | None = None, audio=None, interjection=None):
        """Mówi zdania z iteratora (może się jeszcze zapełniać). Nic nie robi, jeśli nic nie przyjdzie.
        Głos wyłączony (tray / preferencje): te same zdania lecą tylko jako napisy pod chmurą.
        `always` = mów mimo to (dzwonek przypomnienia nie może być cichy)."""
        erased_at = self.transcript_erased_at
        it = iter(sentences)
        first = next(it, None)
        if first is None:
            return
        if chat_t is None:
            chat_t = time.time()
        if self.args.no_tts:
            for _ in it:
                pass
            return
        if not self.voice_on and not always:
            if interjection is not None:
                return
            spoken = [first]
            events.bus.emit("tts_start", text=first, silent=True, chat_t=chat_t)
            events.bus.emit("tts_text", text=first)
            for s in it:
                spoken.append(s)
                events.bus.emit("tts_text", text=" ".join(spoken))
            events.bus.emit("tts_end")
            self.last_spoke_end = time.time()   # okno rozmowy działa tak samo
            self.last_reply = " ".join(spoken)[-200:]
            self.played = spoken
            return

        def chain():
            yield first
            yield from it

        barge = not self.args.no_barge_in
        with self.tts_lock:
            with self.generation_lock:
                if interjection is not None and (interjection.is_set() or not self.can_listen
                        or not (self.interjections.quiet.is_set() or self.interjections.media_playing())
                        or chat_t <= max(self.transcript_erased_at, self.last_spoke_end)):
                    return
                if audio is not None and (audio.stopped.is_set() or audio.chat_t <= self.transcript_erased_at):
                    return
                self.stop_speaking = audio.stopped if audio else threading.Event()
                self.playing_audio = audio
                self.played = audio.played if audio else []
                spoken = self.played
                if barge and self.can_listen:
                    self.start_barge()
                elif not barge:
                    self.mute_until = time.time() + 600   # stary tryb: głuchy na czas mówienia
            events.bus.emit("tts_start", text=first, chat_t=chat_t)

            def on_play(s: str):
                spoken.append(s)
                events.bus.emit("tts_text", text=" ".join(spoken))   # napisy rosną zdanie po zdaniu
                if len(spoken) == 1:
                    ct = audio.trace if audio else getattr(self, "cur_trace", None)
                    if ct is not None:
                        ct.setdefault("audio_at", time.time())
                    now = time.perf_counter()
                    events.bus.emit("tts_first_audio",
                                    since_brain_start_s=round(now - (audio.brain_start if audio else getattr(self, "t_brain", now)), 2),
                                    since_speech_end_s=round(time.time() - (ct["heard"] if ct else getattr(self, "heard_at", time.time())), 2))
            try:
                def on_finished():
                    if audio is not None:
                        audio.finished_sentences += 1

                self.speak(chain(), on_play, on_finished)
            finally:
                with self.generation_lock:
                    if barge:
                        self.stop_barge()
                    self.playing_audio = None
                events.bus.emit("tts_end")
                if erased_at == self.transcript_erased_at:
                    self.last_spoke_end = time.time()   # od teraz okno rozmowy (FOLLOWUP_S)
                    self.last_reply = " ".join(spoken)[-200:]
                # krótki „ogon”: pogłos ostatniego słowa nie może odpalić nowej wypowiedzi
                self.echo_until = time.time() + 0.4
                self.mute_until = 0.0 if barge else time.time() + 0.4

    # --- przerywanie w trakcie mówienia (barge-in)
    def start_barge(self):
        self.barge_pause_until = 0.0
        self.barge_ring.clear()
        self.barge_active = True
        threading.Thread(target=self.barge_loop, args=(self.played,), daemon=True, name="barge-in").start()

    def stop_barge(self):
        self.barge_active = False
        self.barge_ring.clear()

    def queue_barge_review(self, sampled, audio, heard, spoken, interrupted, played=None, previous=""):
        try:
            self.barge_reviews.put_nowait((sampled, audio, heard, spoken, interrupted, played, previous))
        except queue.Full:
            events.bus.emit("barge_review", sampled=sampled, heard=heard, spoken=spoken,
                            interrupted=interrupted, error="Kolejka prób pełna")

    def barge_score(self, client, sampled, heard, spoken, previous):
        history = [line for line in self.store.since(gate.CONTEXT_SECONDS, speech_only=True) if line.t < sampled][-6:]
        last = gate.Line(t=sampled, text=heard)
        context = ("Wigner zaczął odpowiadać na wcześniejszą wypowiedź człowieka. "
                   "Człowiek może nadal mówić do Wignera i kończyć tę samą myśl. "
                   "Mikrofon może łapać echo głośnika. "
                   f"Ostatnie zdania Wignera: {spoken or '(synteza jeszcze trwa)'}.")
        if previous:
            context += f" Poprzedni fragment z mikrofonu (może nakładać się na ostatni): {previous}"
        state = gate.build_state(history, last, now=sampled, situation=context)
        response = client.post(gate.BASAL_URL, json={"state": state, "lang": "pl",
            "questions": {"interrupt": {"type": "noul",
                "instructions": "Czy słyszany człowiek mówi teraz do Wignera i Wigner powinien oddać mu głos?",
                "criteria": {"true": "Dalszy ciąg pytania, prośby lub wyjaśnienia do Wignera, także urwany "
                                     "fragment rozpoczętej wcześniej myśli bez imienia. Także poprawka, "
                                     "nowe pytanie do Wignera lub prośba o zatrzymanie.",
                             "false": "Potakiwanie, podziękowanie, echo, szum lub rozmowa z kimś innym. "
                                      "Jeśli człowiek zwraca się do innej osoby, także gdy prosi ją o coś, "
                                      "Wigner mówi dalej."}}}})
        response.raise_for_status()
        score = float(response.json()["answers"]["interrupt"]["noul"])
        if not 0 <= score <= 1:
            raise ValueError("Niepoprawny wynik basala")
        return score

    def review_barge_loop(self):
        # Klasyfikacja i zapis próbki poza wątkami Whispera i odtwarzania.
        folder = DATA / "segments" / "wtracenia"
        with remote_compute.GateClient(self.gate_pool, timeout=5) as client:
            while True:
                sampled, audio, heard, spoken, interrupted, played, previous = self.barge_reviews.get()
                if self.transcript_privacy.test is not None or not self.can_listen or sampled < self.listening_since:
                    continue
                result = dict(sampled=sampled, heard=heard, spoken=spoken, interrupted=interrupted)
                try:
                    with self.gate_background_lock:
                        eligible = (played is not None and self.barge_active and self.played is played
                                    and not self.stop_speaking.is_set() and self.can_listen
                                    and sampled >= self.listening_since)
                        score = self.barge_score(client, sampled, heard, spoken, previous) if eligible else None
                    if score is not None:
                        directed = score >= BARGE_THRESHOLD
                        result.update(score=score, would_interrupt=directed)
                        if directed and sampled >= self.listening_since:
                            # Ustępujemy na chwilę. Kolejka audio i bieżące zadanie żyją dalej.
                            with self.generation_lock:
                                if (self.barge_active and self.played is played
                                        and sampled > self.barge_pause_until + 2.5):
                                    self.barge_pause_until = sampled + 2.5
                except (httpx.HTTPError, KeyError, TypeError, ValueError, RuntimeError) as exc:
                    result["error"] = str(exc)
                if self.transcript_privacy.active or not self.can_listen or sampled < self.listening_since:
                    continue
                try:
                    folder.mkdir(parents=True, exist_ok=True)
                    path = folder / f"barge-{time.time_ns()}.wav"
                    with wave.open(str(path), "wb") as w:
                        w.setparams((1, 2, SR, 0, "NONE", ""))
                        w.writeframes((np.clip(audio, -1, 1) * 32767).astype("<i2").tobytes())
                    result["wav"] = path.name
                    for old in sorted(folder.glob("barge-*.wav"))[:-25]:
                        old.unlink(missing_ok=True)
                except OSError as exc:
                    result["audio_error"] = str(exc)
                events.bus.emit("barge_review", **result)

    def barge_loop(self, played):
        """Sprawdza słowa-stop lokalnie, a resztę mowy przekazuje do Basala."""
        previous = ""
        stop = self.stop_speaking
        while not stop.wait(0.7) and self.barge_active and self.played is played:
            if self.transcript_privacy.test is not None:
                continue
            chunks = self.barge_ring.copy()
            if len(chunks) < 25:
                continue
            audio = np.concatenate([speech for speech, _ in chunks])
            rms = float(np.sqrt(np.mean(audio[-SR:] ** 2)))
            if rms < BARGE_MIN_RMS:
                previous = ""
                continue   # cisza — szkoda GPU
            sampled = time.time()
            spoken = " ".join(played[-2:])
            t0 = time.perf_counter()
            with self.asr_lock:
                if not self.can_listen or not self.barge_active or self.played is not played or stop.is_set():
                    continue
                segs = self.whisper.segments(audio, language="pl", quick=True)
                heard = " ".join(s.text.strip() for s in segs if s.no_speech_prob < 0.7).strip()
            if not heard or not self.can_listen or not self.barge_active or self.played is not played or stop.is_set():
                continue
            if self.transcript_privacy.test is not None or self.transcript_privacy.matches(heard):
                continue
            if any(h in heard.lower() for h in HALLUCINATIONS):   # „Dziękuję za oglądanie” z szumu
                events.bus.emit("barge_check", heard=heard, own=[], hit=None, rms=round(rms, 4), why="halucynacja Whispera")
                self.queue_barge_review(sampled, audio, heard, spoken, False)
                continue
            echo = set(norm_words(" ".join(played)))
            own = [w for w in norm_words(heard) if w not in echo]
            hit = heard if stop_command(heard) and own and not playback_echo(heard, spoken) else None
            events.bus.emit("barge_check", heard=heard, own=own, hit=hit, rms=round(rms, 4),
                            ms=round((time.perf_counter() - t0) * 1000))
            if hit:
                interrupted = self.interrupt(f"usłyszałem „{heard}” (słowo: {hit})", expected_played=played)
                self.queue_barge_review(sampled, audio, heard, spoken, interrupted)
                return
            if playback_echo(heard, spoken) or gate.courtesy_only(heard):
                self.queue_barge_review(sampled, audio, heard, spoken, False)
                continue
            self.queue_barge_review(sampled, audio, heard, spoken, False, played, previous)
            previous = heard

    def chat_interrupt(self):
        """Czat zatrzymuje też generowanie, nawet gdy głośnik czyta jeszcze poprzednią turę."""
        why = "Przerwij w czacie"
        with self.generation_lock:
            # Podczas czytania bieżącej tury oba pola wskazują ten sam Event.
            audio = self.generating_audio
            cancel_turn = audio is not None and not audio.stopped.is_set()
            self.stop_speaking.set()
            self.operator_task = None
            self.interrupted = why
            if cancel_turn:
                audio.stopped.set()
                audio.sentences.put(None)  # obudź odtwarzacz czekający na pierwsze zdanie
                self.active_session.interrupt()
            played = " ".join(self.played)
        events.bus.emit("interrupted", why=why, played=played)

    def interrupt(self, why: str, *, expected_played=None, typed=False) -> bool:
        """Natychmiast: cisza w głośniku, porzucamy resztę zdań, przerywamy Claude'a."""
        with self.generation_lock:
            if expected_played is not None:
                if self.played is not expected_played:
                    return False
                if typed and self.playing_audio is None:
                    return False
                if not typed and (not self.barge_active or not self.can_listen):
                    return False
            if self.stop_speaking.is_set():
                return False
            self.stop_speaking.set()
            played = " ".join(self.played)
            if self.playing_audio is not None and self.playing_audio is self.generating_audio:
                self.interrupted = why
                self.active_session.interrupt()
        log("✋", f"Przerwane: {why}")
        events.bus.emit("interrupted", why=why, played=played)
        return True

    def say(self, text: str, always: bool = False, chat_t: float | None = None):
        """Cały tekst naraz (np. dzwonek minutnika) — tnie na zdania i mówi jak strumień."""
        self.say_stream(split_sentences(text), always, chat_t)

    def wait_for_voice(self):
        started = None
        while self.barge_active and (remaining := self.barge_pause_until - time.time()) > 0:
            if started is None:
                started = time.monotonic()
            if self.stop_speaking.wait(remaining):
                break
        if started is not None:
            events.bus.emit("tts_pause", seconds=round(time.monotonic() - started, 3), reason="barge")

    def speak(self, sentences, on_play=lambda s: None, on_finished=lambda: None):
        """Serwer TTS (Supertonic/Chatterbox), jeśli stoi (i nie wybrano --tts sapi); inaczej Paulina z SAPI.
        Jak serwer padnie w trakcie, resztę zdań mówi SAPI."""
        it = iter(sentences)
        health = chatterbox_ok(self.http) if self.args.tts != "sapi" else None
        device = self.selected_output(output_devices()) if self.output_pref else None
        if health:
            events.bus.emit("tts_engine", engine=health.get("engine", "serwer TTS"), health=health)
            try:
                health = self.sync_voice(health)
                steps = int(self.voice_pref.get("steps") or health.get("steps") or 8)
                speak_chatterbox(it, self.http, on_play, self.stop_speaking, first_steps=min(5, steps),
                                 wait_for_voice=self.wait_for_voice, on_finished=on_finished, device=device,
                                 gain=self.voice_gain, tempo=self.phonon_speed if health.get("engine") == "phonon" else lambda: 1.0)
                return
            except Exception as e:
                log("⚠️", f"Serwer TTS padł ({e}) — resztę mówię SAPI")
                events.bus.emit("error", msg=f"serwer TTS: {e}")
        elif self.args.tts == "chatterbox":
            log("⚠️", "Serwer TTS nie odpowiada (tts_server.py) — mówię SAPI")
        events.bus.emit("tts_engine", engine="sapi", why="wybrane --tts sapi" if self.args.tts == "sapi" else "serwer TTS nie odpowiada / padł")
        for s in it:
            self.wait_for_voice()
            if self.stop_speaking.is_set():
                break
            on_play(s)
            speak_sapi(s, self.stop_speaking, device=device, volume=self.voice_volume())
            if not self.stop_speaking.is_set():
                on_finished()

    # --- lokalne narzędzia, które Claude woła tagami w odpowiedzi
    def light(self, target: str, command: str):
        """[ŚWIATŁO cel | polecenie] — Philips Hue po LAN. Błąd mówimy na głos, żeby nie było ciszy."""
        if self.hue is None:
            log("💡", f"Hue niesparowane — pomijam: {target} | {command} (python hue.py pair)")
            events.bus.emit("hue", target=target, command=command, ok=False, error="niesparowane")
            return
        t0 = time.perf_counter()
        try:
            r = self.hue.apply(target, command)
            log("💡", f"{r['target']}: {command}  ({(time.perf_counter() - t0) * 1000:.0f} ms)")
            events.bus.emit("hue", target=r["target"], command=command, state=r["state"], ok=True,
                            ms=round((time.perf_counter() - t0) * 1000))
            if (ct := getattr(self, "cur_trace", None)) is not None:
                ct.setdefault("action", ("Hue", time.time(), time.perf_counter() - t0))
        except Exception as e:
            log("💥", f"Hue: {target} | {command}: {e}")
            events.bus.emit("hue", target=target, command=command, ok=False, error=str(e))
            self.say(f"Ze światłem nie wyszło: {str(e)[:120]}")

    # --- kto mówi (speakers.py + diar_server.py)
    def speakers_on(self) -> bool:
        """Serwer diaryzacji żyje? Jak padł albo jeszcze wstaje — sprawdzamy co 30 s, bez blokowania mowy."""
        if self.speakers.ok:
            return True
        if time.time() - self.speakers_checked > 30:
            self.speakers_checked = time.time()
            if self.speakers.health():
                log("👥", f"Rozpoznawanie mówców włączone, znani: {self.speakers.roster() or 'nikt'}")
                self.emit_speakers()
                self.refresh_brain_soon("rozpoznawanie mówców — nowe zasady w prompcie")
                return True
        return False

    def add_heard(self, text: str, turns, parts, marks) -> gate.Line:
        """Wypowiedź do bufora — podzielona na mówców, jeśli diaryzacja ich rozpoznała. Zwraca linię dla
        bramki: ostatni mówca, ale z pełnym tekstem (bramka i reszta ścieżki działają jak dotąd)."""
        self.who_prefix = ""
        epoch = self.speakers.epoch
        if not turns or epoch is None:
            if turns is None and self.speakers.last_err and self.speakers_checked < time.time() - 30:
                log("👥", f"diaryzacja nie odpowiedziała ({self.speakers.last_err[:80]}) — ta wypowiedź bez mówcy")
                self.speakers_checked = time.time()
            self.heard_lines = [self.store.add(text, caption=marked_text(text, marks) if marks else None)]
            return self.heard_lines[0]
        pieces = speakers.split_by_speaker(parts, turns) or [(turns[0].slot, text)]
        now = time.time()
        lines, captions = [], []
        offset = 0
        for i, (slot, piece) in enumerate(pieces):
            local = [(p-offset, label) for p, label in marks if offset <= p <= offset + len(piece)]
            caption = marked_text(piece, local) if local else None
            captions.append(caption or piece)
            lines.append(self.store.add(piece, who=speakers.who_for(epoch, slot) if slot is not None else "mikrofon",
                                        t=now - (len(pieces) - 1 - i) * 0.001, caption=caption))
            offset += len(piece) + 1
        self.heard_lines = lines
        labels = [self.speakers.label(l.who) for l in lines]
        events.bus.emit("speaker_turns", parts=[{"who": lb, "text": caption} for lb, caption in zip(labels, captions)],
                        turns=[[round(t.start, 2), round(t.end, 2), t.slot + 1] for t in turns])
        if len(lines) == 1:
            self.who_prefix = f"[{labels[0]}] "
            return lines[0]
        self.who_prefix = "[" + " → ".join(dict.fromkeys(labels)) + "] "
        log("👥", "  |  ".join(f"{lb}: {l.text}" for lb, l in zip(labels, lines)))
        return dataclasses.replace(lines[-1], text=text)

    def speakers_prompt(self) -> str:
        return speakers.system_prompt(brain.load_profile().get("name") or "") if self.speakers.ok else ""

    def emit_speakers(self):
        events.bus.emit("speakers", enabled=self.speakers.ok, epoch=self.speakers.epoch,
                        roster={str(n): name for n, name in self.speakers.roster().items()})

    def tag_person(self, voice: int, name: str):
        if not 1 <= voice <= 8 or len(name) > 40:
            log("❓", f"Tag osoby nie do użycia: głos {voice} = {name}")
            return
        if self.speakers.roster().get(voice) == name:
            return   # już tak jest (np. mózg potwierdził w odpowiedzi to, co nadało tagowanie w tle)
        old = self.speakers.set_name(voice, name)
        if name in ("-", "?", ""):
            log("👥", f"głos {voice}: zapominam {old or 'nic'}")
        else:
            log("👥", f"głos {voice} = {name}" + (f" (było: {old})" if old and old != name else ""))
        self.emit_speakers()

    def maybe_tag_speakers(self):
        """Ktoś się przedstawił / przywitał, a w ostatnich 90 s mówią głosy bez imion => po cichu pytamy mózg,
        kto jest kim. Bramka by tego nie przepuściła („siema” to nie polecenie), a imiona mają się nadać same."""
        if not self.speakers.ok:
            return
        recent = self.store.since(90, speech_only=True)
        humans = [l for l in recent if l.who != "asystent"]
        unt = self.speakers.untagged(l.who for l in humans)
        cues = [l for l in humans if speakers.intro_cue(l.text)]
        if not unt or not cues:
            return
        key = (tuple(unt), round(cues[-1].t, 3))
        if key in self.tagged_keys or getattr(self, "tagging", False):
            return
        self.tagging = True
        threading.Thread(target=self.tag_speakers, args=(key, unt), daemon=True, name="tag-speakers").start()

    def ask_background(self, prompt: str, system: str) -> tuple[str, str, str]:
        """Jednorazowe wywołanie małego modelu do tagowania mówców: najpierw silnik,
        na którym chodzi mózg (to konto na pewno działa), potem drugi. Zwraca (odpowiedź, silnik, model)."""
        for engine in speakers.tag_engines(self.session.kind):
            model = speakers.TAG_MODEL
            if engine == "codex":   # pierwszy z listy, który to konto ma (lista z app-servera), inaczej model mózgu
                model = next((m for m in speakers.CODEX_TAG_MODELS if m in self.codex_models),
                             self.session.model if self.session.kind == "codex" else speakers.CODEX_TAG_MODEL)
            try:
                return speakers.ask_once(prompt, system, DATA, brain._clean_env(), engine=engine, model=model), engine, model
            except FileNotFoundError:
                continue
        raise FileNotFoundError("ani claude, ani codex CLI")

    def tag_speakers(self, key: tuple, unt: list[int]):
        """Osobne, jednorazowe wywołanie małego modelu obok sesji mózgu: nie bierze jej zamka (odpowiedzi
        nie czekają), nie emituje brain_* (kula nie „myśli” od samego „cześć”) i nie zjada tur sesji."""
        try:
            roster = self.speakers.roster()
            unt = [n for n in unt if n not in roster]   # mózg mógł już otagować w zwykłej odpowiedzi
            if not unt:
                self.tagged_keys.add(key)
                return
            prompt = speakers.tag_prompt(Transcript.fmt(self.store.since(90, speech_only=True)), unt, roster, brain.SILENT)
            t0 = time.perf_counter()
            raw, engine, model = self.ask_background(prompt, speakers.TAG_SYSTEM)
            tags = speakers.parse_tags(raw)
            self.tagged_keys.add(key)
            events.bus.emit("speaker_tagging", engine=engine, untagged=unt, prompt=prompt, reply=raw,
                            secs=round(time.perf_counter() - t0, 2))
            log("👥", f"w tle: kto jest kim (bez imion: {', '.join(map(str, unt))}) → "
                      f"{', '.join(f'głos {n} = {name}' for n, name in tags) or 'nie wiadomo'}  "
                      f"[{model}, {time.perf_counter() - t0:.1f} s]")
            for n, name in tags:
                if self.speakers.roster().get(n) != name:
                    self.tag_person(n, name)
        except FileNotFoundError:
            self.tagged_keys.add(key)   # bez obu CLI — imiona nada mózg w zwykłych odpowiedziach
        except Exception as e:  # noqa: BLE001
            log("💥", f"tagowanie mówców: {type(e).__name__}: {e}")
        finally:
            self.tagging = False

    def handle_tag(self, tag: str):
        """Tag z odpowiedzi Claude'a, wyłapany w locie ze strumienia (do mowy nie trafia)."""
        events.bus.emit("brain_tag", tag=tag)
        if h := re.fullmatch(r"\[\s*(?:ŚWIATŁO|SWIATLO|ŚWIATLO|SWIATŁO)\s+([^|\]]+)\|([^\]]+)\]", tag.strip(), re.I):
            threading.Thread(target=self.light, args=(h.group(1).strip(), h.group(2).strip()), daemon=True,
                             name="hue").start()
            return
        if re.match(r"\[\s*SYTUACJA\b", tag.strip(), re.I):
            s = situation.parse_tag(tag)
            if isinstance(s, str):
                log("❓", f"Tag sytuacji nie do użycia ({s}): {tag}")
                return
            self.situations.set(s)
            if s is None:
                log("🎬", "Sytuacja: koniec")
            else:
                acts = "; ".join(f"{'/'.join(a.phrases)} → {a.keys}" for a in s.actions) or "bez szybkich akcji"
                log("🎬", f"Sytuacja na {s.left_s() / 60:.0f} min: {s.text} [{acts}]")
            self.emit_situation()
            return
        if k := re.fullmatch(r"\[\s*KLAWISZ\s+([^\]]+)\]", tag.strip(), re.I):
            keys = situation.safe_keys(k.group(1).strip())
            if not keys:
                log("❓", f"Klawisz spoza bezpiecznej listy, pomijam: {tag}")
                return
            asked_at = (getattr(self, "heard", None) or (0.0, ""))[0]
            t_fast, k_fast, src = self.last_press
            if src == "fast" and k_fast == keys and t_fast >= asked_at - 0.3:
                # „…a ja poproszę następny… slajd”: mózg odpowiada na pierwszą połowę, a podgląd już
                # przełączył na drugiej — bez tego slajd przeskakiwał o dwa
                log("⌨️", f"Klawisz od mózgu {keys} pominięty — szybka akcja już to zrobiła {time.time() - t_fast:.1f} s temu")
                return
            t0 = time.perf_counter()
            try:
                import pc_tools
                pc_tools.press(keys)
                self.last_press = (time.time(), keys, "brain")
                log("⌨️", f"Klawisz od mózgu: {keys} ({(time.perf_counter() - t0) * 1000:.0f} ms)")
                self.store.add(f"(wcisnąłem {keys})", who="asystent")
                if (ct := getattr(self, "cur_trace", None)) is not None:
                    ct.setdefault("action", ("klawisze", time.time(), time.perf_counter() - t0))
            except Exception as e:  # noqa: BLE001
                log("💥", f"klawisz {keys}: {e}")
            return
        if op := re.fullmatch(r"\[\s*STERUJ\s+([^\]]+)\]", tag.strip(), re.I):
            if self.operating:
                log("🖱️", "Operator chciał zlecić kolejnego operatora — pomijam")
            else:
                self.operator_task = op.group(1).strip()
                log("🖱️", f"Zadanie dla operatora pulpitu: {self.operator_task}")
            return
        if o := re.fullmatch(r"\[\s*OSOBA\s+(?:g[łl]os\s*)?(\d+)\s*=\s*([^\]]*)\]", tag.strip(), re.I):
            self.tag_person(int(o.group(1)), o.group(2).strip())
            return
        m = re.fullmatch(r"\[MINUTNIK\s+(\d+)\s*\|\s*([^\]]*)\]", tag.strip())
        if not m:
            log("❓", f"Nieznany tag od Claude'a: {tag}")
            return
        self.start_timer(int(m.group(1)), m.group(2).strip())

    # --- operator: mocniejszy model przejmuje pulpit (mysz, klawiatura, zrzuty)
    def operator_model(self, kind: str) -> str:
        """Model operatora pulpitu. `operator_separate` = false (ptaszek w preferencjach): ten sam co w rozmowie."""
        if not load_settings().get("operator_separate", True):
            return self.session.model
        want = (load_settings().get("operator") or {}).get(kind)
        if want:
            return want
        if kind == "claude":
            return brain.OPERATOR_MODELS["claude"]
        sols = [m for m in self.codex_models if "sol" in m]
        return sols[0] if sols else self.session.model

    def operate(self, task: str, turn: UserTurn):
        kind = self.session.kind
        model = self.operator_model(kind)
        log("🖱️", f"Operator ({kind} / {model}) przejmuje pulpit: {task}")
        events.bus.emit("operator_start", task=task, brain=kind, model=model)
        for f in ("takeover_stop", "takeover.json"):
            (DATA / f).unlink(missing_ok=True)
        sess = self._new_session(kind, model, "medium", False)
        sess.extra_system = brain.OPERATOR_PROMPT
        recent = Transcript.fmt(self.store.recent_messages(brain.RECENT_MESSAGES))
        prompt = (f"Teraz jest {datetime.now():%A %d.%m.%Y %H:%M}.\n\nOstatnia część rozmowy:\n{recent}\n\n"
                  f"{self.turn_source(turn)}\nZADANIE DO WYKONANIA NA PULPICIE: {task}\nZacznij od look_at_screen(what=\"screen\").")
        self.operating = True
        t0 = time.time()
        try:
            self.answer_streaming(0, session=sess, prompt=prompt)
        finally:
            self.operating = False
            sess.stop()
            events.bus.emit("operator_end", task=task, secs=round(time.time() - t0, 1), interrupted=bool(self.interrupted))

    def shutdown(self):
        """„Zakończ” z traya widgetu: ubija cały stos Wignera i kończy asystenta.

        Własne dzieci (mózg Claude/Codex, pc_tools, nakładka sterowania) plus serwer głosu,
        serwer mówców i bramkę basal-serve — te rozpoznajemy po linii poleceń / katalogu, nic obcego.
        Ollamy nie ruszamy (to ogólna usługa)."""
        log("👋", "Zakończ z traya — zamykam cały stos")
        self.gate_pool.configure(False)
        if isinstance(self.whisper, remote_whisper.RoutedWhisper):
            self.whisper.close()
        self.interjections.cancel()
        events.bus.emit("status", msg="zamykam")
        try:
            import psutil
            me = psutil.Process()
            root = Path(__file__).resolve().parent
            victims = {p.pid: p for p in me.children(recursive=True)}

            # serwery szukamy po portach (przeglądanie wszystkich procesów w systemie trwa ~7 s),
            # potem w górę przez launchery venv (basal-serve.exe → python.exe → python3.12)
            servers = {8000: "basal-serve", int(TTS_URL.rsplit(":", 1)[1]): "tts_server.py",
                       int(speakers.DIAR_URL.rsplit(":", 1)[1]): "diar_server.py"}
            for c in psutil.net_connections("tcp"):
                key = servers.get(c.laddr.port) if c.status == psutil.CONN_LISTEN and c.pid else None
                if not key:
                    continue
                try:
                    p = psutil.Process(c.pid)
                    while p is not None and p.pid not in victims and is_wigner_server(p, key, root):
                        victims[p.pid] = p
                        victims.update({x.pid: x for x in p.children(recursive=True)})
                        p = p.parent()
                except (psutil.Error, OSError):
                    pass
            victims.pop(me.pid, None)
            for p in victims.values():
                try:
                    p.kill()
                except psutil.Error:
                    pass
            psutil.wait_procs(list(victims.values()), timeout=3)
            log("👋", f"Ubite: {len(victims)} procesów. Nara.")
        except Exception as e:  # noqa: BLE001 — i tak wychodzimy
            log("⚠️", f"sprzątanie przy zamykaniu: {type(e).__name__}: {e}")
        sys.stdout.flush()
        os._exit(0)

    def stop_takeover(self, why: str):
        """Człowiek kliknął albo wcisnął Esc w trakcie sterowania — stop natychmiast."""
        log("🛑", f"Sterowanie zatrzymane przez człowieka ({why})")
        self.operator_task = None
        self.interrupted = self.interrupted or f"człowiek zatrzymał sterowanie ({why})"
        self.stop_speaking.set()
        getattr(self, "active_session", self.session).interrupt()
        events.bus.emit("interrupted", why=f"stop sterowania: {why}", played=" ".join(self.played))

    # --- strażnicy słów i stałe zlecenia (standing.py; data/watchers.json i data/orders.json piszą też narzędzia mózgu)
    def refresh_watchers(self):
        with self.watchers_lock:
            revision = []
            for path in (standing.WATCHERS, standing.ORDERS):
                try:
                    revision.append(path.stat().st_mtime_ns)
                except FileNotFoundError:
                    revision.append(None)
            if revision != self.watchers_mtime:
                items = standing.load_watchers()
                active = []
                for item in items:
                    if item.get("enabled", True):
                        try:
                            pat = item["pattern"]
                            active.append((item, None if pat == standing.BURP_PATTERN else standing.compile_pattern(pat)))
                        except ValueError as e:
                            log("❓", f"Strażnik {item.get('name')}: {e}")
                self.watchers = active
                self.watchers_mtime = revision
                events.bus.emit("watchers", items=[{**w, "enabled": w.get("enabled", True)} for w in items],
                                orders=standing.load_orders())
            return self.watchers

    def watch_heard(self, lines: list[gate.Line]):
        """Każda usłyszana linia, PRZED bramką: trafienia strażników = wiersze w plikach (zapis w tle)."""
        try:
            for w, pat in self.refresh_watchers():
                if pat is None:
                    continue
                rows = []
                for line in lines:
                    who = self.speakers.name_of(line.who) or self.speakers.label(line.who)
                    rows += [standing.watcher_row(w["columns"], line.t, word, line.text, who)
                             for word in standing.matches(pat, line.text)]
                if rows:
                    log("👂", f"{w['name']}: {', '.join(r[w['columns'].index('slowo')] if 'slowo' in w['columns'] else '?' for r in rows)}")
                    events.bus.emit("watch_hit", name=w["name"], file=w["file"], rows=rows)
                    self.writer.put(w["file"], [standing.COLUMNS[c] for c in w["columns"]], rows)
        except Exception as e:  # noqa: BLE001 — strażnik nigdy nie psuje słuchania
            log("💥", f"Strażnicy: {type(e).__name__}: {e}")

    def _orders_loop(self):
        """Raporty wykonuj kolejno w tym wątku, bez zajmowania kolejki rozmowy."""
        while True:
            time.sleep(15)
            try:
                now = time.time()
                for o in standing.load_orders():
                    if o.get("enabled", True) and o["next_t"] <= now:
                        self.run_order(o)
                        break
            except Exception as e:  # noqa: BLE001
                log("💥", f"Stałe zlecenia: {e}")

    def run_order(self, o: dict):
        if o not in standing.load_orders():
            return  # użytkownik mógł zmienić lub usunąć zlecenie
        now = time.time()
        erased_at = self.transcript_erased_at
        boundary = o["last_t"]
        lines = self.store.since(24 * 3600, after=boundary)
        if not any(l.who not in ("asystent", Transcript.SOUND) for l in lines):
            standing.finish_order(o, next_t=now + o["every_min"] * 60)
            return
        upto = lines[-1].t
        try:
            t0 = time.perf_counter()
            main = self.session
            engine, model = main.kind, main.model
            sit = self.situations.get()
            columns = standing.order_columns(o)
            earlier = []
            if o.get("context_min"):
                # Po długiej ciszy nie doklejaj rozmowy sprzed wielu godzin.
                start = max(lines[0].t - o["context_min"] * 60, o.get("context_since", 0))
                if start < boundary:
                    earlier = self.store.since(24 * 3600, after=start, through=boundary)
            previous = standing.report_context(o, columns)
            prompt = standing.order_prompt(o, Transcript.fmt(lines), columns, sit.describe() if sit else None,
                                           earlier=Transcript.fmt(earlier), previous=previous)
            # Osobny proces na przebieg: raport nie dziedziczy rozmowy ani wyników innych zleceń.
            thinking = o.get("thinking", main.thinking)
            session = self._new_session(engine, model, main.effort, thinking)

            def order_event(kind, data):
                if kind in ("tool_call", "tool_result"):
                    events.bus.emit("order_tool", order_id=o["id"], event=kind, tool=data.get("tool"))

            session.on_event = order_event
            cancel = threading.Event()
            with self.store.lock:
                if erased_at != self.transcript_erased_at:
                    return
                self.order_active = session, cancel
            try:
                result = session.ask_stream(prompt, lambda _: None, cancelled=cancel)
            finally:
                with self.store.lock:
                    self.order_active = None
                session.stop()
            if cancel.is_set():
                return
            if result["is_error"]:
                raise RuntimeError(f"Tura zlecenia: {result['subtype']}")
            raw = result["text"]
            columns, rows = standing.order_output(o, raw, columns)
            layout = {"columns": columns} if columns and rows else {}
            with self.store.lock:
                if erased_at != self.transcript_erased_at:
                    return
                if not standing.finish_order(o, last_t=upto, next_t=now + o["every_min"] * 60,
                                             runs=o.get("runs", 0) + 1, rows=o.get("rows", 0) + len(rows), **layout):
                    return
                events.bus.emit("standing_order", id=o["id"], name=o["name"], engine=engine, model=model, thinking=thinking,
                                context_lines=len(earlier), previous_entry=bool(previous), prompt=prompt, reply=raw,
                                rows=len(rows), secs=round(time.perf_counter() - t0, 2))
                log("📋", f"Zlecenie „{o['name']}”: {len(lines)} linii → {len(rows)} wpisów [{model}, {time.perf_counter() - t0:.1f} s]")
                self.writer.put(o["file"], columns, rows, notify=o.get("notify", True))
        except Exception as e:  # noqa: BLE001 — znacznik zostaje, ten sam kawałek pójdzie za minutę
            if erased_at != self.transcript_erased_at:
                return
            log("💥", f"Zlecenie „{o['name']}”: {type(e).__name__}: {str(e)[:200]}")
            standing.finish_order(o, next_t=now + 60)

    # --- przypomnienia (data/reminders.json — piszą też narzędzia mózgu)
    MISSED_S = 120   # spóźnione bardziej niż o tyle = „przegapione” (asystent był wyłączony)

    def emit_reminders(self):
        events.bus.emit("reminders", items=[{**r, "label": reminders.describe(r)} for r in reminders.load()])

    def _announce_result(self, spoken, message):
        with self.busy:
            line = self.store.add(message, who="asystent")
            self.say(spoken, chat_t=line.t)

    def _video_results_loop(self):
        while True:
            try:
                gemini_video.deliver_results(self._announce_result)
            except Exception as e:
                log("💥", f"Wynik filmu Gemini: {e}")
            time.sleep(3)

    def _agent_results_loop(self):
        while True:
            try:
                agent_sessions.deliver_results(self._announce_result)
            except Exception as e:
                log("💥", f"Obserwacja sesji: {e}")
            time.sleep(8)

    def _fire_reminder(self, r: dict, late_s: float):
        what = r["text"]
        if late_s > self.MISSED_S:
            when = time.strftime("%H:%M", time.localtime(r["due"]))
            if time.localtime(r["due"]).tm_yday != time.localtime().tm_yday:
                when = time.strftime("%d.%m o %H:%M", time.localtime(r["due"]))
            msg = f"Przegapione przypomnienie z {when}: {what}."
        elif r.get("kind") == "minutnik":
            msg = f"Minutnik: {what}. Czas minął."
        else:
            msg = f"Przypomnienie: {what}."
        log("⏰", msg)
        events.bus.emit("timer_ring", what=what, id=r["id"], kind=r.get("kind"), late_s=round(late_s))
        line = self.store.add(msg, who="asystent")
        self.say(msg, always=True, chat_t=line.t)   # przypomnienie mówi zawsze, też przy wyłączonym głosie

    def _reminder_loop(self):
        """Co sekundę: co już wybiło — powiedz i usuń (albo przesuń powtarzane). Zmiany pliku → UI."""
        mtime = None
        while True:
            try:
                self.refresh_watchers()
                m = reminders.FILE.stat().st_mtime if reminders.FILE.exists() else 0
                if m != mtime:
                    mtime = m
                    self.emit_reminders()
                now = time.time()
                due = [r for r in reminders.load() if r["due"] <= now]
                if due:
                    ids = {r["id"] for r in due}
                    keep = [r for r in reminders.load() if r["id"] not in ids]   # świeży odczyt tuż przed zapisem
                    for r in due:
                        if (nxt := reminders.next_due(r)) is not None:
                            keep.append({**r, "due": round(nxt, 1)})
                    reminders.save(keep)
                    for r in due:
                        self._fire_reminder(r, now - r["due"])
            except Exception as e:
                log("💥", f"Przypomnienia: {e}")
            time.sleep(1)

    # --- własne serwery MCP
    def emit_mcp(self, status: dict | None = None):
        if status is not None:
            self.mcp_status = status
        st = {x["name"]: x.get("status") for x in (self.mcp_status or {}).get("servers") or []}
        tools = (self.mcp_status or {}).get("tools") or []
        servers = [{"name": "pc", "builtin": True, "enabled": brain.PC_TOOLS, "status": st.get("pc"),
                    "description": "narzędzia Wignera (komputer, przypomnienia, ekran)",
                    "tools": sum(1 for t in tools if t.startswith("mcp__pc__"))}]
        for n, c in brain.user_mcp_servers().items():
            if n == "pc" or not isinstance(c, dict):
                continue
            servers.append({"name": n, "builtin": False, "enabled": not c.get("disabled"), "status": st.get(n),
                            "description": c.get("description") or c.get("url") or " ".join([c.get("command", "")] + list(c.get("args") or [])),
                            "tools": sum(1 for t in tools if t.startswith(f"mcp__{n}__")), **integrations.to_ui(n, c)})
        events.bus.emit("mcp", servers=servers, brain=(self.mcp_status or {}).get("brain"))

    # --- Philips Hue z okna preferencji: wyszukaj mostek, sparuj przyciskiem, usuń
    def emit_hue(self, **state):
        if state:
            self.hue_state = state
        h = self.hue
        info = {"paired": h is not None, "ip": h.ip if h else None,
                "lights": len(h.lights) if h else 0, "rooms": [g["name"] for g in h.groups.values()] if h else []}
        events.bus.emit("hue_state", **info, **self.hue_state)

    def hue_discover(self):
        import hue as hue_mod
        self.emit_hue(state="searching")
        try:
            found = hue_mod.discover()
        except Exception as e:
            found, err = [], str(e)
        else:
            err = ""
        if found:
            ip, c = found[0]
            self.emit_hue(state="found", found_ip=ip, msg=c.get("name") or "mostek Hue")
        else:
            self.emit_hue(state="error", msg=err or "nie znalazłem mostka w tej sieci")

    def hue_pair(self, ip: str):
        import hue as hue_mod
        self.emit_hue(state="waiting", found_ip=ip, msg="naciśnij przycisk na mostku")
        try:
            user = hue_mod.pair(ip, wait_s=40)
            c = hue_mod.probe(ip) or {}
            hue_mod.save_hue({"ip": ip, "user": user, "bridge_id": c.get("bridgeid")})
            self.hue = hue_mod.Hue(ip, user).refresh()
            log("💡", f"Hue sparowane z UI: {len(self.hue.lights)} lamp")
            self.emit_hue(state="paired")
            threading.Thread(target=self.session._refresh, daemon=True, name="hue-refresh").start()   # nowy opis domu w prompcie
        except Exception as e:
            self.emit_hue(state="error", found_ip=ip, msg=str(e))

    def hue_remove(self):
        st = load_settings()
        st.pop("hue", None)
        SETTINGS.write_text(json.dumps(st, ensure_ascii=False, indent=2), encoding="utf-8")
        self.hue = None
        log("💡", "Hue odłączone")
        self.emit_hue(state="idle")
        threading.Thread(target=self.session._refresh, daemon=True, name="hue-refresh").start()

    def _reload_brain(self):
        self.mcp_status = None
        self.emit_mcp()
        s = self.session
        self.set_brain(s.kind, s.model, getattr(s, "effort", None), s.thinking)

    def on_brain_event(self, kind: str, data: dict):
        if kind in ("tool_call", "tool_result"):
            with self.generation_lock:
                if audio := self.generating_audio:
                    if kind == "tool_call":
                        safe = data.get("tool") in ("Read", "Grep", "Glob", "WebSearch", "WebFetch",
                                                     "mcp__pc__search_memory", "mcp__pc__find_files",
                                                     "mcp__pc__agent_list", "mcp__pc__agent_read")
                        audio.reading = safe and (not audio.pending_tools or audio.reading)
                        audio.pending_tools += 1
                    else:
                        audio.pending_tools = max(0, audio.pending_tools - 1)
                        if not audio.pending_tools:
                            audio.reading = False
        if kind == "mcp_status":
            if data == self.mcp_status:   # Claude zgłasza stan przy każdej turze — logujemy tylko zmiany
                return
            events.bus.emit(kind, **data)
            self.emit_mcp(data)
            return
        events.bus.emit(kind, **data)

    # --- źródła audio
    def emit_listening(self):
        events.bus.emit("listening_config", enabled=self.listening, switchable=not self.args.wav)

    def apply_listening(self, enabled: bool):
        """Zmiana wykonywana w pętli audio, pomiędzy segmentami."""
        try:
            with self.mic_lock:
                if enabled == self.listening:
                    if enabled:
                        self.pause_requested.clear()
                    return
                if enabled:
                    model = self.load_speech_model()
                    self._open_mic(self.device)
                    self.whisper = model
                    self.gate_at = 0.0
                    self.listening_since = time.time()
                    self.listening = True
                    self.pause_requested.clear()
                else:
                    self.listening = False
                    self.stop_barge()
                    old, self.stream = self.stream, None
                    self.mic_pipeline = None
                    if old is not None:
                        try:
                            old.close()
                        except Exception as exc:
                            log("⚠️", f"Zamykanie mikrofonu: {exc}")
                    with self.asr_lock:
                        eng, self.whisper = self.whisper, None
                    if eng is not None:
                        eng.close()   # Cohere to osobny proces — bez tego trzymałby VRAM
                    while True:
                        try:
                            self.dictation_jobs.get_nowait()
                        except queue.Empty:
                            break
                        self.dictation_jobs.task_done()
                    events.bus.emit("vad", active=False)
                    events.bus.emit("chat_mic", armed=False)
                    events.bus.emit("level", rms=0.0, peak=0.0, muted=False)
            save_settings(listening=enabled)
            self.gate_pool.configure(self.gate_pool.enabled, enabled)
            log("🎙️" if enabled else "🔇", "Nasłuch włączony" if enabled else "Nasłuch wyłączony")
            if not enabled:
                with self.gate_background_lock:
                    if gate.unload_ollama_model(self.gate_http):
                        log("🧠", "Model bramki wyładowany z Ollamy")
        except (Exception, SystemExit) as exc:
            events.bus.emit("error", msg=f"Zmiana nasłuchu: {exc}")
        finally:
            self.emit_listening()

    def _open_mic(self, device: int | None):
        """Otwiera nowy strumień, a dopiero potem zamyka stary — jak nowy nie wstanie, stary dalej gra."""
        import sounddevice as sd

        info = sd.query_devices(device, "input")
        rate = int(info["default_samplerate"])
        channels = min(2, info["max_input_channels"])
        pipeline = MicPipeline(rate, self.mic_settings)

        def cb(indata, frames, t, status):
            if not self.can_listen:
                return
            captured = time.time()
            played = self.played
            reference = (played, len(played)) if self.barge_active or captured < self.echo_until else None
            self.audio_q.put((pipeline, indata.copy(), reference, captured < self.mute_until))

        with self.mic_lock:
            new = sd.InputStream(device=device, channels=channels, samplerate=rate, blocksize=0,
                                 dtype="float32", callback=cb)
            try:
                new.start()
            except Exception:
                new.close()
                raise
            old, self.stream = self.stream, new
            self.device = device
            self.mic_pipeline = pipeline
        log("🎙️", f'{info["name"]} / {sd.query_hostapis(info["hostapi"])["name"]}, {rate} Hz, {channels} kanały')
        if old is not None:
            old.stop()
            old.close()

    def selected_output(self, devices):
        pref = self.output_pref
        return next((d for d in devices if pref == {"name": d["name"], "host": d["host"]}), None)

    def emit_devices(self):
        outputs = output_devices()
        selected = self.selected_output(outputs)
        events.bus.emit("devices", devices=input_devices(), current=self.device, outputs=outputs,
                        current_output=selected["index"] if selected else None, switchable=not self.args.wav,
                        processing=dataclasses.asdict(self.mic_settings))

    def set_device(self, device: int | None):
        if self.args.wav:
            raise RuntimeError("tryb --wav: nie ma mikrofonu do przełączenia")
        with self.mic_lock:
            if self.listening:
                self._open_mic(device)
            else:
                self.device = device
            info = next((d for d in input_devices() if d["index"] == device), {})
            log("🎙️", f"Mikrofon: [{device}] {info.get('name', 'domyślny systemowy')}")
            save_settings(device=device, device_name=info.get("name"), device_host=info.get("host"))
        self.emit_devices()

    def run_mic(self):
        with self.mic_lock:
            if self.can_listen:
                self._open_mic(self.device)
        self.emit_devices()
        log("👂", "Słucham... (Ctrl+C kończy)" if self.can_listen else "Nasłuch wyłączony. Czat działa.")
        try:
            self.segmenter()
        finally:
            if self.stream is not None:
                self.stream.close()

    # --- mózg: Claude albo Codex, przełączany w locie
    def _new_session(self, kind: str, model: str | None, effort: str | None, thinking: bool = False):
        session = brain.make_session(kind, DATA, self.on_brain_event, model, effort, thinking)
        if isinstance(session, brain.Session):
            session.permission_activity = lambda: time.monotonic() if self.perm_pending else self.perm_resolved_at
        return session

    def brain_label(self) -> str:
        s = self.session
        return (f"{s.kind} / {s.model}" + (f" / {s.effort}" if getattr(s, "effort", None) else "")
                + (" / myślenie" if s.thinking else " / bez myślenia"))

    # --- głos: wybór, tempo, jakość (Supertonic) — zapisywane, przywracane po restarcie serwera TTS
    def sync_voice(self, health: dict | None) -> dict | None:
        """Jeśli serwer TTS ma inne ustawienia niż wybrane przez usera (np. po restarcie) — wyrównaj."""
        if not health or not health.get("voices") or not self.voice_pref:
            return health
        # głośność gramy sami (mnożnik próbek) — serwer TTS jej nie zna
        if health.get("engine") == "phonon":
            name = self.voice_pref.get("phonon_style")
            if name not in health["voices"]:
                return health
            want = {"style": name}
        else:
            want = {k: self.voice_pref[k] for k in ("style", "speed", "steps") if self.voice_pref.get(k) is not None}
        have = {"style": health.get("voice"), "speed": health.get("speed"), "steps": health.get("steps")}
        if all(have.get(k) == v for k, v in want.items()):
            return health
        try:
            r = self.http.post(f"{TTS_URL}/voice", json=want, timeout=3)
            if r.status_code == 200:
                return r.json()
            events.bus.emit("error", msg=f"głos: {r.json().get('error')}")
        except (httpx.HTTPError, ValueError) as e:
            events.bus.emit("error", msg=f"głos: {e}")
        return health

    def emit_remote(self):
        eng = getattr(self, "whisper", None)
        tunnel = getattr(eng, "tunnel", None)
        events.bus.emit("remote_config", **self.gate_pool.status(), whisper=self.whisper_host,
                        remote_asr_model=self.remote_asr_model,
                        whisper_ready=bool(tunnel and tunnel.url and tunnel.host == self.whisper_host
                                           and tunnel.model == self.remote_asr_model),
                        whisper_active=isinstance(eng, remote_whisper.RoutedWhisper))

    def emit_voice(self, health: dict | None = None):
        h = health if health is not None else chatterbox_ok(self.http)
        p = self.voice_pref
        events.bus.emit("voice_config", engine=(h or {}).get("engine", "sapi"), available=bool(h and h.get("voices")),
                        engines=(h or {}).get("engines", []) if self.args.tts != "sapi" else [],
                        loading=(h or {}).get("loading"), engine_error=(h or {}).get("engine_error"),
                        voices=(h or {}).get("voices") or [], voice=(h or {}).get("voice") or p.get("style"),
                        speed=self.phonon_speed() if (h or {}).get("engine") == "phonon" else (
                            (h or {}).get("speed") or p.get("speed") or 1.05),
                        steps=(h or {}).get("steps") or p.get("steps") or 8, volume=self.voice_volume())

    def _audio_watch(self):
        last = None
        while True:
            try:
                data = remote_audio.config()
                try:
                    r = self.http.get(f"{speakers.DIAR_URL}/health", timeout=1)
                    diar = r.json() if r.status_code == 200 else None
                except (httpx.HTTPError, ValueError):
                    diar = None
                voice = chatterbox_ok(self.http)
                inactive = self.args.no_tts or self.args.tts == "sapi" or (voice and voice.get("engine") != "phonon")
                state = dict(hosts=data["hosts"], diar=remote_audio.status(data.get("diar"), diar),
                             phonon=remote_audio.status(data.get("phonon"), voice, inactive))
                if state != last:
                    events.bus.emit("audio_config", **state)
                    last = state
            except (OSError, ValueError) as exc:
                if last != str(exc):
                    events.bus.emit("error", msg=f"Konfiguracja audio: {exc}")
                    last = str(exc)
            self.audio_refresh.wait(2)
            self.audio_refresh.clear()

    def _voice_watch(self):
        """Serwer TTS żyje osobno — co 10 s sprawdzamy, czy wstał / się zrestartował, i wyrównujemy głos."""
        last = None
        while True:
            h = self.sync_voice(chatterbox_ok(self.http))
            key = json.dumps(h, sort_keys=True) if h else None
            if key != last:
                self.emit_voice(h)
                last = key
            if self.voice_refresh.wait(1 if h and h.get("loading") else 10):
                self.voice_refresh.clear()
                last = object()

    def phonon_speed(self) -> float:
        return max(0.7, min(2.0, float(self.voice_pref.get("phonon_speed") or 1.0)))

    def voice_volume(self) -> int:
        """Głośność mowy asystenta w procentach (0–100), domyślnie 100."""
        v = self.voice_pref.get("volume")
        return 100 if v is None else max(0, min(100, int(v)))

    def voice_gain(self) -> float:
        return self.voice_volume() / 100.0

    def set_voice(self, style: str | None, speed: float | None, steps: int | None, volume: int | None = None):
        health = chatterbox_ok(self.http)
        if style is not None:
            if not health or style not in health.get("voices", []):
                raise ValueError("Wybrany głos jest niedostępny w aktywnym syntezatorze")
            key = "phonon_style" if health["engine"] == "phonon" else "style"
            self.voice_pref[key] = str(style)
        if speed is not None:
            if not health or health.get("engine") not in ("phonon", "supertonic"):
                raise ValueError("Brak aktywnego syntezatora z regulacją tempa")
            if not 0.7 <= float(speed) <= 2.0:
                raise ValueError("Tempo mowy musi być w zakresie 0,7–2,0")
            key = "phonon_speed" if health["engine"] == "phonon" else "speed"
            self.voice_pref[key] = round(float(speed), 2)
        if steps is not None:
            self.voice_pref["steps"] = int(steps)
        if volume is not None:
            self.voice_pref["volume"] = max(0, min(100, int(volume)))
        save_settings(voice=self.voice_pref)
        h = self.sync_voice(health)
        log("🗣️", f"Głos: {self.voice_pref}")
        self.emit_voice(h)

    def emit_brain(self):
        s = self.session
        events.bus.emit("brain_config", brain=s.kind, model=s.model, effort=getattr(s, "effort", None), thinking=s.thinking,
                        options={"claude": brain.CLAUDE_MODELS, "codex": self.codex_models or ["gpt-6-luna"]},
                        efforts={"claude": [], "codex": brain.CODEX_EFFORTS})
        self.emit_operator()

    def emit_operator(self):
        """Ustawienie operatora dla bieżącego mózgu (zmienia się razem z Claude ↔ Codex)."""
        kind = self.session.kind
        separate = bool(load_settings().get("operator_separate", True))
        events.bus.emit("operator_config", separate=separate, brain=kind,
                         model=self.operator_model(kind) if separate else self.session.model)

    def _fetch_codex_models(self):
        try:
            self.codex_models = brain.codex_models()
        except Exception as e:   # brak Codexa / niezalogowany — wybór i tak zostaje Claude
            events.bus.emit("log", icon="ℹ️", msg=f"Codex niedostępny: {e}")
        self.emit_brain()

    def set_brain(self, kind: str, model: str | None, effort: str | None, thinking: bool | None = None):
        if kind not in ("claude", "codex"):
            raise ValueError(f"nieznany mózg: {kind}")
        options = brain.CLAUDE_MODELS if kind == "claude" else (self.codex_models or [model or "gpt-6-luna"])
        if model and model not in options:
            raise ValueError(f"model {model} niedostępny dla {kind}; są: {', '.join(options)}")
        if kind == "codex" and effort and effort not in brain.CODEX_EFFORTS:
            raise ValueError(f"effort {effort}? są: {', '.join(brain.CODEX_EFFORTS)}")
        if thinking is None:
            thinking = self.session.thinking
        new = self._new_session(kind, model, effort, thinking)
        old, self.session = self.session, new
        new.warm()   # rozgrzewka w tle; trwająca odpowiedź dokończy się na starym mózgu
        threading.Thread(target=lambda: (self.busy.acquire(), self.busy.release(), old.stop()), daemon=True).start()
        save_settings(brain=kind, model=new.model, effort=getattr(new, "effort", None), thinking=thinking)
        log("🧠", f"Mózg: {self.brain_label()}")
        self.emit_brain()

    # --- komendy z UI (wątek szyny zdarzeń)
    def on_command(self, cmd: dict):
        c = cmd.get("cmd")
        if c == "list_devices":
            self.emit_devices()
        elif c == "set_output_device":
            index = cmd["index"]
            pref = None
            if index is not None:
                device = next((d for d in output_devices() if d["index"] == index), None)
                if device is None:
                    self.emit_devices()
                    raise ValueError("Wybrane wyjście audio jest niedostępne")
                pref = {"name": device["name"], "host": device["host"]}
            save_settings(output_device=pref)
            self.output_pref = pref
            self.emit_devices()
        elif c == "set_tts_engine":
            payload = {"engine": cmd["engine"]}
            if cmd.get("token"):
                payload["token"] = cmd["token"]
            r = self.http.post(f"{TTS_URL}/engine", json=payload, timeout=3)
            r.raise_for_status()
            self.emit_voice(r.json())
            self.voice_refresh.set()
        elif c == "set_voice":
            self.set_voice(cmd.get("voice"), cmd.get("speed"), cmd.get("steps"), cmd.get("volume"))
        elif c == "preview_voice":
            sample = f"Cześć, jestem {gate.ASSISTANT_NAME}. Tak teraz brzmię — szybko, wyraźnie i po polsku."
            threading.Thread(target=self.say, args=(sample, True), daemon=True, name="preview").start()   # odsłuch: zawsze
        elif c == "save_integration":
            name = integrations.save(cmd)
            log("🔌", f"Integracja zapisana: {name} — nowa sesja mózgu")
            self._reload_brain()
        elif c == "remove_integration":
            integrations.remove(str(cmd.get("name", "")))
            log("🔌", f"Integracja usunięta: {cmd.get('name')}")
            self._reload_brain()
        elif c == "hue_discover":
            threading.Thread(target=self.hue_discover, daemon=True, name="hue-discover").start()
        elif c == "hue_pair":
            threading.Thread(target=self.hue_pair, args=(str(cmd.get("ip", "")),), daemon=True, name="hue-pair").start()
        elif c == "hue_remove":
            self.hue_remove()
        elif c == "stop_takeover":
            self.stop_takeover(str(cmd.get("why") or "?"))
        elif c == "shutdown":
            try:
                self.shutdown()
            finally:
                os._exit(0)   # cokolwiek się wywali po drodze — „Zakończ” ma zakończyć
        elif c == "add_reminder":
            text = str(cmd.get("text", "")).strip()
            if not text:
                raise ValueError("pusta treść przypomnienia")
            r = reminders.add(text, reminders.parse_when(cmd.get("at"), cmd.get("in_minutes")), str(cmd.get("repeat") or "none"))
            log("⏰", f"Nowe przypomnienie z UI: {reminders.describe(r)}")
            self.emit_reminders()
        elif c == "clear_situation":
            self.situations.set(None)
            log("🎬", "Sytuacja: wyczyszczona z widgetu")
            self.emit_situation()
        elif c == "remove_reminder":
            gone = reminders.remove(str(cmd.get("id", "")))
            log("🗑️", f"Usunięto przypomnienie: {', '.join(r['text'] for r in gone) or 'nic'}")
            self.emit_reminders()
        elif c == "set_mcp":
            name, on = str(cmd.get("name", "")), bool(cmd.get("enabled"))
            brain.set_user_mcp_enabled(name, on)
            log("🔌", f"MCP {name}: {'włączony' if on else 'wyłączony'} — nowa sesja mózgu")
            self.mcp_status = None
            self.emit_mcp()
            s = self.session
            self.set_brain(s.kind, s.model, getattr(s, "effort", None), s.thinking)
        elif c == "reload_mcp":
            self.mcp_status = None
            self.emit_mcp()
            s = self.session
            self.set_brain(s.kind, s.model, getattr(s, "effort", None), s.thinking)
        elif c == "set_brain":
            self.set_brain(str(cmd.get("brain") or "claude"), cmd.get("model"), cmd.get("effort"), cmd.get("thinking"))
        elif c == "set_order_notifications":
            standing.set_order_notifications(cmd["id"], cmd["enabled"])
            self.refresh_watchers()
        elif c in ("set_task_enabled", "edit_task", "remove_task"):
            standing.manage_task(cmd)
            self.refresh_watchers()
        elif c == "set_watcher_enabled":
            standing.set_watcher_enabled(cmd["id"], cmd["enabled"])
            self.refresh_watchers()
        elif c == "set_mic_processing":
            settings = MicSettings(**cmd["processing"])
            save_settings(mic_processing=dataclasses.asdict(settings))
            self.mic_settings = settings
            self.emit_devices()
        elif c == "set_device":
            try:
                self.set_device(cmd.get("index"))
            except Exception as e:
                log("💥", f"Nie przełączyłem mikrofonu: {e}")
                events.bus.emit("error", msg=f"mikrofon: {e}")
                self.emit_devices()   # UI wraca do faktycznego stanu
        elif c == "set_profile":
            p = brain.save_profile(**{k: v for k, v in cmd.items() if k != "cmd"})
            how = ", ".join(f"{k}={p[k]}" for k in brain.PROFILE_CHOICES if p[k]) or "domyślny styl"
            log("🪪", f"Profil: {how}; o mnie {len(p['about'])} zn., instrukcje {len(p['style'])} zn.")
            events.bus.emit("profile", **p)
            self.refresh_brain_soon("profil")
        elif c == "set_situation":
            old = self.situations.get()
            s = situation.from_ui(str(cmd.get("text") or ""), float(cmd.get("minutes") or 0),
                                  cmd.get("actions") or [], since=old.since if old else None)
            self.situations.set(s)
            acts = "; ".join(f"{'/'.join(x.phrases)} → {x.keys}" for x in s.actions) or "bez szybkich akcji"
            log("🎬", f"Sytuacja z UI na {s.left_s() / 60:.0f} min: {s.text} [{acts}]")
            self.emit_situation()
        elif c == "ask_situation":
            text = " ".join(str(cmd.get("text") or "").split())[:300]
            if not text:
                raise ValueError("napisz, co teraz robisz")
            log("🎬", f"Z okna „Teraz”: {text} — mózg dobiera sytuację i akcje")
            threading.Thread(target=self.ask_situation, args=(text,), daemon=True, name="ask-situation").start()
        elif c == "set_operator":
            kind = self.session.kind
            if "separate" in cmd and cmd["separate"] is not None:
                save_settings(operator_separate=bool(cmd["separate"]))
            if cmd.get("model"):
                op = dict(load_settings().get("operator") or {})
                op[kind] = str(cmd["model"])
                save_settings(operator=op)
            separate = bool(load_settings().get("operator_separate", True))
            log("🖱️", f"Operator pulpitu ({kind}): " + (self.operator_model(kind) if separate else f"ten sam model co rozmowa ({self.session.model})"))
            self.emit_operator()
        elif c == "perm_ask":
            self.perm_ask(str(cmd.get("id")), str(cmd.get("tool") or "?"), cmd.get("input") or {})
        elif c == "perm_cancel":
            self.perm_resolve(str(cmd.get("id")), "deny", via="anulowano żądanie")
        elif c == "perm_answer":
            d = str(cmd.get("decision"))
            if d not in ("allow", "always", "deny"):
                raise ValueError("decyzja: allow / always / deny")
            self.perm_resolve(str(cmd.get("id")), d)
        elif c == "set_brain_perms":
            ch = {}
            if cmd.get("mode") is not None:
                if cmd["mode"] not in brain.AGENT_MODES:
                    raise ValueError("nieznany tryb zgód")
                ch["agent_mode"] = cmd["mode"]
            if cmd.get("boss") is not None:
                boss = cmd["boss"]
                if boss and (boss != self.last_voice or not boss.startswith(f"głos:{self.speakers.epoch}:")):
                    self.emit_brain_perms()
                    raise ValueError("zmienił się ostatni głos, wybierz ponownie")
                ch["boss_voice"] = boss
            if cmd.get("web") is not None:
                ch["brain_web"] = bool(cmd["web"])
            if cmd.get("agent") is not None:
                ch["brain_agent"] = bool(cmd["agent"])
            if cmd.get("dir"):
                d = Path(str(cmd["dir"])).expanduser()
                if not d.is_dir():
                    raise ValueError(f"nie ma folderu {d}")
                ch["agent_dir"] = str(d)
            if ch:
                save_settings(**ch)
                bp = brain.brain_perms()
                log("🛠️", f"Uprawnienia mózgu: internet {'wł.' if bp['web'] else 'wył.'}, agent {'wł. w ' + bp['dir'] if bp['agent'] else 'wył.'}")
                self.emit_brain_perms()
                if ch.keys() != {"boss_voice"}:
                    self.refresh_brain_soon("uprawnienia mózgu", delay=1.0)
        elif c == "remove_perm_rule":
            rules = brain.brain_perms()["rules"]
            i = int(cmd.get("index", -1))
            if 0 <= i < len(rules):
                gone = rules.pop(i)
                save_settings(perm_rules=rules)
                log("🗑️", f"Usunięta reguła zgody: {perms.rule_label(gone)}")
            self.emit_brain_perms()
        elif c == "set_transcript_privacy":
            config = transcript_privacy.settings(cmd["word"], cmd["seconds"], cmd["enabled"])
            save_settings(transcript_privacy=config)
            self.transcript_privacy.configure(config)
            self.emit_transcript_privacy()
        elif c == "test_transcript_privacy":
            if not self.can_listen:
                raise ValueError("Włącz mikrofon, żeby przetestować hasło")
            self.transcript_privacy.start_test(cmd["word"])
        elif c == "set_chat_mic":
            if self.can_listen:
                self.audio_q.put(DictationSwitch(bool(cmd.get("armed")), cmd.get("_owner")))
            elif cmd.get("armed"):
                events.bus.emit("chat_mic", armed=False)
        elif c == "set_listening":
            self.interjections.cancel()
            if self.args.wav:
                raise RuntimeError("tryb --wav: nie można przełączać nasłuchu")
            enabled = bool(cmd.get("enabled"))
            if not enabled:
                self.pause_requested.set()
            self.audio_q.put(ListeningSwitch(enabled))
        elif c == "chat_send":
            self.chat_text(str(cmd.get("text", "")), cmd.get("image_jpeg"))
        elif c == "chat_interject":
            if not (self.busy.locked() or self.turns.unfinished_tasks or self.audio_replies.unfinished_tasks):
                self.enqueue_turn(InterjectionTurn(time.time()))
        elif c == "chat_interrupt":
            self.chat_interrupt()
        elif c == "chat_history":
            self.emit_chat_history(cmd.get("before"), cmd.get("limit") or 150, bool(cmd.get("all")))
        elif c == "set_audio_host":
            try:
                remote_audio.configure(cmd.get("action"), cmd.get("host"))
                self.audio_refresh.set()
            except (ValueError, OSError) as exc:
                events.bus.emit("error", msg=f"Komputer audio: {exc}")
        elif c == "set_remote":
            enabled = cmd.get("enabled")
            if not isinstance(enabled, bool):
                return
            try:
                hosts = remote_compute.validate_hosts(cmd.get("hosts"))
            except ValueError as exc:
                events.bus.emit("error", msg=str(exc))
                return
            selected = cmd.get("whisper", self.whisper_host)
            self.whisper_host = selected if any(h["host"] == selected for h in hosts) else ""
            self.remote_asr_model = remote_whisper.selected_model(cmd, self.remote_asr_model)
            save_settings(remote_basal=enabled, basal_hosts=hosts, remote_whisper=self.whisper_host,
                          remote_asr_model=self.remote_asr_model)
            self.gate_pool.configure(enabled, self.listening, hosts)
            with self.asr_lock:
                if isinstance(self.whisper, remote_whisper.RoutedWhisper):
                    self.whisper.select(self.selected_whisper_host(), self.remote_asr_model)
            self.emit_remote()
        elif c == "set_voice_replies":
            self.interjections.cancel()
            self.voice_on = bool(cmd.get("enabled"))
            save_settings(voice_replies=self.voice_on)
            log("🔊" if self.voice_on else "🔇", f"Odpowiedzi głosem: {'włączone' if self.voice_on else 'wyłączone (tylko napisy; przypomnienia dalej mówią)'}")
            events.bus.emit("voice_replies_config", enabled=self.voice_on)
        elif c == "set_overlay":
            on = bool(cmd.get("enabled"))
            save_settings(takeover_overlay=on)   # pc_tools czyta to przy starcie nakładki
            log("🖱️", f"Ramka „Wigner steruje komputerem”: {'widoczna' if on else 'ukryta (klik / Esc dalej zatrzymuje)'}")
            events.bus.emit("overlay_config", enabled=on)
        elif c == "set_spontaneous":
            enabled = cmd.get("enabled") is True
            save_settings(spontaneous=enabled)
            self.interjections.spontaneous.token.set()
            self.interjections.spontaneous = Spontaneous(enabled, self.interjections.level)
            self.emit_interjections()
        elif c == "set_interjection_level":
            level = cmd.get("level")
            if level_of(level) is not level:
                return
            save_settings(interjection_level=level)
            old = self.interjections
            old.cancel()
            # Nowe przerwy liczą się od razu, stara blokada nie trzyma do końca.
            self.interjections = Interjections(old.enabled, old.media, level)
            self.interjections.spontaneous = Spontaneous(old.spontaneous.enabled, level)
            self.interjections.spontaneous.heard(old.spontaneous.activity)
            log("💬", f"Czułość wtrąceń: {level}")
            self.emit_interjections()
        elif c in ("set_interjections", "set_media_corrections"):
            enabled = cmd.get("enabled") is True
            old = self.interjections
            main = enabled if c == "set_interjections" else old.enabled
            media = enabled if c == "set_media_corrections" else old.media
            save_settings(interjections=main, media_corrections=media)
            old.cancel()
            self.interjections = Interjections(main, media, old.level)
            self.interjections.spontaneous = old.spontaneous
            self.interjections.next_try = old.next_try
            self.emit_interjections()
        elif c == "set_fast":
            self.fast_on = bool(cmd.get("enabled"))
            save_settings(fast_actions=self.fast_on)
            log("⚡", f"Szybkie komendy: {'włączone' if self.fast_on else 'wyłączone'}")
            events.bus.emit("fast_config", enabled=self.fast_on)
        elif c == "asr_list":
            self.emit_asr()
        elif c == "asr_install":
            threading.Thread(target=self.asr_install, args=(str(cmd.get("id", "")),), daemon=True, name="asr-install").start()
        elif c == "asr_cancel":
            self.asr_cancel()
        elif c == "asr_remove":
            threading.Thread(target=self.asr_remove, args=(str(cmd.get("id", "")),), daemon=True, name="asr-remove").start()
        elif c == "asr_use":
            if self.asr_switching is None:
                threading.Thread(target=self.asr_use, args=(str(cmd.get("id", "")),), daemon=True, name="asr-use").start()
        elif c == "asr_clean":
            self.asr_set_clean(bool(cmd.get("enabled")))
        elif c == "set_name":
            name = str(cmd.get("name", "")).strip()
            if not name or len(name) > 40:
                raise ValueError("imię musi mieć 1–40 znaków")
            gate.ASSISTANT_NAME = name
            save_settings(name=name)
            log("🏷️", f"Od teraz mam na imię {name}")
            events.bus.emit("name", name=name)
            # imię siedzi w prompcie systemowym sesji — nowa sesja + rozgrzewka w tle
            threading.Thread(target=self.session._refresh, daemon=True, name="claude-rename").start()
        else:
            raise ValueError(f"nieznana komenda: {c}")

    def run_wav(self, path: str):
        self.emit_devices()
        with wave.open(path) as w:
            assert w.getframerate() == SR and w.getnchannels() == 1 and w.getsampwidth() == 2, "WAV: 16 kHz mono 16-bit"
            pcm = np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16).astype(np.float32) / 32768
        pcm = np.concatenate([pcm, np.zeros(SR * 2, dtype=np.float32)])
        log("📼", f"Odtwarzam {path} ({len(pcm) / SR:.0f} s) w czasie rzeczywistym")

        def feeder():
            for i in range(0, len(pcm) - CHUNK, CHUNK):
                self.audio_q.put(pcm[i:i + CHUNK])
                time.sleep(CHUNK / SR)
            self.audio_q.put(None)

        threading.Thread(target=feeder, daemon=True).start()
        self.segmenter()
        self.turns.join()
        self.audio_replies.join()
        while self.busy.locked() or getattr(self, "tagging", False):   # poczekaj na ostatnią odpowiedź i tagowanie w tle
            time.sleep(0.2)
        time.sleep(1)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--list-devices", action="store_true")
    ap.add_argument("--device", type=int, default=None, help="indeks mikrofonu z --list-devices")
    ap.add_argument("--wav", help="zamiast mikrofonu: plik WAV 16 kHz mono")
    ap.add_argument("--no-tts", action="store_true")
    ap.add_argument("--whisper", help="model mowy: id z asr_models.json (domyślnie z data/settings.json albo z manifestu)")
    ap.add_argument("--whisper-device", default="auto", choices=["auto", "cuda", "cpu"])
    ap.add_argument("--silence-ms", type=int, default=700, help="ile ciszy kończy wypowiedź")
    ap.add_argument("--brain", choices=["claude", "codex"], help="mózg (domyślnie z data/settings.json albo claude)")
    ap.add_argument("--model", help="model mózgu: claude — sonnet/haiku/opus; codex — np. gpt-6-luna")
    ap.add_argument("--effort", help="codex: low/medium/high — używany, gdy myślenie włączone")
    ap.add_argument("--thinking", action=argparse.BooleanOptionalAction, default=None,
                    help="myślenie modelu (domyślnie wyłączone: szybciej i zwięźlej)")
    ap.add_argument("--events-port", type=int, default=47800, help="port szyny zdarzeń dla UI (0 = wyłącz)")
    ap.add_argument("--no-barge-in", action="store_true",
                    help="nie słuchaj w trakcie mówienia (bez przerywania „dobra, dość”)")
    ap.add_argument("--tts", default="auto", choices=["auto", "chatterbox", "sapi"],
                    help="auto = Chatterbox, jeśli tts_server.py stoi, inaczej SAPI")
    ap.add_argument("--tts-port", type=int, default=47801)
    ap.add_argument("--name", help="imię asystenta (domyślnie z data/settings.json albo Wigner)")
    args = ap.parse_args()
    global TTS_URL
    TTS_URL = f"http://127.0.0.1:{args.tts_port}"
    if args.list_devices:
        for d in input_devices():
            print(d["index"], d["name"], "(domyślny)" if d["default"] else "")
        return
    DATA.mkdir(exist_ok=True)
    # ustawienia zmieniane z UI przeżywają restart; jawne argumenty z CLI wygrywają
    st = load_settings()
    if args.brain is None:
        args.brain = st.get("brain") or "claude"
        args.model = args.model or (st.get("model") if st.get("brain", "claude") == args.brain else None)
        args.effort = args.effort or st.get("effort")
    args.whisper = args.whisper or st.get("asr_model") or asr.manifest()["default"]
    if args.thinking is None:
        args.thinking = bool(st.get("thinking", False))
    if args.brain == "claude" and args.model:
        brain.MODEL = args.model
    gate.ASSISTANT_NAME = args.name or st.get("name") or gate.ASSISTANT_NAME
    if args.device is None and st.get("device_host") and st.get("device_name"):
        match = next((d for d in input_devices() if d["host"] == st["device_host"] and d["name"] == st["device_name"]), None)
        if match is None:
            log("⚠️", f'Brak wejścia {st["device_name"]}, używam domyślnego')
        args.device = match["index"] if match else None
    elif args.device is None and "device" in st:
        args.device = st["device"]
    elif args.device is None and st.get("device_name"):
        # instalator zapisuje mikrofon po nazwie (WASAPI); MME ucina nazwy do 31 znaków
        want = str(st["device_name"]).lower()
        for d in input_devices():
            have = d["name"].lower()
            if want.startswith(have) or have.startswith(want):
                args.device = d["index"]
                break
    lock = single_instance()  # noqa: F841 — trzymamy uchwyt do końca procesu
    config = {"whisper": args.whisper, "whisper_device": args.whisper_device, "brain": args.brain, "model": args.model,
              "threshold": gate.THRESHOLD, "wav": args.wav, "tts": "wyłączony" if args.no_tts else args.tts,
              "silence_ms": args.silence_ms, "device": args.device}
    log_path = DATA / "logs" / f"{time.strftime('%Y%m%d-%H%M%S')}-{os.getpid()}.jsonl"
    try:
        events.start(args.events_port, config, log_path)
    except OSError as e:
        raise SystemExit(f"Port szyny zdarzeń {args.events_port} zajęty ({e}). Chodzi już inny asystent?")
    install_crash_logging()
    events.bus.emit("session", pid=os.getpid(), argv=sys.argv, cwd=os.getcwd(), python=sys.version.split()[0],
                    settings=st, config=config)
    events.bus.emit("name", name=gate.ASSISTANT_NAME)
    log("📝", f"Log sesji: {log_path}")
    if args.events_port:
        log("📡", f"Szyna zdarzeń dla UI: 127.0.0.1:{args.events_port}")
    a = Assistant(args)
    events.bus.on_command = a.on_command
    a.emit_brain()
    threading.Thread(target=a._voice_watch, daemon=True, name="voice-watch").start()
    threading.Thread(target=a._audio_watch, daemon=True, name="audio-watch").start()
    threading.Thread(target=a._reminder_loop, daemon=True, name="reminders").start()
    threading.Thread(target=a._video_results_loop, daemon=True, name="gemini-video-results").start()
    threading.Thread(target=a._agent_results_loop, daemon=True, name="agent-results").start()
    threading.Thread(target=a._orders_loop, daemon=True, name="standing-orders").start()
    a.emit_mcp()
    a.emit_hue()
    a.emit_asr()
    a.watch_warmup()
    try:
        a.run_wav(args.wav) if args.wav else a.run_mic()
    except KeyboardInterrupt:
        log("👋", "Nara.")


if __name__ == "__main__":
    main()
