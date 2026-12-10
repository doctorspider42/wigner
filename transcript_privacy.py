"""Rozpoznanie hasła kasującego i jego próba, wyłącznie na wyniku Whispera."""
from __future__ import annotations

from threading import Lock, Timer
from time import monotonic

from gate import norm_words

TEST_SECONDS = 20
MAX_SECONDS = 300


def settings(word="", seconds=10, enabled=False):
    if not isinstance(word, str) or type(enabled) is not bool:
        raise ValueError("Niepoprawne ustawienia ochrony transkrypcji")
    word = " ".join(word.split())
    if (enabled or word) and not norm_words(word):
        raise ValueError("Podaj słowo lub całe zdanie rozpoznawane przez Whispera")
    if type(seconds) is not int or not 1 <= seconds <= MAX_SECONDS:
        raise ValueError(f"Wybierz od 1 do {MAX_SECONDS} sekund")
    return {"word": word, "seconds": seconds, "enabled": enabled}


def contains_phrase(text: str, phrase: list[str]) -> bool:
    words = norm_words(text)
    size = len(phrase)
    return bool(size) and any(words[i:i + size] == phrase for i in range(len(words) - size + 1))


class TranscriptPrivacy:
    def __init__(self, config, on_test, on_preview=None):
        self.config = config
        self.on_test = on_test
        self.on_preview = on_preview
        self.lock = Lock()
        self.test = None

    @property
    def active(self):
        return self.config["enabled"] or self.test is not None

    def configure(self, config):
        with self.lock:
            self.config = config

    def start_test(self, word):
        checked = settings(word, enabled=True)
        test = (norm_words(checked["word"]), monotonic() + TEST_SECONDS)
        with self.lock:
            self.test = test
            self.on_test("listening")
        timer = Timer(TEST_SECONDS, self.expire_test, args=(test,))
        timer.daemon = True
        timer.start()

    def expire_test(self, test):
        with self.lock:
            if self.test is test:
                self.test = None
                self.on_test("timeout")

    def matches(self, text):
        config = self.config
        return config["enabled"] and contains_phrase(text, norm_words(config["word"]))

    def preview(self, text, test):
        with self.lock:
            if test is not None and self.test is test and monotonic() < test[1] and self.on_preview is not None:
                self.on_preview(text, True)

    def inspect(self, text, captured_test=None):
        """(Pomiń wypowiedź, czas kasowania). Próba nigdy nie kasuje historii."""
        with self.lock:
            if captured_test is not None and captured_test is not self.test:
                return True, None
            if self.test is not None:
                phrase, deadline = self.test
                expired = monotonic() >= deadline
                if not expired and self.on_preview is not None:
                    self.on_preview(text, False)
                if expired or contains_phrase(text, phrase):
                    self.test = None
                    self.on_test("timeout" if expired else "matched")
                return True, None
            if self.matches(text):
                return True, self.config["seconds"]
            return False, None
