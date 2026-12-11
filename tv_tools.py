"""Serwer MCP dla jednego Android TV. Adres i ścieżkę ADB ustala konfiguracja serwera."""
import io
import os
import re
import subprocess

from PIL import Image as PILImage

from pc_tools import Image, NOWIN, S, serve
from philips_ambilight import ambilight, picture


KEYS = {
    "up": 19, "down": 20, "left": 21, "right": 22, "ok": 23, "back": 4,
    "home": 3, "menu": 82, "search": 84, "play": 126, "pause": 127,
    "play_pause": 85, "next": 87, "previous": 88, "rewind": 89, "forward": 90,
    "volume_up": 24, "volume_down": 25, "mute": 164, "wake": 224, "sleep": 223,
    "sources": 178, "hdmi_1": 243, "hdmi_2": 244, "hdmi_3": 245, "hdmi_4": 246,
}
ALIASES = {"youtube": "com.google.android.youtube.tv", "prime": "com.amazon.amazonvideo.livingroom",
           "prime video": "com.amazon.amazonvideo.livingroom", "netflix": "com.netflix.ninja"}
VIDEO_MODES = {"gra": "GAME", "standard": "STANDARD", "żywy": "VIVID",
               "immersyjny": "IMMERSIVE", "naturalny": "NATURAL"}


def ambilight_video(mode):
    return ambilight("set_style", style="FOLLOW_VIDEO", preset=VIDEO_MODES[mode])


def adb(*args):
    exe = os.environ.get("WIGNER_TV_ADB", "adb")
    target = os.environ["WIGNER_TV_ADDRESS"]

    def run(*argv):
        return subprocess.run([exe, *argv], capture_output=True, timeout=15, creationflags=NOWIN)

    result = run("-s", target, *args)
    if result.returncode and (b"not found" in result.stderr or b"offline" in result.stderr):
        run("connect", target)
        result = run("-s", target, *args)
    if result.returncode:
        raise RuntimeError((result.stderr or result.stdout).decode(errors="replace")[:400])
    return result.stdout


def launchers():
    apps = {}
    for category in ("LEANBACK_LAUNCHER", "LAUNCHER"):
        data = adb("shell", "cmd", "package", "query-activities", "--brief", "--components",
                   "-a", "android.intent.action.MAIN", "-c", "android.intent.category." + category)
        for component in data.decode().splitlines():
            component = component.strip()
            if re.fullmatch(r"[a-zA-Z0-9_.]+/[a-zA-Z0-9_.]+", component):
                apps.setdefault(component.split("/")[0], component)
    if not apps:
        raise RuntimeError("TV nie zwrócił aplikacji z ikoną startową.")
    return apps


def list_apps():
    return "\n".join(sorted(launchers()))


def open_app(app):
    """Rozwiąż nazwę wyłącznie do komponentu znalezionego na tym TV."""
    apps = launchers()
    package = ALIASES.get(app.strip().lower(), app.strip())
    if package not in apps:
        raise ValueError("Brak takiej aplikacji. Użyj tv_list_apps i wybierz identyfikator z listy.")
    output = adb("shell", "am", "start", "-W", "-n", apps[package]).decode(errors="replace")
    if "Error" in output or "Exception" in output or "Status: timeout" in output:
        raise RuntimeError(output.strip())
    return output.strip()


def remote(key):
    return adb("shell", "input", "keyevent", str(KEYS[key])).decode().strip() or f"Wysłano {key}"


def type_text(text):
    """Wpisz tekst w aktywne pole TV. adb input text nie przyjmuje polskich znaków ani niektórych symboli."""
    import unicodedata
    plain = unicodedata.normalize("NFKD", text).encode("ascii", "ignore").decode().replace("ł", "l")
    plain = re.sub(r"[^A-Za-z0-9 .,\-_]", "", plain).strip()
    if not plain:
        raise ValueError("Nic do wpisania po usunięciu nieobsługiwanych znaków.")
    adb("shell", "input", "text", plain.replace(" ", "%s"))
    return f"Wpisano: {plain}"


def youtube_search(query):
    """Otwórz wyniki wyszukiwania YouTube na TV przez deep link."""
    from urllib.parse import quote
    url = "https://www.youtube.com/results?search_query=" + quote(query)
    output = adb("shell", "am", "start", "-a", "android.intent.action.VIEW", "-d", f"'{url}'",
                 ALIASES["youtube"]).decode(errors="replace")
    if "Error" in output or "Exception" in output:
        raise RuntimeError(output.strip())
    return f"Otwarto wyszukiwanie YouTube: {query}"


def youtube_play(video, start=0):
    """Odpal film YouTube na TV od podanej sekundy (deep link watch?v=...&t=)."""
    vid = _video_id(video)
    url = f"https://www.youtube.com/watch?v={vid}&t={max(0, int(start))}s"
    output = adb("shell", "am", "start", "-a", "android.intent.action.VIEW", "-d", f"'{url}'",
                 ALIASES["youtube"]).decode(errors="replace")
    if "Error" in output or "Exception" in output:
        raise RuntimeError(output.strip())
    return f"Gra {vid} od {_clock(start)}"


def _clock(sec):
    sec = int(sec)
    return f"{sec // 3600}:{sec // 60 % 60:02d}:{sec % 60:02d}" if sec >= 3600 else f"{sec // 60}:{sec % 60:02d}"


def _video_id(video):
    """ID z linku, gołe ID albo zapytanie — wtedy pierwszy wynik wyszukiwania YouTube."""
    video = video.strip()
    m = re.search(r"(?:v=|youtu\.be/|shorts/)([\w-]{11})", video)
    if m:
        return m.group(1)
    if re.fullmatch(r"[\w-]{11}", video):
        return video
    import yt_dlp
    with yt_dlp.YoutubeDL({"quiet": True, "extract_flat": True, "skip_download": True}) as ydl:
        entries = ydl.extract_info("ytsearch1:" + video, download=False).get("entries") or []
    if not entries:
        raise ValueError("Nie znalazłam takiego filmu na YouTube.")
    return entries[0]["id"]


def _norm(text):
    import unicodedata
    text = unicodedata.normalize("NFKD", text.lower().replace("ł", "l")).encode("ascii", "ignore").decode()
    return re.findall(r"[a-z0-9]+", text)


def youtube_find_text(video, phrase, lang="pl"):
    """Pobierz napisy (także automatyczne) filmu i znajdź momenty, w których pada fraza (dopasowanie rozmyte)."""
    import difflib
    import json
    import urllib.request
    import yt_dlp
    vid = _video_id(video)
    with yt_dlp.YoutubeDL({"quiet": True, "skip_download": True}) as ydl:
        info = ydl.extract_info("https://www.youtube.com/watch?v=" + vid, download=False)
    tracks = {**(info.get("automatic_captions") or {}), **(info.get("subtitles") or {})}
    track = tracks.get(lang) or next((v for k, v in tracks.items() if k.startswith(lang)), None)
    if not track:
        raise RuntimeError(f"Film {vid} nie ma napisów w języku {lang}. Dostępne: {', '.join(list(tracks)[:15])}")
    url = next((t["url"] for t in track if t.get("ext") == "json3"), None)
    if not url:
        raise RuntimeError("Brak napisów w formacie json3.")
    events = json.loads(urllib.request.urlopen(url, timeout=30).read())["events"]
    words = []  # (słowo, sekunda)
    for ev in events:
        t0 = ev.get("tStartMs", 0)
        for seg in ev.get("segs") or []:
            for w in _norm(seg.get("utf8", "")):
                words.append((w, (t0 + seg.get("tOffsetMs", 0)) / 1000))
    target = " ".join(_norm(phrase))
    n = max(1, len(target.split()))
    hits = []
    for i in range(len(words)):
        for size in {n - 1, n, n + 1} - {0}:
            chunk = " ".join(w for w, _ in words[i:i + size])
            score = difflib.SequenceMatcher(None, target, chunk).ratio()
            if score >= 0.7:
                hits.append((score, words[i][1]))
    hits.sort(key=lambda h: -h[0])
    best = []
    for score, sec in hits:
        if all(abs(sec - s) > 15 for _, s in best):
            best.append((score, sec))
    if not best:
        return f"„{phrase}” nie pada w napisach filmu „{info.get('title')}” ({vid})."
    lines = []
    for score, sec in best[:5]:
        ctx = " ".join(w for w, s in words if sec - 4 <= s <= sec + 6)
        lines.append(f"{_clock(sec)} (sekunda {int(sec)}, zgodność {score:.0%}): …{ctx}…")
    return f"Film „{info.get('title')}” ({vid}):\n" + "\n".join(lines)


def status():
    data = adb("shell", "dumpsys", "activity", "activities").decode(errors="replace")
    return "\n".join(line.strip() for line in data.splitlines()
                     if "mResumedActivity:" in line or "topResumedActivity=" in line) or "Brak informacji o aktywnym oknie."


def screen():
    raw = adb("exec-out", "screencap", "-p")
    with PILImage.open(io.BytesIO(raw)) as frame:
        frame.thumbnail((1600, 900))
        out = io.BytesIO()
        frame.convert("RGB").save(out, "JPEG", quality=85)
    return Image(out.getvalue(), "image/jpeg", "Bieżący ekran telewizora. Chronione wideo może być czarne.")


TOOLS = {
    "tv_list_apps": (list_apps, "Pokaż aplikacje z ikoną startową na telewizorze.", S({})),
    "tv_open_app": (open_app, "Uruchom aplikację TV po identyfikatorze z listy lub nazwie youtube, prime, netflix.",
                    S({"app": {"type": "string"}}, ["app"])),
    "tv_remote": (remote, "Naciśnij przycisk pilota Android TV. hdmi_1 do hdmi_4 wybierają wejście. "
                  "Jeśli TV zignoruje skrót, użyj sources i wybierz wejście z menu przez tv_screen i strzałki.",
                  S({"key": {"type": "string", "enum": list(KEYS)}}, ["key"])),
    "tv_ambilight": (ambilight, "Steruj Ambilight bezpośrednio przez API Philipsa. on/off włącza lub wyłącza diody. "
                     "Przed set_style pobierz styles. Wynik zmiany zawiera stan odczytany z TV; "
                     "jeśli odbiega od żądania, zgłoś to człowiekowi.",
                     S({"action": {"type": "string", "enum": ["on", "off", "status", "styles", "set_style"]},
                        "style": {"type": "string"}, "preset": {"type": "string"}}, ["action"])),
    "tv_type_text": (type_text, "Wpisz tekst w aktywne pole tekstowe na TV (np. wyszukiwarka). "
                     "Polskie znaki zamieniane na łacińskie.", S({"text": {"type": "string"}}, ["text"])),
    "tv_youtube_search": (youtube_search, "Wyszukaj na YouTube na TV i pokaż wyniki. Potem tv_screen i "
                          "strzałki + ok, żeby odpalić film.", S({"query": {"type": "string"}}, ["query"])),
    "tv_youtube_find_text": (youtube_find_text, "Znajdź, w której minucie filmu YouTube pada dany tekst "
                             "(z napisów, także automatycznych). video = link, ID albo tytuł do wyszukania. "
                             "Potem tv_youtube_play, żeby przeskoczyć w to miejsce na TV.",
                             S({"video": {"type": "string"}, "phrase": {"type": "string"},
                                "lang": {"type": "string", "description": "Domyślnie pl."}}, ["video", "phrase"])),
    "tv_youtube_play": (youtube_play, "Odpal film YouTube na TV od podanej sekundy. video = link, ID albo tytuł.",
                        S({"video": {"type": "string"}, "start": {"type": "integer"}}, ["video"])),
    "tv_status": (status, "Sprawdź, jaka aplikacja lub okno jest teraz na wierzchu na TV.", S({})),
    "tv_picture_style": (picture, "Tryb obrazu samego telewizora. Użyj dla „tryb gry”, „obraz standardowy”. "
                         "Bez argumentu odczytuje bieżący tryb i dostępne presety dla aktualnego źródła. "
                         "Pusta lista oznacza, że Philips nie udostępnił wyboru przez API.",
                         S({"preset": {"type": "string", "description": "Gra, Standard lub nazwa z listy TV."}})),
    "tv_ambilight_video": (ambilight_video, "Ustaw tryb Ambilight reagujący na obraz: gra (Game), standard, "
                           "żywy (Vivid), immersyjny (Immersive) lub naturalny (Natural). Dotyczy diod za TV. "
                           "Potwierdź wybrany tryb na podstawie configuration.menuSetting w wyniku.",
                           S({"mode": {"type": "string", "enum": list(VIDEO_MODES)}}, ["mode"])),
    "tv_screen": (screen, "Obejrzyj ekran TV, np. żeby odczytać błąd lub zdecydować, gdzie kliknąć.", S({})),
}


if __name__ == "__main__":
    serve(TOOLS, "wigner-tv")
