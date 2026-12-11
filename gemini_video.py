"""MCP do filmów z aplikacji Gemini. Tryb login otwiera osobny profil Edge."""
from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import time
import uuid
from pathlib import Path

from filelock import FileLock, Timeout

ROOT = Path(__file__).resolve().parent
DATA = ROOT / "data" / "gemini_video"
PROFILE = Path(os.environ.get("LOCALAPPDATA", Path.home())) / "Wigner" / "GeminiEdge"
URL = "https://gemini.google.com/app"
LOGIN = r".\.venv\Scripts\python.exe gemini_video.py login"
WAIT_SECONDS = 15 * 60


def edge():
    for base in ("ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"):
        path = Path(os.environ.get(base, "")) / "Microsoft/Edge/Application/msedge.exe"
        if path.is_file():
            return str(path)
    raise RuntimeError("Zainstaluj Microsoft Edge, aby używać Gemini w Wignerze.")


def replace_file(source, dest):
    """Windows może chwilowo blokować podmianę podczas odczytu przez inny proces."""
    deadline = time.monotonic() + 5
    delay = 0.025
    while True:
        try:
            source.replace(dest)
            return
        except PermissionError as exc:
            if getattr(exc, "winerror", None) not in (5, 32, 33) or time.monotonic() >= deadline:
                raise
            time.sleep(delay)
            delay = min(0.4, delay * 2)


def write_status(job, state, **fields):
    dest = DATA / f"{job}.json"
    tmp = dest.with_suffix(".tmp")
    tmp.write_text(json.dumps({"id": job, "stan": state, **fields}, ensure_ascii=False), encoding="utf-8")
    replace_file(tmp, dest)


def generuj_film(opis: str):
    if not isinstance(opis, str) or not opis.strip():
        raise ValueError("Podaj opis filmu.")
    if not (PROFILE / "Default").is_dir():
        raise ValueError(f"Zaloguj się do Gemini w profilu Wignera poleceniem {LOGIN}")
    DATA.mkdir(parents=True, exist_ok=True)
    job = uuid.uuid4().hex
    write_status(job, "przyjęte")
    try:
        proc = subprocess.Popen([sys.executable, __file__, "worker", job], stdin=subprocess.PIPE,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        with proc.stdin:
            proc.stdin.write(opis.encode("utf-8"))
    except OSError as exc:
        write_status(job, "błąd", komunikat=str(exc))
        raise
    return job


def read_status(path):
    # MP4 trafia pod docelową nazwę dopiero po sprawdzeniu pobranego pliku.
    output = path.with_suffix(".mp4")
    if output.is_file():
        return {"id": path.stem, "stan": "gotowe", "plik": str(output)}
    state = json.loads(path.read_text(encoding="utf-8"))
    if state["stan"] in ("przyjęte", "w toku") and time.time() - path.stat().st_mtime > WAIT_SECONDS + 180:
        state.update(stan="przerwane", komunikat="Sprawdź historię Gemini przed ponownym zleceniem.")
    return state


def status_filmu(id: str):
    if not isinstance(id, str) or not re.fullmatch(r"[a-f0-9]{32}", id):
        raise ValueError("Niepoprawny identyfikator filmu.")
    path = DATA / f"{id}.json"
    if not path.exists():
        raise ValueError("Brak zadania o takim identyfikatorze.")
    return json.dumps(read_status(path), ensure_ascii=False)


def deliver_results(announce):
    """Odbierz wyniki także po restarcie Wignera. Zachowaj status dla MCP."""
    for path in DATA.glob("*.json"):
        if not re.fullmatch(r"[a-f0-9]{32}", path.stem):
            continue
        ack = path.with_suffix(".announced")
        if ack.exists():
            continue
        state = read_status(path)
        status = state["stan"]
        if status == "gotowe":
            spoken = "Twój film z Gemini jest gotowy."
            detail = state["plik"]
        elif status in ("zajęte", "przerwane", "błąd"):
            spoken = {"zajęte": "Gemini jest zajęte innym filmem.",
                      "przerwane": "Generowanie filmu zostało przerwane.",
                      "błąd": "Nie udało się przygotować filmu z Gemini."}[status]
            detail = state.get("komunikat", "").split("\n", 1)[0]
            if detail.startswith("BrowserType.launch_persistent_context:"):
                detail = "Edge nie uruchomił profilu Gemini. Sprawdź, czy okno do logowania jest zamknięte."
        else:
            continue
        announce(spoken, f"{spoken}\n{detail}\nID: {path.stem}")
        ack.touch()


def control(page, pattern):
    name = re.compile(pattern, re.I)
    options = [page.get_by_role(role, name=name) for role in ("button", "link", "menuitem", "option")]
    loc = options[0]
    for option in options[1:]:
        loc = loc.or_(option)
    return loc.filter(visible=True).first


def prepare_video(page, opis):
    from playwright.sync_api import TimeoutError as BrowserTimeout

    page.goto("https://gemini.google.com/videos", wait_until="domcontentloaded")
    # Zwykły czat też ma textbox. Użyj wyłącznie edytora z podpowiedzią o filmie.
    editor = page.locator(
        '[role=textbox][data-placeholder*="film" i], [role=textbox][data-placeholder*="video" i], '
        'textarea[placeholder*="film" i], textarea[placeholder*="video" i]'
    ).filter(visible=True).first
    login = control(page, r"^(sign in|zaloguj się)$")
    try:
        editor.or_(login).first.wait_for(timeout=30000)
    except BrowserTimeout as exc:
        raise RuntimeError("Gemini nie pokazało edytora filmu na /videos. Opis nie został wysłany.") from exc
    if login.is_visible() and not editor.is_visible():
        raise RuntimeError(f"Sesja Gemini wymaga logowania. Uruchom {LOGIN}")
    editor.fill(opis)
    submit = control(page, r"^(submit|send|wyślij|prześlij)(\b|$)")
    try:
        submit.wait_for(timeout=10000)
    except BrowserTimeout as exc:
        raise RuntimeError("W edytorze filmu brakuje przycisku wysyłania. Opis nie został wysłany.") from exc
    return submit


def check_video_error(result):
    if not result.is_visible():
        return
    msg = result.inner_text(timeout=3000)
    msg = re.sub(r"^(Treść wiadomości Gemini|Gemini said)\s*", "", msg, flags=re.I).strip()
    if re.search(r"can['’]t depict some public figures|nie mogę przedstawiać niektórych osób publicznych", msg, re.I):
        raise RuntimeError("Gemini odmówiło utworzenia filmu ze względu na wizerunek osoby publicznej.")
    if re.search(r"something went wrong|please try again later|coś poszło nie tak|wystąpił błąd|"
                 r"spróbuj ponownie później|reached your limit|try again tomorrow|can't generate|"
                 r"cannot generate|couldn't generate|osiągnięto limit|wykorzystałeś limit|"
                 r"nie mogę wygenerować|nie udało się wygenerować", msg, re.I):
        raise RuntimeError("Gemini zgłosiło błąd. " + " ".join(msg.split())[:600])
    # Po zakończonej odpowiedzi tekstowej Gemini udostępnia ocenę i ponowienie.
    if (msg and not result.locator("video").count()
            and control(result, r"^(ponów|retry|regenerate|try again)$").is_visible()
            and control(result, r"^(dobra odpowiedź|good response|good answer)$").is_visible()
            and not re.search(r"generating|creating your video|generuję|tworzę film|może potrwać|may take", msg, re.I)):
        raise RuntimeError("Gemini zwróciło odpowiedź tekstową bez filmu. " + " ".join(msg.split())[:600])


def generate(page, submit, output):
    download_label = r"^(download (the )?video|pobierz film)"
    page.locator("video").evaluate_all("(els) => els.forEach(el => el.dataset.wignerExisting = '1')")
    submit.click()
    # Tylko odpowiedź modelu lub odtwarzacz wyniku. Galeria szablonów też zawiera filmy.
    result = page.locator('model-response, [data-message-author-role="assistant"]').last
    player = result.locator("video:visible").last
    download = control(result, download_label)
    share = control(result, r"^(share|share video|udostępnij|udostępnij film)$")
    deadline = time.monotonic() + WAIT_SECONDS
    while time.monotonic() < deadline:
        if not result.is_visible():
            # Osobny widok kreatora nie zawsze opakowuje wynik w model-response.
            player = page.locator("main video:visible:not([data-wigner-existing])").last
            if player.is_visible():
                download = control(page, download_label)
                share = control(page.locator("main"), r"^(share|share video|udostępnij|udostępnij film)$")
        if download.is_visible():
            break
        if player.is_visible():
            player.hover()
            if share.is_visible() and not download.is_visible():
                share.click()
                download = control(page, download_label)
                download.wait_for(timeout=5000)
                break
        check_video_error(result)
        page.wait_for_timeout(1500)
    else:
        raise RuntimeError("Minął czas oczekiwania na pobranie. Sprawdź film w historii Gemini.")
    with page.expect_download(timeout=30000) as event:
        download.click()
    partial = output.with_suffix(".part")
    try:
        event.value.save_as(partial)
        with partial.open("rb") as f:
            if f.read(12)[4:8] != b"ftyp":
                raise RuntimeError("Pobrany plik nie ma nagłówka MP4.")
    except Exception:
        partial.unlink(missing_ok=True)
        raise
    # Po trwałej blokadzie zachowaj zweryfikowany plik do odzyskania.
    replace_file(partial, output)


def worker(job, opis):
    output = DATA / f"{job}.mp4"
    stage = "przygotowanie zadania"
    submitted = False
    try:
        from playwright.sync_api import sync_playwright

        with FileLock(DATA / "profile.lock", timeout=0), sync_playwright() as pw:
            stage = "zapis statusu przed uruchomieniem Edge"
            write_status(job, "w toku")
            stage = "uruchomienie Edge"
            ctx = pw.chromium.launch_persistent_context(PROFILE, executable_path=edge(), headless=True,
                                                        locale="en-US", accept_downloads=True)
            try:
                page = ctx.new_page()
                stage = "przygotowanie formularza Gemini"
                submit = prepare_video(page, opis)
                stage = "wysyłanie opisu lub pobieranie filmu"
                submitted = True
                generate(page, submit, output)
                write_status(job, "gotowe", plik=str(output))
            finally:
                ctx.close()
    except Timeout:
        write_status(job, "zajęte", komunikat="Inny film jest w toku. Spróbuj po jego zakończeniu.")
    except Exception as exc:
        if output.is_file():
            return
        hint = ("Sprawdź historię Gemini przed ponowieniem." if submitted
                else "Opis nie został wysłany do Gemini.")
        write_status(job, "błąd", komunikat=f"Etap: {stage}. {hint} {str(exc)[:900]}")


if __name__ == "__main__":
    if sys.argv[1:] == ["login"]:
        subprocess.Popen([edge(), f"--user-data-dir={PROFILE}", "--no-first-run", "--disable-background-mode", URL])
    elif len(sys.argv) == 3 and sys.argv[1] == "worker":
        worker(sys.argv[2], sys.stdin.buffer.read().decode("utf-8"))
    else:
        from pc_tools import S, serve

        serve({
            "generuj_film": (generuj_film, "Zleć jeden film z subskrypcji Gemini i zwróć ID. "
                             "Wigner sam ogłosi wynik. Nie ponawiaj automatycznie.",
                             S({"opis": {"type": "string"}}, ["opis"])),
            "status_filmu": (status_filmu, "Stan zadania i ścieżka do gotowego MP4.",
                             S({"id": {"type": "string"}}, ["id"])),
        }, "wigner-gemini-video")
