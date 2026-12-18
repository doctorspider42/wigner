"""Obsługa nowego lokalnego formularza Claude Code na Windows.

Używamy wzorców UI Automation tylko na kontrolkach nowej rozmowy. Bez
globalnego Enter, wklejania przez schowek ani klikania w okna zgód.
"""
import ctypes
from ctypes import wintypes
from pathlib import Path
import re
import time

import psutil

LEVELS = {"low": "Low", "medium": "Medium", "high": "High", "xhigh": "Extra", "max": "Max"}


def claude_options(model, effort):
    options = {}
    if model:
        name = re.sub(r"[\s.]+", "-", model.casefold()).removeprefix("claude-")
        name = {"fejbl": "fable", "fae-blue": "fable", "opusie": "opus"}.get(name, name)
        if not re.fullmatch(r"(fable|opus|sonnet|haiku)(-\d+-\d+)?", name):
            raise ValueError("Podaj model Claude Code, np. Fable, Opus, Sonnet lub Haiku.")
        options["model"] = "claude-" + name if "-" in name else name
    if effort:
        if effort not in LEVELS:
            raise ValueError(f"Nieznane myślenie Claude. Wybierz {', '.join(LEVELS)}.")
        options["effort"] = effort
    return options


def _matches(label, model):
    name = re.sub(r"[\s.]+", "-", label.casefold())
    return name == model.removeprefix("claude-") or name.split("-")[0] == model


def _text(value):
    return value.replace("\r\n", "\n").replace("\xa0", " ").strip()


class _NotReady(RuntimeError):
    """Kontrolka nie udostępnia jeszcze potrzebnego wzorca UI Automation."""


def _transient(exc):
    # comtypes przy pustym wskaźniku zgłasza ValueError, a nie COMError.
    return (isinstance(exc, (_NotReady, psutil.Error)) or hasattr(exc, "hresult")
            or isinstance(exc, ValueError) and str(exc) in ("NULL COM pointer access", "NULL pointer access"))


class Composer:
    _hwnd = None
    stage = "open"

    def __init__(self, cwd):
        from comtypes.client import CreateObject, GetModule
        self.ui = GetModule("UIAutomationCore.dll")
        self.client = CreateObject(self.ui.CUIAutomation, interface=self.ui.IUIAutomation)
        self.cwd = Path(cwd)
        self.foreground = ctypes.windll.user32.GetForegroundWindow
        self.foreground.restype = wintypes.HWND
        self.selected = {}

    def _find(self, root, prop, value):
        condition = self.client.CreatePropertyCondition(prop, value)
        return root.FindFirst(self.ui.TreeScope_Descendants, condition)

    def _named(self, root, name):
        return self._find(root, self.ui.UIA_NamePropertyId, name)

    def _value(self, control):
        pattern = control.GetCurrentPattern(self.ui.UIA_ValuePatternId)
        if not pattern:
            raise _NotReady("Brak wartości kontrolki")
        return pattern.QueryInterface(self.ui.IUIAutomationValuePattern)

    def _documents(self):
        # Po znalezieniu formularza trzymaj się jego okna, nawet jeśli np.
        # widżet przejmie fokus. Każdy odczyt ponownie sprawdza proces i URL.
        hwnd = self._hwnd or self.foreground()
        if not hwnd:
            return
        window = self.client.ElementFromHandle(hwnd)
        if not window or psutil.Process(window.CurrentProcessId).name().lower() != "claude.exe":
            return
        ui = self.ui
        docs = window.FindAll(ui.TreeScope_Descendants, self.client.CreatePropertyCondition(
            ui.UIA_ControlTypePropertyId, ui.UIA_DocumentControlTypeId))
        for index in range(docs.Length):
            doc = docs.GetElement(index)
            if not doc:
                continue
            try:
                url = self._value(doc).CurrentValue
            except Exception as exc:
                # Zagnieżdżone podglądy i znikające dokumenty podczas nawigacji.
                if not _transient(exc):
                    raise
                continue
            if url:
                yield hwnd, doc, url.rstrip("/")

    def session_id(self, hwnd):
        try:
            for handle, _, url in self._documents():
                match = re.fullmatch(r"https://claude\.ai/epitaxy/(local_[a-f0-9-]{36})", url)
                if handle == hwnd and match:
                    return match[1]
        except Exception as exc:
            if not _transient(exc):
                raise

    def inspect(self):
        for hwnd, doc, url in self._documents():
            if url != "https://claude.ai/epitaxy":
                continue
            folder = self._named(doc, "Folder: " + self.cwd.name)
            if not folder or not self._named(doc, "Runs on: Local"):
                continue
            prompt = self._named(doc, "Prompt")
            if (prompt and prompt.CurrentControlType == self.ui.UIA_EditControlTypeId
                    and not prompt.CurrentIsOffscreen):
                return hwnd, doc, self._value(prompt)
        return None

    def _controls(self, root, kind):
        ui = self.ui
        items = root.FindAll(ui.TreeScope_Descendants, self.client.CreatePropertyCondition(
            ui.UIA_ControlTypePropertyId, kind))
        for i in range(items.Length):
            yield items.GetElement(i)

    def _picker(self, doc):
        local = self._named(doc, "Runs on: Local")
        if not local:
            raise _NotReady("Claude nie pokazuje lokalnego formularza.")
        group = self.client.ControlViewWalker.GetParentElement(local)
        for button in self._controls(group, self.ui.UIA_ButtonControlTypeId):
            name = button.CurrentName or ""
            if name.startswith("Model: ") and not button.CurrentIsOffscreen:
                label = name.removeprefix("Model: ")
                for level, caption in LEVELS.items():
                    if label.endswith(" " + caption):
                        return button, dict(model=label.removesuffix(" " + caption), effort=level)
                return button, dict(model=label)
        raise _NotReady("Nie znalazłam wyboru modelu w Claude Code.")

    def _action(self, control):
        pattern = control.GetCurrentPattern(self.ui.UIA_InvokePatternId)
        if not pattern:
            raise _NotReady("Nieaktywny przycisk")
        return pattern.QueryInterface(self.ui.IUIAutomationInvokePattern)

    def _invoke(self, control):
        ui = self.ui
        expand = control.GetCurrentPattern(ui.UIA_ExpandCollapsePatternId)
        if expand:
            expand.QueryInterface(ui.IUIAutomationExpandCollapsePattern).Expand()
        else:
            self._action(control).Invoke()

    def _choose(self, hwnd, doc, menu_name, kind, matches, description):
        for _ in range(15):
            items = [item for menu in self._controls(doc, self.ui.UIA_MenuControlTypeId)
                     if menu.CurrentName == menu_name
                     for item in self._controls(menu, kind) if matches(item.CurrentName or "")
                     and not item.CurrentIsOffscreen and item.CurrentIsEnabled]
            if len(items) == 1 and hwnd == self._hwnd:
                self._invoke(items[0])
                return
            time.sleep(.1)
        raise ValueError(f"Nie znalazłam jednoznacznego wyboru {description} w menu Claude.")

    def _configure(self, hwnd, doc, model, effort):
        ui = self.ui
        button, selected = self._picker(doc)
        for key, target in (("model", model), ("effort", effort)):
            if not target:
                continue
            if key == "model":
                matches = lambda label: _matches(label, model)
                satisfied = lambda choice: matches(choice["model"])
            else:
                matches = lambda label: label.removesuffix(" Recommended") == LEVELS[effort]
                satisfied = lambda choice: choice.get("effort") == effort
            if satisfied(selected):
                continue
            if hwnd != self._hwnd:
                raise RuntimeError("Okno Claude się zmieniło.")
            menu_name = button.CurrentName
            self._invoke(button)
            if key == "effort":
                submenu = "Effort " + LEVELS.get(selected.get("effort"), "")
                self._choose(hwnd, doc, menu_name, ui.UIA_MenuItemControlTypeId,
                             lambda name: name == submenu, "Effort")
                menu_name = submenu
            self._choose(hwnd, doc, menu_name, ui.UIA_RadioButtonControlTypeId, matches, target)
            for _ in range(10):
                time.sleep(.12)
                button, selected = self._picker(doc)
                if satisfied(selected):
                    break
            else:
                raise RuntimeError(f"Claude nie potwierdził wyboru {target}.")
        if model and not _matches(selected["model"], model):
            raise RuntimeError("Model Claude zmienił się przy ustawianiu myślenia.")
        self.selected = selected

    def fill(self, message, model="", effort=""):
        deadline = time.monotonic() + 20
        draft_since = None
        last = None
        while time.monotonic() < deadline:
            self.stage = "form"
            try:
                view = self.inspect()
                if not view:
                    time.sleep(.25)
                    continue
                hwnd, doc, value = view
                if self._hwnd and hwnd != self._hwnd:
                    raise RuntimeError("Okno Claude się zmieniło.")
                self._hwnd = hwnd
                # Po przejściu na /epitaxy UIA może przez chwilę zwracać treść
                # poprzedniej rozmowy. Nigdy nie czyść jej w imieniu użytkownika.
                if _text(value.CurrentValue):
                    if draft_since is None:
                        draft_since = time.monotonic()
                    if time.monotonic() - draft_since >= 2:
                        raise ValueError("Szkic Claude nie jest pusty. Nie nadpisuję go.")
                    time.sleep(.25)
                    continue
                if model or effort:
                    self.stage = "model"
                    self._configure(hwnd, doc, model, effort)
                # Przy zmianie folderu Desktop przez chwilę pokazuje stary edytor.
                self.stage = "draft"
                time.sleep(.2)
                view = self.inspect()
                if not view:
                    raise _NotReady("Trwa ładowanie formularza")
                if view[0] != hwnd or _text(view[2].CurrentValue):
                    raise RuntimeError("Formularz Claude zmienił się. Nie nadpisuję szkicu.")
            except Exception as exc:
                if not _transient(exc):
                    raise
                last = exc
                time.sleep(.25)
                continue
            # Nie powtarzaj zapisu po błędzie COM. Mógł już dotrzeć do edytora.
            try:
                view[2].SetValue(message)
            except Exception as exc:
                if not _transient(exc):
                    raise
                # send sprawdzi, czy tekst rzeczywiście się pojawił.
            return hwnd
        raise RuntimeError("Nie znalazłam gotowego formularza Code w wybranym folderze. Nie wysłałam zadania.") from last

    def send(self, hwnd, message):
        self.stage = "verify"
        last = None
        for _ in range(20):
            try:
                view = self.inspect()
                if not view:
                    raise _NotReady("Brak formularza")
                if view[0] != hwnd:
                    raise RuntimeError("Okno Claude się zmieniło. Nie wysłałam szkicu.")
                _, doc, value = view
                button = self._named(doc, "Send")
                if not button or not button.CurrentIsEnabled or button.CurrentIsOffscreen:
                    raise _NotReady("Nieaktywny przycisk Send")
                if self.selected and self._picker(doc)[1] != self.selected:
                    raise RuntimeError("Model lub myślenie Claude uległy zmianie. Nie wysłałam szkicu.")
                if _text(value.CurrentValue) != _text(message) or hwnd != self._hwnd:
                    raise RuntimeError("Treść albo okno się zmieniły. Nie wysłałam szkicu.")
                action = self._action(button)
            except Exception as exc:
                if not _transient(exc):
                    raise
                last = exc
                time.sleep(.2)
                continue
            # Po wywołaniu Invoke sprawdzamy historię, nigdy nie klikamy ponownie.
            self.stage = "send"
            try:
                action.Invoke()
            except Exception as exc:
                if not _transient(exc):
                    raise
            return
        raise RuntimeError("Nie potwierdziłam gotowości szkicu Claude. Sprawdź okno Code.") from last
