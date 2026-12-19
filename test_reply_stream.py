import unittest

from brain import ReplyStream


class FirstPhrase(unittest.TestCase):
    def phrases(self, text):
        for chunks in ([text], list(text)):
            spoken = []
            stream = ReplyStream(spoken.append, lambda _: None)
            for chunk in chunks:
                stream.feed(chunk)
            stream.close()
            yield spoken

    def test_short_tail(self):
        for ending in ("Pawle!", "Łukaszu", "szefie.", "Aniu?", "Jean-Luc…"):
            text = "Już to robię, " + ending
            for spoken in self.phrases(text):
                self.assertEqual(spoken, [text])

    def test_vocative_before_next_sentence_or_clause(self):
        for spoken in self.phrases("Już to robię, Pawle! Co dalej?"):
            self.assertEqual(spoken, ["Już to robię, Pawle!", "Co dalej?"])
        for spoken in self.phrases("Już to robię, Pawle, tylko daj chwilę."):
            self.assertEqual(spoken, ["Już to robię, Pawle,", "tylko daj chwilę."])

    def test_no_timer_or_wait_for_full_sentence(self):
        spoken = []
        stream = ReplyStream(spoken.append, lambda _: None)
        for chunk in ("Ustawiam na 18,5 stopnia, ", "bo", " "):
            stream.feed(chunk)
            self.assertEqual(spoken, [])
        stream.feed("t")
        self.assertEqual(spoken, ["Ustawiam na 18,5 stopnia,"])
        stream.feed("ak chcesz.")
        stream.close()
        self.assertEqual(spoken[1], "bo tak chcesz.")

    def test_capital_alone_does_not_prevent_cut(self):
        for spoken in self.phrases("Już to wiem, Kraków jest piękny."):
            self.assertEqual(spoken, ["Już to wiem,", "Kraków jest piękny."])
