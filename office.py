"""Excel i Word w tle (COM) — narzędzie `office` serwera pc_tools.

Bez okna i bez łapania focusu: plik otwarty u człowieka w Excelu/Wordzie edytujemy w jego instancji
(okno się nie aktywuje), a każdy inny w osobnej, ukrytej instancji, którą zamykamy po wywołaniu.
Ukryta instancja ma wyłączone makra, alerty i pytania o linki. Wymaga zainstalowanego Office.

  python pc_tools.py call office '{"app": "excel", "action": "read", "file": "budzet.xlsx"}'
"""
from __future__ import annotations

import os
from contextlib import contextmanager
from pathlib import Path

HOME = Path.home()
MAX_CELLS = 5000          # odczyt/zapis w jednym wywołaniu
MAX_CHARS = 8000          # tyle wraca do modelu
EXCEL_EXT = {".xlsx", ".xlsm", ".xls", ".xlsb", ".csv"}
WORD_EXT = {".docx", ".docm", ".doc", ".rtf", ".odt"}
EXCEL_FORMAT = {".xlsx": 51, ".xlsm": 52, ".xls": 56, ".xlsb": 50, ".csv": 62}   # 62 = CSV UTF-8
WORD_FORMAT = {".docx": 16, ".docm": 13, ".doc": 0, ".rtf": 6, ".odt": 23}


def _com():
    import comtypes.client
    return comtypes.client


def _resolve(file: str, exts: set[str], must_exist: bool = True) -> Path:
    """Ścieżka absolutna, albo nazwa szukana w Pulpicie / Dokumentach / Pobranych (rekurencyjnie, płytko)."""
    p = Path(os.path.expandvars(os.path.expanduser(file.strip().strip('"'))))
    if p.suffix.lower() not in exts:
        raise ValueError(f"to nie wygląda na plik {'/'.join(sorted(exts))}: {file}")
    if p.is_absolute():
        if must_exist and not p.exists():
            raise ValueError(f"nie ma pliku {p}")
        return p
    roots = [HOME / d for d in ("Desktop", "Documents", "Downloads", "OneDrive/Dokumenty", "OneDrive/Documents")]
    if not must_exist:
        return roots[1] / p
    for r in roots:
        if (r / p).exists():
            return r / p
    for r in roots:
        for dirpath, dirs, files in os.walk(r):
            dirs[:] = [d for d in dirs if not d.startswith((".", "$")) and d not in ("node_modules", ".venv", "venv")]
            if dirpath.count(os.sep) - str(r).count(os.sep) > 3:
                dirs[:] = []
            for f in files:
                if f.lower() == p.name.lower():
                    return Path(dirpath) / f
    raise ValueError(f"nie znalazłem pliku „{file}” (podaj pełną ścieżkę albo poszukaj find_files)")


def _locked(p: Path) -> bool:
    if not p.exists():
        return False
    try:
        with open(p, "r+b"):
            return False
    except PermissionError:
        return True
    except OSError:
        return False


def _busy(e: Exception) -> str:
    s = str(e)
    if "0x80010001" in s or "-2147418111" in s or "odrzucone" in s.lower() or "rejected" in s.lower():
        return "Office odrzucił wywołanie — człowiek pewnie edytuje komórkę albo ma otwarte okno dialogowe. Poproś o Enter/Esc i spróbuj jeszcze raz."
    return s


_ROT = None


def _rot_iface():
    """Minimalny IRunningObjectTable (tylko początek vtable, do IsRunning)."""
    global _ROT
    if _ROT is None:
        from ctypes import POINTER, c_ulong
        from comtypes import COMMETHOD, GUID, HRESULT, STDMETHOD, IUnknown

        class IRunningObjectTable(IUnknown):
            _iid_ = GUID("{00000010-0000-0000-C000-000000000046}")
            _methods_ = [
                STDMETHOD(HRESULT, "Register", [c_ulong, POINTER(IUnknown), POINTER(IUnknown), POINTER(c_ulong)]),
                STDMETHOD(HRESULT, "Revoke", [c_ulong]),
                STDMETHOD(HRESULT, "IsRunning", [POINTER(IUnknown)]),
            ]
        _ROT = IRunningObjectTable
    return _ROT


def _cls(h) -> str:
    import ctypes
    b = ctypes.create_unicode_buffer(64)
    ctypes.windll.user32.GetClassNameW(h, b, 64)
    return b.value


def _matches(doc, path: Path) -> bool:
    full = str(doc.FullName)
    if full.lower().startswith(("http://", "https://")):        # OneDrive/SharePoint: FullName to URL
        return str(doc.Name).lower() == path.name.lower()
    return os.path.normcase(os.path.abspath(full)) == os.path.normcase(os.path.abspath(str(path)))


def _from_windows(app: str, path: Path):
    """Okna Office na bieżącym pulpicie → AccessibleObjectFromWindow(OBJID_NATIVEOM) → obiekt Window → aplikacja.

    Działa przy każdej liczbie instancji i bez ROT (Excel rejestruje się tam dopiero po pierwszej utracie focusu).
    """
    import ctypes
    from ctypes import POINTER, byref, wintypes
    from comtypes.automation import IDispatch
    from comtypes.client.dynamic import Dispatch
    u32 = ctypes.windll.user32
    top_cls, doc_cls = ("XLMAIN", "EXCEL7") if app == "excel" else ("OpusApp", "_WwG")
    enum_t = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    tops: list = []
    u32.EnumWindows(enum_t(lambda h, _: (_cls(h) == top_cls and tops.append(h)) or True), 0)
    seen = set()
    for h in tops:
        kids: list = []
        u32.EnumChildWindows(h, enum_t(lambda c, _: (_cls(c) == doc_cls and kids.append(c)) or True), 0)
        for k in kids:
            p = POINTER(IDispatch)()
            try:
                ctypes.oledll.oleacc.AccessibleObjectFromWindow(k, 0xFFFFFFF0, byref(IDispatch._iid_), byref(p))
                a = Dispatch(p).Application
                docs = a.Workbooks if app == "excel" else a.Documents
                key = (int(a.Hwnd) if app == "excel" else h)
                if key in seen:
                    continue
                seen.add(key)
                for i in range(1, docs.Count + 1):
                    d = docs.Item(i)
                    if _matches(d, path):
                        return d
            except Exception:
                continue
    return None


def _from_rot(path: Path):
    """Zapas: moniker pliku w ROT. CoGetObject dopiero po IsRunning — na pliku spoza ROT sam odpaliłby Office."""
    import ctypes
    from ctypes import POINTER, byref
    from comtypes import IUnknown
    rot, mon = POINTER(_rot_iface())(), POINTER(IUnknown)()
    ole32 = ctypes.oledll.ole32
    try:
        ole32.GetRunningObjectTable(0, byref(rot))
        ole32.CreateFileMoniker(ctypes.c_wchar_p(str(path)), byref(mon))
        if rot.IsRunning(mon) != 0:                  # S_FALSE = nie działa
            return None
        return _com().CoGetObject(str(path), dynamic=True)
    except Exception:
        return None


def _open_doc(app: str, path: Path):
    """Skoroszyt/dokument otwarty u człowieka (w dowolnej instancji) albo None."""
    try:
        d = _from_windows(app, path)
    except Exception:
        d = None
    return d if d is not None else _from_rot(path)


@contextmanager
def _session(app: str, path: Path | None):
    """(aplikacja, otwarty dokument albo None, czy_u_człowieka). Ukrytą instancję zawsze sprząta."""
    client = _com()
    prog = "Excel.Application" if app == "excel" else "Word.Application"
    live = _open_doc(app, path) if path is not None else None
    if live is not None:
        a = live.Application
        if app == "excel":
            try:
                # UserControl=False → Excel zamyka skoroszyt po zwolnieniu ostatniej referencji. Nie u człowieka.
                if a.Visible and not a.UserControl:
                    a.UserControl = True
            except Exception:
                pass
        yield a, live, True
        return
    if path is not None and _locked(path):
        raise RuntimeError(f"{path.name} jest otwarty w innym programie albo innej instancji Office — "
                           "niech człowiek go zamknie albo zapisze, wtedy zmienię")
    hidden = client.CreateObject(prog, dynamic=True)
    docs0 = hidden.Workbooks if app == "excel" else hidden.Documents
    if hidden.Visible or docs0.Count:
        # Dostaliśmy cudzą, działającą instancję zamiast świeżej — nie dotykamy jej ani jej plików.
        del docs0, hidden
        raise RuntimeError(f"{prog} podpiął się pod otwarty program zamiast nowej ukrytej instancji — "
                           "nic nie ruszam; niech człowiek otworzy plik sam albo zamknie Office")
    del docs0
    try:
        hidden.Visible = False
        hidden.DisplayAlerts = False if app == "excel" else 0
        try:
            hidden.AutomationSecurity = 3          # msoAutomationSecurityForceDisable: makra nie ruszą
        except Exception:
            pass
        if app == "excel":
            for k, v in (("ScreenUpdating", False), ("AskToUpdateLinks", False), ("EnableEvents", False)):
                try:
                    setattr(hidden, k, v)
                except Exception:
                    pass
        doc = None
        if path is not None:
            if app == "excel":
                doc = hidden.Workbooks.Open(str(path), 0)          # UpdateLinks=0
            else:
                doc = hidden.Documents.Open(str(path), False, False, False)   # ConfirmConversions, ReadOnly, AddToRecent
        yield hidden, doc, False
    finally:
        try:
            docs = hidden.Workbooks if app == "excel" else hidden.Documents
            for i in range(docs.Count, 0, -1):
                docs.Item(i).Close(False)
            # Quit tylko gdy to na pewno nasza, niewidoczna i pusta instancja — nigdy Office człowieka.
            if not hidden.Visible and docs.Count == 0:
                hidden.Quit()
        except Exception:
            pass
        del hidden


# ---------------------------------------------------------------- Excel
def _col(n: int) -> str:
    s = ""
    while n:
        n, r = divmod(n - 1, 26)
        s = chr(65 + r) + s
    return s


def _sheet(wb, sheet: str | None):
    if not sheet:
        return wb.ActiveSheet
    names = [wb.Worksheets.Item(i).Name for i in range(1, wb.Worksheets.Count + 1)]
    for n in names:
        if n.lower() == sheet.lower():
            return wb.Worksheets.Item(n)
    raise ValueError(f"nie ma arkusza „{sheet}”; są: {', '.join(names)}")


def excel_header(path: Path) -> list[str]:
    """Nagłówki od A1 w aktywnym arkuszu, tym samym, do którego dopisuje `append`."""
    import comtypes
    comtypes.CoInitialize()
    try:
        with _session("excel", path) as (_, wb, _):
            ws = _sheet(wb, None)
            used = ws.UsedRange
            width = used.Column + used.Columns.Count - 1
            cells = _grid(ws.Range(f"A1:{_col(width)}1").Value2)[0]
            del used, ws, wb
        while cells and cells[-1] is None:
            cells.pop()
        return [_fmt(c) for c in cells]
    finally:
        comtypes.CoUninitialize()


def excel_last_row(path: Path, width: int) -> list[str]:
    """Ostatni wiersz danych w kolumnach raportu na arkuszu używanym przez append."""
    import comtypes
    comtypes.CoInitialize()
    try:
        with _session("excel", path) as (_, wb, _):
            ws = _sheet(wb, None)
            used = ws.UsedRange
            last = used.Row + used.Rows.Count - 1
            cells = _grid(ws.Range(f"A{last}:{_col(width)}{last}").Value2)[0]
            if last > 1 and all(c is None for c in cells):
                # Samo formatowanie może rozciągnąć UsedRange daleko poza tabelę.
                last = max(ws.Cells(last, col).End(-4162).Row for col in range(1, width + 1))  # xlUp
                cells = _grid(ws.Range(f"A{last}:{_col(width)}{last}").Value2)[0]
            del used, ws, wb
        return [_fmt(c) for c in cells] if last > 1 else []
    finally:
        comtypes.CoUninitialize()


def _grid(v) -> list[list]:
    if not isinstance(v, tuple):
        return [[v]]
    return [list(r) if isinstance(r, tuple) else [r] for r in v]


def _fmt(v) -> str:
    if v is None:
        return ""
    if isinstance(v, float) and v.is_integer() and abs(v) < 1e15:
        return str(int(v))
    return str(v).replace("\t", " ").replace("\r\n", "⏎").replace("\n", "⏎")


def _put(start, grid: list[list]):
    """Wiersz po wierszu: comtypes nie robi z krotek krotek tablicy 2D, a 1-D Excel bierze jako wiersz."""
    w = max(len(r) for r in grid)
    for i, r in enumerate(grid):
        row = tuple(_cell(x) for x in r) + ("",) * (w - len(r))
        start.Offset(i, 0).Resize(1, w).Formula = row
    return start.Resize(len(grid), w)


def _cell(v):
    if v is None:
        return ""
    if isinstance(v, (bool, int, float, str)):
        return v
    return str(v)


def _excel(xl, wb, live: bool, path: Path, action: str, sheet, range_, values, formulas, name, save,
           header=None) -> str:
    where = "w otwartym u człowieka Excelu" if live else "w tle"
    if action == "info":
        out = [f"{path} ({where})"]
        for i in range(1, wb.Worksheets.Count + 1):
            ws = wb.Worksheets.Item(i)
            ur = ws.UsedRange
            out.append(f"- {ws.Name}: {ur.Address(False, False)} ({ur.Rows.Count} wierszy × {ur.Columns.Count} kolumn)")
        return "\n".join(out)

    ws = _sheet(wb, sheet)
    if action == "read":
        rng = ws.Range(range_) if range_ else ws.UsedRange
        if rng.Count > MAX_CELLS:
            raise ValueError(f"zakres {rng.Address(False, False)} ma {rng.Count} komórek, max {MAX_CELLS} — czytaj kawałkami")
        rows = _grid(rng.Formula if formulas else rng.Value2)
        r0, c0 = rng.Row, rng.Column
        head = "\t".join(["#"] + [_col(c0 + j) for j in range(len(rows[0]) if rows else 0)])
        lines = [f"{ws.Name}!{rng.Address(False, False)} ({where}; daty jako liczby seryjne Excela)", head]
        for i, r in enumerate(rows):
            lines.append("\t".join([str(r0 + i)] + [_fmt(x) for x in r]))
        text = "\n".join(lines)
        if len(text) > MAX_CHARS:
            text = text[:MAX_CHARS] + f"\n… (ucięte, czytaj mniejszy zakres)"
        return text

    if action in ("write", "append", "clear", "add_sheet") and not save and not live:
        raise ValueError("save=false ma sens tylko dla pliku otwartego u człowieka — w tle zmiana by przepadła")

    if action == "write":
        if not range_:
            raise ValueError("podaj range — komórkę początkową (np. B2) albo cały zakres")
        if not isinstance(values, list) or not values:
            raise ValueError("values: lista wierszy, np. [[\"Nazwa\", 12], [\"Suma\", \"=SUM(B1:B1)\"]]")
        grid = [r if isinstance(r, list) else [r] for r in values]
        w = max(len(r) for r in grid)
        if len(grid) * w > MAX_CELLS:
            raise ValueError(f"za dużo komórek naraz (max {MAX_CELLS})")
        target = _put(ws.Range(range_).Cells(1, 1), grid)
        msg = f"wpisano {len(grid)}×{w} do {ws.Name}!{target.Address(False, False)}"
    elif action == "append":
        if not isinstance(values, list) or not values:
            raise ValueError("values: lista wierszy do dopisania pod ostatnim zajętym wierszem")
        grid = [r if isinstance(r, list) else [r] for r in values]
        if len(grid) * max(len(r) for r in grid) > MAX_CELLS:
            raise ValueError(f"za dużo komórek naraz (max {MAX_CELLS})")
        ur = ws.UsedRange
        empty = ur.Count == 1 and ws.Range("A1").Value2 is None
        row = 1 if empty else ur.Row + ur.Rows.Count
        if empty and header:
            grid = [list(header)] + grid
        target = _put(ws.Cells(row, 1), grid)
        msg = f"dopisano {len(grid)} wierszy do {ws.Name}!{target.Address(False, False)}"
    elif action == "clear":
        if not range_:
            raise ValueError("podaj range do wyczyszczenia")
        ws.Range(range_).ClearContents()
        msg = f"wyczyszczono {ws.Name}!{range_}"
    elif action == "add_sheet":
        new = wb.Worksheets.Add(None, wb.Worksheets.Item(wb.Worksheets.Count))
        if name:
            new.Name = name
        msg = f"dodano arkusz {new.Name}"
    else:
        raise ValueError("akcje Excela: info / read / write / append / clear / add_sheet / create")

    if save:
        wb.Save()
        msg += f", zapisano {path.name}"
        if live:
            msg += " (zapisałem też niezapisane zmiany człowieka w tym skoroszycie)"
    else:
        msg += " — NIE zapisane, zmiana widoczna w otwartym Excelu"
    return msg + f" ({where})"


# ---------------------------------------------------------------- Word
def _word(wd, doc, live: bool, path: Path, action: str, text, find, replace, save) -> str:
    where = "w otwartym u człowieka Wordzie" if live else "w tle"
    if action in ("info", "read"):
        paras = doc.Paragraphs.Count
        body = doc.Content.Text.replace("\r", "\n").replace("\x07", "\t").replace("\x0b", "\n")
        head = f"{path} ({where}): {paras} akapitów, {doc.Words.Count} słów, {doc.Tables.Count} tabel"
        if action == "info":
            return head
        if len(body) > MAX_CHARS:
            body = body[:MAX_CHARS] + "\n… (ucięte)"
        return head + "\n\n" + body.strip()

    if not save and not live:
        raise ValueError("save=false ma sens tylko dla dokumentu otwartego u człowieka")
    if action == "replace":
        if not find:
            raise ValueError("podaj find (i replace)")
        if len(find) > 255 or len(replace or "") > 255:
            raise ValueError("find/replace max 255 znaków — dłuższe zmieniaj kawałkami")
        count = doc.Content.Text.count(find)
        if count:
            f = doc.Content.Find
            f.ClearFormatting()
            f.Replacement.ClearFormatting()
            # FindText, MatchCase, WholeWord, Wildcards, SoundsLike, AllForms, Forward, Wrap=1, Format, ReplaceWith, wdReplaceAll
            f.Execute(find, True, False, False, False, False, True, 1, False, replace or "", 2)
        if not count:
            return f"nie znalazłem „{find}” w {path.name} — nic nie zmieniłem"
        msg = f"zamieniono {count}× „{find}” → „{replace or ''}”"
    elif action == "append":
        if not text:
            raise ValueError("podaj text do dopisania")
        doc.Content.InsertParagraphAfter()
        doc.Content.InsertAfter(text)
        msg = f"dopisano {len(text)} znaków na końcu"
    else:
        raise ValueError("akcje Worda: info / read / replace / append / create")

    if save:
        doc.Save()
        msg += f", zapisano {path.name}"
    else:
        msg += " — NIE zapisane, zmiana widoczna w otwartym Wordzie"
    return msg + f" ({where})"


# ---------------------------------------------------------------- wejście
def office(app: str, action: str, file: str, sheet: str | None = None, range: str | None = None,
           values: list | None = None, formulas: bool = False, name: str | None = None,
           text: str | None = None, find: str | None = None, replace: str | None = None, save: bool = True,
           header: list | None = None) -> str:
    app = (app or "").lower()
    if app not in ("excel", "word"):
        raise ValueError("app: excel albo word")
    exts = EXCEL_EXT if app == "excel" else WORD_EXT
    try:
        if action == "create":
            p = _resolve(file, exts, must_exist=False)
            if p.exists():
                raise ValueError(f"{p} już istnieje — nie nadpisuję; edytuj go albo wybierz inną nazwę")
            p.parent.mkdir(parents=True, exist_ok=True)
            with _session(app, None) as (a, _, _live):
                if app == "excel":
                    d = a.Workbooks.Add()
                    if values:
                        _put(d.ActiveSheet.Range("A1"), [r if isinstance(r, list) else [r] for r in values])
                    if name:
                        d.ActiveSheet.Name = name
                    d.SaveAs(str(p), EXCEL_FORMAT.get(p.suffix.lower(), 51))
                else:
                    d = a.Documents.Add()
                    if text:
                        d.Content.Text = text
                    d.SaveAs2(str(p), WORD_FORMAT.get(p.suffix.lower(), 16))
            return f"utworzono {p} (w tle)"
        p = _resolve(file, exts)
        with _session(app, p) as (a, doc, live):
            if app == "excel":
                return _excel(a, doc, live, p, action, sheet, range, values, formulas, name, save, header)
            return _word(a, doc, live, p, action, text, find, replace, save)
    except (ValueError, RuntimeError):
        raise
    except Exception as e:
        raise RuntimeError(_busy(e)) from e


DESCRIPTION = (
    "Excel i Word BEZ otwierania okna i bez łapania focusu (COM w tle) — do czytania i edycji plików .xlsx/.xls/.csv "
    "i .docx/.doc. ZAWSZE to zamiast open + mysz/klawiatura. Plik otwarty u człowieka edytuje się w jego oknie "
    "(widzi zmianę na żywo), inny w ukrytej instancji. file: pełna ścieżka albo nazwa (szuka w Pulpicie/Dokumentach/"
    "Pobranych). Excel: info (arkusze i zakresy), read (sheet, range np. 'A1:D20', bez range = cały używany; "
    "formulas=true pokaże formuły), write (range = komórka startowa, values = lista wierszy; tekst od '=' to formuła), "
    "append (values = wiersze dopisane pod ostatnim zajętym wierszem; header = nagłówek, gdy arkusz pusty), "
    "clear (range), add_sheet (name), create (nowy plik, opcjonalnie values i name arkusza). Word: info, read, "
    "replace (find → replace, wszystkie wystąpienia), append (text na końcu), create (text). save domyślnie true; "
    "save=false tylko dla pliku otwartego u człowieka (zmiana bez zapisu). Najpierw przeczytaj, potem pisz. "
    "Nadpisanie istniejących danych, o które człowiek nie prosił, rób dopiero po jego potwierdzeniu.")

SCHEMA_PROPS = {
    "app": {"type": "string", "enum": ["excel", "word"]},
    "action": {"type": "string", "enum": ["info", "read", "write", "clear", "add_sheet", "replace", "append", "create"]},
    "file": {"type": "string"},
    "sheet": {"type": "string"},
    "range": {"type": "string"},
    "values": {"type": "array", "items": {"type": "array", "items": {"type": ["string", "number", "boolean", "null"]}}},
    "formulas": {"type": "boolean"},
    "name": {"type": "string"},
    "text": {"type": "string"},
    "find": {"type": "string"},
    "replace": {"type": "string"},
    "save": {"type": "boolean"},
    "header": {"type": "array", "items": {"type": "string"}},
}
