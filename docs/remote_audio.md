# Zdalny Phonon i rozpoznawanie mówców

W **Ustawienia → System → Diaryzacja i synteza mowy** wybierz komputer
osobno dla każdej usługi. Zaznaczony przycisk pokazuje zapisany wybór.
Wiersz „Teraz” pokazuje gotowy serwer i jego urządzenie według ostatniego
sprawdzenia co 2 s. „Rezerwa” oznacza, że zadania przejął PC. Przy innym
syntezatorze wybór Phonona zostaje zapisany do jego następnego uruchomienia.

Lista zawiera komputery z Windows z ustawień Basala oraz dodatkowe aliasy
OpenSSH z sekcji „Komputery audio”. Dodanie aliasu audio nie uruchamia
Basala ani nie instaluje modeli. Węzeł trzeba wcześniej przygotować.
Obie usługi przyjmują żądania na PC i odświeżają ustawienia z pliku
`data/remote_audio.json` co sekundę. Każdy klucz jest opcjonalny.

```json
{
  "hosts": ["moj-wezel"],
  "phonon": "moj-wezel",
  "diar": "moj-wezel"
}
```

Wybranie „Ten komputer” lub usunięcie klucza usługi przywraca jej standardowy
tryb lokalny bez restartu. Zdalna synteza dotyczy tylko Phonona, a diaryzacja tylko
trybu `low_latency`. Ustawienia Basala i rozpoznawania mowy są niezależne.

## Sprawdzanie stanu

```powershell
Invoke-RestMethod http://127.0.0.1:47801/health
Invoke-RestMethod http://127.0.0.1:47802/health
```

Pole `remote_host` pokazuje gotowy węzeł. Podczas awarii lub rozruchu jest
puste, a `remote_error` podaje stan połączenia. `vram_mb` w usłudze mówców
to lokalny szczyt pamięci rezerwowanej przez PyTorch.

Każda usługa uruchamia własny proces przez SSH i sprawdza jego dostępność
co 2 s. Po błędzie próbuje ponownie po 5 s. Trzeba jeszcze doliczyć czas
ładowania modelu. Plik `.wigner/audio/disabled` w profilu SSH węzła
wstrzymuje obie usługi zdalne. Usunięcie go pozwala na automatyczny powrót.

* Phonon wysyła tekst i wybrany głos. Przed odtwarzaniem odbiera cały
  fragment. Po błędzie ten sam tekst generuje lokalny proces CPU.
* Nemotron wysyła segmenty mowy z mikrofonu i przy zmianie sesji także
  ostatnią pamięć głosów. Wynik razem ze zaktualizowaną pamięcią wraca
  na PC. Plik `data/speaker-cache.pt`, identyfikator epoki i przypisania
  imion pozostają pod kontrolą PC. Po utracie sesji lokalny model przejmuje
  segment na CUDA, a przy braku CUDA korzysta z CPU. Po powrocie węzła
  wagi wracają do RAM. Dłuższy rozruch może przekroczyć czas oczekiwania
  asystenta na przypisanie mówcy do pierwszej wypowiedzi.

## Pliki na węźle Windows z GTX 980

Skonfiguruj logowanie kluczem i sprawdź klucz hosta. Pracownicy używają
standardowych strumieni SSH. Nie trzeba otwierać portów dla modeli.
W katalogu `%USERPROFILE%\.wigner\audio` znajdują się

* `audio_worker.py` z katalogu `tools` oraz `remote_audio.py`,
  `diar_server.py` i `phonon.py` z głównego katalogu projektu,
* środowisko `env` z Pythonem 3.12, NumPy 2.2.6, SciPy 1.18.1,
  Transformers 5.27.0, safetensors i PyTorch 2.14.1+cu126,
* katalog `nemotron` z lokalną kopią nvidia/Nemotron-3-Diarization
  oraz `phonon` z polskimi wagami Q8, tokenizatorem i katalogiem `voices`,
* `wigner-phonon-sm52.exe` skompilowany dla Maxwell. Biblioteki CUDA 12
  pochodzą z PyTorch. Pracownik ustawia `PTTS_CUDA_GRAPHS=0`.

Ta kompilacja korzysta z ptts 0.8.4 i xn 0.2.15, z Q8 na f32 oraz
`CUDA_COMPUTE_CAP=52`. W kopii xn w `arithmetic.cu` pominięto specjalizacje
half dla cos, sin, exp i log, aby użyć implementacji ogólnych. W
`cuda_backend/mod.rs` funkcja `alloc_uninit` alokuje co najmniej jeden
element dla pustego tensora. Zwykła kompilacja dla RTX 2070 ma inny cel CUDA.
