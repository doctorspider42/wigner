<div align="center">

<img src="ui/assets/wigner.png" alt="Ikona Wignera: mgławica" width="112">

# Wigner

**Asystent głosowy, który słucha cały czas i sam czai z kontekstu, kiedy mówisz do niego. Bez „hej Siri”.**

*Nazwany na cześć [przyjaciela Wignera](https://pl.wikipedia.org/wiki/Przyjaciel_Wignera): obserwator obserwuje rozmowę w superpozycji „do mnie / nie do mnie”, a pomiar (bramka basala) kolapsuje ją do jednego stanu. Drugi obserwator (Claude) może jeszcze przegłosować wynik.*

![python](https://img.shields.io/badge/python-3.12-3776AB?logo=python&logoColor=white)
![basal](https://img.shields.io/badge/bramka-basal--2.0%204.5B-8A2BE2)
![asr](https://img.shields.io/badge/ASR-Cohere%20Transcribe%202.0%20%7C%20Whisper-00A67E)
![claude](https://img.shields.io/badge/m%C3%B3zg-Claude-D97757)
![status](https://img.shields.io/badge/status-POC-orange)
![gate](https://img.shields.io/badge/trafno%C5%9B%C4%87%20bramki-96%E2%80%9398%25%20(46%20scen.)-brightgreen)
![rust](https://img.shields.io/badge/UI-Rust%202024-000000?logo=rust)
![wgpu](https://img.shields.io/badge/GPU-wgpu%2030%20%C2%B7%20compute-5E3AEE)
![egui](https://img.shields.io/badge/egui-0.37-1F6FEB)
![tts](https://img.shields.io/badge/g%C5%82os-Supertonic%203%20%2F%20SAPI-FF6F3C)
![mcp](https://img.shields.io/badge/MCP-pc%20%2B%20w%C5%82asne%20serwery-0A7EA4)
![vision](https://img.shields.io/badge/widzi-ekran-E040FB)
![updates](https://img.shields.io/badge/aktualizacje-automatyczne-2EA043)
![license](https://img.shields.io/badge/licencja-MIT-blue)

<img src="docs/debug-window.png" alt="Okno debug: Claude myśli, chmura cząsteczek w trybie wiru" width="100%">

*Okno debug w trybie demo: bramka właśnie puściła „Wigner, jaka jutro pogoda”, Claude myśli, a chmura kręci pierścienie.*

</div>

---

## 🧠 Jak to działa

```
🎤 mikrofon ─► Silero VAD ─┬► Whisper large-v3-turbo ─► 📜 bufor 365 dni (SQLite)
   (ciągle,    (tylko gdy  │ (GPU, ~0,5 s / wypowiedź)       „Józef (głos 2): …”
    ~0% CPU)    ktoś mówi) └► 👥 Nemotron 3 Diarization            │
                              (kto mówi, równolegle)              ▼
                                          „Wigner, …”? ──► prosto do mózgu
                                          „dziękuję” / „test, test”? ──► nic (filtr grzeczności)
                                                     │
                                          🚦 basal-2.0 (lokalnie, ~0,35 s)
                                          „czy to było do asystenta?” + weta:
                                          odpowiedź człowiekowi / rozmowa przez telefon
                                                     │ p ≥ 0,3  (≥ 0,15 do 12 s po odpowiedzi)
                                                     ▼
                                          🤖 Claude / Codex (trwała sesja, strumień) — ostatnie 100 wiadomości
                                          + którędy zdanie przyszło (imię / rozmowa / p bramki);
                                          w razie wątpliwości milczy: [CISZA]
                                                     │
                                                     ▼
                                          🔊 TTS (Paulina) + lokalne akcje (⏲️ minutnik)
```

Do chmury leci **tylko** to, co przejdzie bramkę. Cała reszta zostaje na twoim kompie.

## 📊 Wyniki (zmierzone, nie z sufitu)

**Bramka na 46 scenariuszach** ([scenarios.py](scenarios.py)): 36 ręcznie napisanych (rozmowy, telefon, mruczenie pod nosem, TV, dopytki, polecenia bez imienia) plus 10 prawdziwych wpadek z logów, w których Wigner gadał za dużo albo za mało:

| metoda | trafność | fałszywe budzenia | olane komendy |
|---|---|---|---|
| jedno pytanie tak/nie, próg 0,3 | 89% | 5 | 0 |
| 4 pytania + weta (`combine()`), próg 0,3 | 91% | 2 | 2 |
| **+ filtr grzeczności + niższy próg w oknie rozmowy** | **96–98%** | **0** | **1–2** |

> ⚠️ Uczciwie: „Kiedy są imieniny Haliny?” siedzi na samym progu (p 0,29–0,31 między przebiegami), więc raz jest 98%, a raz 96%. Progi dobrane na tych samych scenariuszach, więc to optymistyczne. Prawdziwy test to tydzień z mikrofonem i [data/gate_log.jsonl](data/gate_log.jsonl).

### 🤫 Kiedy Wigner się odzywa (a kiedy gryzie się w język)

Wcześniej przez 20 s po każdej odpowiedzi **wszystko** leciało prosto do mózgu, a mózg zamiast milczeć komentował („Ha, no cóż, to chyba nie było do mnie…”). W logach `[CISZA]` padło przez wszystkie sesje **raz**. Teraz działa to tak:

| zdanie | co się dzieje |
|---|---|
| „Wigner, …” (też przekręcone: „Wignar”, „Wigran”) | prosto do mózgu, bez bramki |
| samo „dziękuję”, „dzień dobry”, „ok”, „test, raz dwa” | **nic**, mózg tego nawet nie widzi (to też ulubione halucynacje Whispera) |
| do 12 s po odpowiedzi | bramka z progiem **0,15**: „a jabłko?” przejdzie, „dupa” już nie |
| poza tym | bramka z progiem **0,3** |
| mózg | dostaje informację, którędy zdanie przyszło (imię / rozmowa / p bramki), i ma twarde reguły na `[CISZA]`: grzeczności, testy, rzucone słowa, rozmowy z kimś innym, wątpliwości bez imienia. Nigdy nie komentuje, że coś nie było do niego |

Prompt sprawdzony na prawdziwym Claudzie: **8/8**. Milczy na „Dupa.”, „Test, test, kurwa, przestań”, „Co jest?” i rozmowę o kluczykach, a dalej odpowiada na dopytanie o żółtka, nowe pytanie w rozmowie, pytanie bez imienia i powitanie po imieniu.

#### ↩️ „Wigner?” — drugie podejście

Bramka czasem się pomyli i przemilczy prośbę. Wtedy nie trzeba jej powtarzać, wystarczy zawołać:

> 🧑 „Zgaś światło.” *(bramka: nie do mnie)*<br>
> 🧑 „Wigner?”<br>
> 🤖 „Sorry, nie załapałem, że to do mnie. Już gaszę.”

Na początek sesji model i operator dostają **100 ostatnich wiadomości** z rozmowy i czatu (`RECENT_MESSAGES` w `brain.py`). Do tego dochodzi najwyżej pięć odgłosów otoczenia. Długość przerwy nie wpływa na wybór wiadomości. W kolejnych turach Claude i Codex dostają bieżącą wypowiedź oraz nowe lub zmienione wpisy. Po odświeżeniu sesji Wigner odtwarza kontekst z bazy. SQLite domyślnie przechowuje 365 dni (`RETENTION_MIN` w `transcript.py`). Plik pomocniczy `transcript_full.txt` nadal obejmuje ostatnią dobę.

Po samym zawołaniu asystent sprawdza, co w ostatniej minucie przemilczał: i to, co odrzuciła bramka, i to, na co sam mózg odpowiedział `[CISZA]`. Wołanie („Wigner?”, „Wigner, halo?”, „Wignar, w sensie ty”, „to było do ciebie”) daje mózgowi znać: ta prośba była do ciebie, zrób ją teraz. Kiedy nic nie przepadło albo już odpowiedział, mówi tylko „Słucham?”. Sprawdzone na prawdziwym Claudzie: **4/4** (przegapione pytanie, przegapiony minutnik, samo wołanie w ciszy, wołanie po już obsłużonej prośbie).

### Wyszukiwanie w pamięci

Zapytaj np. „Wigner, jaki samochód oglądaliśmy w zeszłym miesiącu?”. Gdy w bieżącym kontekście brakuje odpowiedzi, model może wywołać `search_memory` z serwera MCP `pc`. Narzędzie zwraca do 5 fragmentów domyślnie, maksymalnie 10. Można ograniczyć wyniki do dni od `date_from` do `date_to` włącznie (lokalne daty `YYYY-MM-DD`).

Gdy pytasz o konkretną godzinę, `search_memory` przyjmuje samo `at` w lokalnym formacie `YYYY-MM-DD HH:MM`. Czyta bezpośrednio transkrypcję z 30 minut przed i po wskazanym czasie, bez uruchamiania modelu wektorowego. Zwraca do 4 wypowiedzi na jednostkę `limit` i podaje rzeczywisty czas najbliższej. Wyszukiwanie po temacie działa w osobnym procesie. Po przekroczeniu 10 s Wigner ponawia próbę wyłącznie po słowach z limitem 4 s.

Wyszukiwanie słowne SQLite FTS5 działa bez wag. Aby włączyć również wyszukiwanie po znaczeniu na nowej instalacji, uruchom raz `.venv\Scripts\python.exe conversation_memory.py`. Pobierze tokenizer i model ONNX Q8 (ok. 590 MB) według `memory_model.json`. Obliczenia odbywają się lokalnie na CPU. Wybrane fragmenty dostaje skonfigurowany model rozmowy, który może działać w chmurze.

Podczas ciszy Wigner indeksuje zakończone dwuminutowe odcinki, dzieląc dłuższe wypowiedzi na części. Pomija samodzielne odgłosy otoczenia. Indeks tekstowy powstaje pierwszy, wektory uzupełniają się od najnowszych rozmów. Po restarcie praca jest wznawiana. Usunięcie wypowiedzi z bazy usuwa też powiązane fragmenty i wektory. Pozostałe wypowiedzi z tego odcinka wracają po ponownym zindeksowaniu.

Whisper potrafi zrobić z „zgasisz mi światło” coś w rodzaju **„zgadzisz mi się wiatrmo”**. Mózg czyta taki bełkot „na głos w myślach” i dopasowuje go do tego, co umie zrobić. Jeśli jest jedno sensowne odczytanie, wykonuje je i mówi, co zrozumiał. Bełkot bez sensu i bez imienia dalej kończy się `[CISZA]`. Powtórka prawdziwej wpadki z logów: **3/3**.

> 🧑 „Zgadzisz mi się wiatrmo?”<br>
> 🤖 „Gaszę światło.”

W oknie rozmowy (12 s po odpowiedzi) bramka nie ma szans na bełkocie: „jednak zaświeć z powrotem” Whisper zapisał jako **„Właś wiedziałeś po obrotach”** (p = 0.05). Dlatego, gdy Whisper sam jest niepewny (średni logprob poniżej -0,8, zmierzone na 100 nagraniach), a słów jest co najmniej dwa, decyzję podejmuje mózg z adnotacją: „zaraz po akcji taki bełkot to najczęściej jej cofnięcie”. Wyraźne „Dupa.” (-0,57) dalej odpada na bramce. Test na prawdziwym Claudzie, dwa przebiegi po **4/4**: przekręcone „jednak zaświeć” zapala z powrotem, a szum i bełkot bez związku (też zaraz po zgaszeniu) kończą się `[CISZA]`.

Podnoszenie progu nic nie dawało: przy 0,45 bramka gubiła prawdziwe dopytania („Czekaj, ile tych żółtek?” ma p = 0,39), a grzeczności i tak miały 0,3–0,6. Dlatego zamiast progu jest filtr i osobny tryb rozmowy.

**Pełny pipeline na scence audio** (7 wypowiedzi: rozmowa przy kawie → komendy → mruczenie → dopytka): **7/7** dobrych decyzji.

| etap | czas | gdzie |
|---|---|---|
| Whisper large-v3-turbo (int8_float16) | ~0,5 s na wypowiedź | RTX 2070 |
| basal-2.0 4.5B Q5_K_M (4 pytania) | ~0,35 s | RTX 2070 przez Ollamę |
| mózg: trwała sesja Claude Sonnet 5.5 / Codex, strumień | pierwsze słowo 0,5–1,3 s (pierwsza tura ~2 s) | chmura |

**Zasoby:** VRAM w szczycie ~6,5 GB z 8 GB, razem z tym, co już siedziało na karcie (~2,9 GB). GPU ma krótkie skoki przy mowie, w ciszy praktycznie stoi.

## 🚀 Start

### 🪄 Instalator: Wigner budzi się z pyłu

![setup](docs/setup.png)
<sub>Powitanie z imieniem do edycji · test mikrofonu · instalacja, w której pył skleja się w kulę · gotowe.</sub>

```powershell
git clone https://github.com/doctorspider42/wigner; cd wigner
cargo build --release --manifest-path ui\Cargo.toml -p wigner-setup; ui\target\release\wigner-setup.exe
```

Potrzebujesz Gita, [Rusta](https://rustup.rs) i Pythona 3.12. Resztę instalator dociąga sam.

Zamiast paska postępu jest chmura cząstek: na starcie to rozsypany pył, a z każdym pobranym modułem kolejne drobiny lecą na swoje miejsce. Sześć ekranów:
1. **Powitanie**: imię asystenta (to, na które będzie reagował) i folder.
2. **Moduły** na orbicie kuli: Słuch, Bramka (basal + Ollama), Mózg (Claude albo Codex), Głos (Supertonic), Chmura. Wykrywa, co już jest (ptaszek zamiast rozmiaru), liczy, ile zostało do pobrania, i pokazuje GPU.
3. **Słuch**: które modele mowy pobrać i którego używać (ta sama lista co w Preferencje → Słuch, [niżej](#-słuch-wymienne-modele-mowy-whisper-albo-cohere)).
4. **Mikrofon**: żywy poziom w pierścieniu słupków wokół kuli (WASAPI). Mikrofon zapisuje się po nazwie (`device_name`), a asystent sam dopasuje go do swojego indeksu MME.
5. **Instalacja**: Wigner mówi, co robi („Uczę się słuchać…”), a postęp to przyrost katalogów, więc działa z uv, hf i ollamą. Każdy krok najpierw sprawdza, czy już stoi, dlatego instalator można puścić drugi raz „na naprawę”. Log idzie do `data\setup.log`, a przy błędzie jest „Ponów”.
6. **Gotowe**: z Windows (skrót w Autostarcie), chmura na pulpicie, na wierzchu, gdy mówi. Do tego skrót **Wigner** w menu Start (`start.ps1 -Widget [-Tts]`).

**Ile to zajmuje:** ok. 15 GB w folderze aplikacji i ok. 5 GB współdzielone z resztą komputera:

| element | rozmiar | gdzie |
|---|---|---|
| `.venv` (asystent, Whisper, bramka) | ~3 GB | folder aplikacji |
| `.venv-tts` (głos: torch cu124 + Supertonic) | ~5,7 GB | folder aplikacji |
| build widgetu (`ui\target\release`) | ~2,2 GB | folder aplikacji (same exe to 50 MB, reszta przyspiesza przebudowę przy aktualizacji) |
| Supertonic 3 + pliki basala | ~0,4 GB | folder aplikacji |
| model mowy: Whisper large-v3-turbo / Cohere 2.0 | 1,6 / 4,3 GB | cache Hugging Face, wspólny |
| `.venv-asr` (silnik Cohere: torch cu126 + transformers), tylko z Cohere | ~4,6 GB | folder aplikacji |
| bramka basal (wagi) | 3,4 GB | Ollama, wspólna |

GGUF bramki (3,4 GB) jest pobierany tylko po to, żeby wczytać go do Ollamy, i zaraz potem idzie do kosza. W trybie Ollamy basal czyta z dysku tylko tokenizer, szablon i kalibrację. Sprawdzone: bramka bez tego pliku daje identyczne p na wszystkich 46 scenach (różnica ≤ 0,01, tyle samo co między dwoma przebiegami z plikiem). Druga instalacja na tym samym komputerze w ogóle go nie pobiera, bo Ollama już ma model.

**Dev bez instalowania:** `ui\target\release\wigner-setup.exe --shortcut` robi sam skrót **Wigner** w menu Start, wskazujący na to repo. PowerToys Run (Alt+Space) i wyszukiwarka Windows od razu go widzą. Gdy Wigner już chodzi, ten sam skrót nie odpala drugiej kopii, tylko otwiera ustawienia.

Bez okna: `wigner-setup --check` wypisuje, co jest, a `--auto` instaluje z obecnymi ustawieniami. Zrzuty bez klikania: `--screen 0..5 [--progress 0.6] --shot plik.pam`. Potrzebny jest Python 3.12 (`py -3.12`), resztę (uv, Ollamę przez winget) instalator dociąga sam.

### 🔄 Aktualizacje same z siebie

Instalacja to zwykły klon tego repo, więc aktualizacja to `git pull` plus przebudowa tylko tego, co się zmieniło:

1. **Widget sprawdza** co 6 godzin (pierwszy raz 90 s po starcie), czy na `origin/main` jest coś nowego (`git fetch` w tle).
2. **Czeka na ciszę**: aktualizacja rusza dopiero, gdy od 2 minut nikt nie mówi i asystent nie myśli. Nie przerwie ci rozmowy restartem.
3. **`wigner-setup --update`** kopiuje się do `%TEMP%` (bo `cargo` musi nadpisać jego exe), zamyka stos jak „Zakończ” w trayu i robi `git merge --ff-only`. Potem doinstalowuje zależności, jeśli zmienił się `requirements.txt`, i przebudowuje UI, jeśli zmieniło się coś w `ui/`. Na koniec stawia z powrotem to, co chodziło (z głosem albo bez).

| Sytuacja | Co robi |
|---|---|
| już aktualna | nic, kończy w sekundę |
| lokalne zmiany w plikach repo | **nie rusza**, pisze w logu, co jest zmienione |
| twoje commity, których nie ma na GitHubie | **nie rusza** (ktoś tu programuje) |
| asystent rozmawiał w ostatnich 2 min | odkłada (chyba że `--force` albo „aktualizuj teraz”) |
| błąd budowania | i tak stawia stos ze starym widgetem, błąd ląduje w logu |

W preferencjach, w sekcji **aktualizacje**, widać wersję (hash i data), stan („aktualna” / „jest nowa wersja (3 zmiany)”) oraz przełącznik **automatycznie** i przycisk „aktualizuj teraz”. Log zapisuje się w `data\update.log`, a wynik ostatniej aktualizacji w `data\update.json`. Ręcznie: `ui\target\release\wigner-setup.exe --update [--force]`.

### Ręcznie

```powershell
# 1. środowisko (ścieżka do venva musi być krótka — Windows ma limit 260 znaków)
python -m uv venv .venv; python -m uv pip install --python .venv\Scripts\python.exe -r requirements.txt

# 2. model bramki
.venv\Scripts\hf.exe download Remek/basal-2.0-4.5B-GGUF basal-2.0-4.5B-Q5_K_M.gguf Modelfile.Q5_K_M CALIBRATION.json CALIBRATION.ollama.json basal.json chat_template.jinja generation_config.json tokenizer.json tokenizer_config.json --local-dir models\basal-2.0-4.5B-GGUF
cd models\basal-2.0-4.5B-GGUF; ollama create basal-2.0-4.5b:q5_k_m -f Modelfile.Q5_K_M; cd ..\..

# 3. jazda
.venv\Scripts\python assistant.py --list-devices
.\start.ps1 -Device 4
```

Wymaga zalogowanego [Claude Code](https://claude.com/claude-code) (albo [Codexa](https://github.com/openai/codex), jeśli wybierzesz go jako mózg). Leci na subskrypcji, bez klucza API.

### Zdalna bramka Basal

W **Preferencje → System → Zdalna bramka Basal** dodaj alias SSH, wybierz system i włącz przełącznik. Przycisk **Wyżej** zmienia kolejność. Kosz usuwa wpis z listy bez kasowania plików na drugim komputerze. Zmiany działają od razu. Przy pierwszym starcie Wigner przenosi poprzedni wpis z `data/mac_host` wraz z ustawieniem przełącznika.

Wszystkie dostępne komputery uruchamiają model, więc każdy potrzebuje pamięci. Pierwszy gotowy dostaje tekst z kontekstem rozmowy i pytaniami przez SSH. Pozostałe są rezerwą. Gdy połączenie padnie, Wigner ponawia klasyfikację na kolejnej gotowej maszynie, o ile został czas na odpowiedź. Ostateczną rezerwą jest ten komputer. Załadowanie lokalnego modelu może wydłużyć pierwszą odpowiedź. Wigner ponawia połączenia w tle i wraca do pierwszego gotowego hosta. Wyłączenie funkcji lub nasłuchu kończy zdalne procesy. Mikrofon, rozpoznawanie mowy, głos i wykonywanie akcji zostają lokalnie.

**Przygotowanie komputera do pracy przez SSH**

1. Skonfiguruj logowanie kluczem i zweryfikuj klucz hosta. Polecenie `ssh -o BatchMode=yes ALIAS` powinno działać bez pytania o hasło. Użytkownika i port ustaw w konfiguracji SSH. Dodawaj tylko zaufane maszyny.
2. Na maszynie z Windows, macOS albo Linux utwórz katalog `.wigner` w katalogu domowym użytkownika SSH. Skopiuj do niego [basal_worker.py](tools/basal_worker.py) i folder `models/basal-2.0-4.5B-GGUF` z PC, tak by plik `basal.json` leżał w `.wigner/basal-2.0-4.5B-GGUF/`.
3. W katalogu `.wigner` wykonaj `uv venv --python 3.12` oraz `uv pip install https://github.com/rkinas/basal/archive/refs/tags/v2.8.1.tar.gz`. Zainstaluj Ollamę i przygotuj w niej model `basal-2.0-4.5b:q5_k_m` dla tego użytkownika, tak jak na komputerze głównym. Na Windows domyślnym katalogiem po zalogowaniu przez SSH powinien być profil użytkownika.
4. Wigner sam uruchamia pracownika przez SSH. Porty 47810 i 47814 muszą być wolne na zdalnym komputerze. Obie usługi słuchają tylko na 127.0.0.1.

### Rozpoznawanie mowy przez SSH

W **Preferencje → System → Rozpoznawanie mowy** wybierz jeden komputer z listy albo **Ten komputer**. Wybór jest niezależny od przełącznika Basala. Gdy wybrany jest model `whisper-large-v3-turbo`, przez osobny tunel SSH do wskazanego komputera trafiają fragmenty audio (PCM 16 kHz, mono) i, tylko w przypadku Whispera, ewentualna podpowiedź tekstowa. Obejmuje to też dyktowanie i rozpoznawanie przerwań. Skrypt nie zapisuje nagrań. Pozostałe komputery z listy nie dostają audio.

W polu **Model zdalny** możesz wybrać Whisper Turbo, Cohere 2.0 nano lub pełny Cohere 2.0. Lokalnym modelem rezerwowym jest Whisper large-v3-turbo. Cohere działa w trybie dosłownym. Zwraca jeden segment na fragment audio, bez czasów poszczególnych słów, co może ograniczyć przypisywanie słów do mówców.

**Cohere 2.0 i nano** wymagają GPU z MPS lub CUDA. Do `~/.wigner` skopiuj [cohere_worker.py](tools/cohere_worker.py) i [whisper_worker.py](tools/whisper_worker.py), który obsługuje wspólny serwer na porcie 47815. W tym katalogu na Apple Silicon wykonaj

```sh
uv venv --python 3.12 cohere-env
uv pip install --python cohere-env/bin/python torch==2.15.0 transformers==5.27.1 numpy
cohere-env/bin/python -c "from huggingface_hub import snapshot_download; snapshot_download('CohereLabs/cohere-transcribe-2.0-nano', local_dir='cohere-nano')"
```

Dla pełnego Cohere 2.0 pobierz wagi do osobnego katalogu. Wigner uruchamia tylko wybrany wariant.

```sh
cohere-env/bin/python -c "from huggingface_hub import snapshot_download; snapshot_download('CohereLabs/cohere-transcribe-2.0', local_dir='cohere-full')"
```

Na komputerze z kartą NVIDIA użyj wersji PyTorch z CUDA. W Windows interpreter znajduje się w `cohere-env/Scripts/python.exe`. Po instalacji Wigner uruchamia model z lokalnych plików przez SSH.

**Whisper Turbo** — na komputerze docelowym w `~/.wigner` umieść [whisper_worker.py](tools/whisper_worker.py) i utwórz środowisko `uv venv --python 3.12 whisper-env`. Skrypt używa lokalnego portu 47815. Model trzeba pobrać raz na konto użytkownika SSH.

- **Apple Silicon** — `uv pip install --python whisper-env/bin/python mlx-whisper`, następnie `whisper-env/bin/python -c "from huggingface_hub import snapshot_download; snapshot_download('mlx-community/whisper-large-v3-turbo')"`.
- **Windows lub Linux** — w środowisku `whisper-env` zainstaluj `faster-whisper` i wykonaj `python -c "from faster_whisper.utils import download_model; download_model('large-v3-turbo')"`. Dla GPU potrzebne są również biblioteki CUDA wymagane przez CTranslate2.

Na głównym komputerze zostaw zainstalowany model lokalny. Po rozgrzaniu zdalnego silnika lokalny Whisper przenosi wagi z GPU do RAM. Po utracie połączenia przywraca je i rozpoznaje ten sam fragment. Po ponownym połączeniu kolejne wypowiedzi wracają na wybrany komputer. Wyłączenie nasłuchu zamyka tunel. Inne modele i tryb `--wav` korzystają z lokalnego rozpoznawania mowy.

### Włączanie i wyłączanie usług na Macu

Otwórz **Wigner** przez Spotlight albo z `~/Applications/Wigner.app`. **Wyłącz** zatrzymuje Basala i zdalne rozpoznawanie mowy na tym Macu. Wigner na PC nadal działa i przełącza się na rezerwę. **Włącz** pozwala mu ponownie uruchomić usługi przy następnej próbie połączenia. Wyłączenie przetrwa restart. Aplikacja nie zmienia ustawień SSH ani zwykłej Ollamy.

Do instalacji na kolejnym Macu skopiuj oba skrypty serwerów i [wigner_mac.applescript](tools/wigner_mac.applescript) do `~/.wigner`. Uruchom `mkdir -p ~/Applications` i `osacompile -o ~/Applications/Wigner.app ~/.wigner/wigner_mac.applescript`. Z terminala ten sam efekt da `touch ~/.wigner/disabled` (wyłącz) lub `rm -f ~/.wigner/disabled` (włącz).

## 👂 Słuch: wymienne modele mowy (Whisper albo Cohere)

Model, który zamienia mowę na tekst, to zwykłe ustawienie, a nie zmiana w kodzie. Wybierasz go w instalatorze (krok **Słuch**) albo później w **Preferencje → Słuch**: ✓ przełącza od razu, bez restartu (nowy model wstaje obok starego i dopiero wtedy go podmienia), ↓ pobiera z paskiem postępu, kosz usuwa. Instalator niczego nie pakuje, tylko pobiera to, co zaznaczysz.

| model | pobranie | VRAM | dla kogo |
|---|---|---|---|
| ⭐ **Cohere Transcribe 2.0** (2B, Apache 2.0) | 4,3 GB + silnik 4,6 GB | ~4,5 GB | najcelniejszy po polsku, nie zmyśla w ciszy |
| Cohere Transcribe 2.0 nano (450M) | 0,9 GB + silnik | ~1 GB | słabsze GPU, obok bramki bez ścisku |
| Whisper large-v3-turbo | 1,6 GB | ~1 GB | domyślny, szybki, lepiej łapie obce nazwy |
| Whisper large-v3 | 3,1 GB | ~2 GB | dokładniejszy Whisper |

**Benchmark na RTX 2070 (ok. 3 h polskiego audio na model), WER:**

| zbiór | Cohere 2.0 | Whisper large-v3 | Whisper turbo |
|---|---|---|---|
| FLEURS | **2,51%** | 4,62% | 5,31% |
| MLS | **3,27%** | 4,91% | 4,69% |
| TEDx | **4,71%** | 5,76% | 5,88% |
| nagranie 33 min | **3,04%** | 5,63% | 7,40% |

Jak to jest poskładane:
- **[asr_models.json](asr_models.json)** to lista modeli: id, silnik, repo na Hugging Face, rozmiar, VRAM, licencja, opis. Nowy model = nowy wpis.
- Przy długiej wypowiedzi Whisper po co najmniej 18 sekundach nagrania może rozpoznać początek w tle. Zaczyna po wznowieniu mowy po krótkiej pauzie. Dopiero po zakończeniu wypowiedzi Wigner sprawdza połączony tekst i przekazuje go dalej. Zdarzenie `asr_timing` mierzy czas oczekiwania na dostęp do modelu, rozpoznawanie, oczekiwanie na mówców oraz liczbę sekund audio rozpoznanych wcześniej.
- **[asr.py](asr.py)** to wspólny interfejs (`Engine.segments(audio)`), instalacja i usuwanie. Whisper chodzi w procesie asystenta (faster-whisper). Cohere potrzebuje torcha z CUDA i świeżego transformers, więc ma własny venv `.venv-asr` (na Pythonie od uv, bo torch z pipa na Pythonie z Condy pada na DLL-ach) i serwer [asr_server.py](asr_server.py) (pierwszy wolny port od `127.0.0.1:47803`). Asystent sam go odpala i zamyka, a przy powrocie na Whispera albo wyłączeniu słuchu zwalnia VRAM. Serwer pilnuje procesu asystenta (`--parent`) i kończy się razem z nim, więc po wywrotce nie zostaje sierota trzymająca kartę.
- **Szybkość Cohere:** zwykłe `generate()` daje ~2,5 s na 10-sekundowe zdanie (narzut Pythona w dekoderze). Statyczny cache + `torch.compile` (`triton-windows`) i dopełnianie audio do kubełków po 5 s dają **0,43–0,47 s** na 8–12 s prawdziwej mowy z mikrofonu Wignera (RTX 2070; Whisper turbo na tych samych nagraniach: 0,35–0,46 s). Cała robota na GPU idzie jednym wątkiem serwera: skompilowany graf jest związany z wątkiem, który go nagrał, a wątek na żądanie HTTP dawał 1,5 s zamiast 0,45 s.
- **Rozgrzewka obok, nie zamiast:** skompilowany silnik rozgrzewa kubełki 5–35 s w drugim procesie, a stary dalej słucha. Przy zmianie z Whispera na Cohere słucha Whisper; przy starcie od razu na Cohere słucha tymczasowy serwer bez kompilacji (~1,7 s na zdanie na nano). Podmiana następuje dopiero, gdy wszystkie kubełki są gotowe, więc żadne zdanie nie trafia w trwającą kompilację. W **Preferencje → Słuch** widać wtedy `rozgrzewam nano 3/7`. Skompilowane grafy lądują w `.venv-asr/compile-cache`, więc kolejny start jest krótszy (na nano 90 → 66 s), ale resztę czasu zjada śledzenie dynamo i nagrywanie grafów CUDA, których cache nie przechowuje. Odpadły: wątek bez kompilacji w tym samym procesie (bił się z inductorem o GIL i stan `generate()`, zdania po 10–45 s) i Whisper na CPU jako zastępca (17 s na zdanie).
- **VRAM:** przed każdym wczytaniem asystent sprawdza wolną pamięć karty (`nvidia-smi`). Gdy dwie kopie się nie zmieszczą, stary silnik idzie w odstawkę i nowy rozgrzewa się w przerwach między zdaniami (wtedy zdanie trafiające w kompilację czeka). Gdy model nie zmieści się nawet po zwolnieniu obecnego, Słuch pokazuje żółty trójkąt z brakującymi GB i nie da go wybrać, a zapisany w ustawieniach model, który nie wchodzi, przy starcie zastępuje Whisper z komunikatem. Bez cichego wylewania do pamięci współdzielonej Windowsa, przy którym zdania trwały kilka–kilkanaście sekund. 2B w fp16 to ~4,5 GB, więc na 8-gigowym RTX 2070 obok bramki basal i diaryzacji wchodzi tylko nano (~1 GB).
- **Bez „yyy”:** przełącznik w Preferencje → Słuch włącza tryb `clean` Cohere (wycina wtrącenia i powtórzenia).
- Cohere nie zwraca czasów słów ani `no_speech_prob`, więc dopasowanie odgłosów do słów i podział długiej wypowiedzi między mówców są przy nim grubsze.

```powershell
.venv\Scripts\python asr.py list                                   # co jest na dysku
.venv\Scripts\python asr.py install cohere-transcribe-2-nano       # pobierz (też silnik, jeśli go nie ma)
.venv\Scripts\python asr.py transcribe cohere-transcribe-2 nagranie.wav
```

## 🌫️ Chmura prosto na pulpicie (widget + tray)

![moods](docs/moods.png)
<sub>👂 nasłuch · 🧠 Claude myśli · 🔊 mówi. Te same cząsteczki, tylko inny cel, kolor i siły.</sub>

```powershell
cd ui; cargo run --release -p wigner-widget       # albo: ..\start.ps1 -Widget
```

Bez ramki, bez paska zadań, z **prawdziwą przezroczystością** (DX12 + DirectComposition): widać tapetę między iskrami, a kliki obok kuli przelatują do pulpitu. Klik w samą kulę otwiera [czat](#-czat-i-historia-pisz-zamiast-mówić), prawy klik preferencje. Domyślnie siedzi w prawym dolnym rogu, **pod wszystkimi oknami**, jak naklejka na tapecie.

**Tray** (fioletowa kulka obok zegara): podwójny klik albo prawy klik → menu:

| | |
|---|---|
| Czat (`Ctrl+Alt+Space`) | wysuwa [czat z historią](#-czat-i-historia-pisz-zamiast-mówić) obok chmury |
| ⚙ Preferencje… | na wierzchu (nigdy / gdy myśli / gdy do niego / zawsze), wielkość na pulpicie, liczba cząsteczek, jasność, iskry, smugi, obrót, napisy, „wróć do rogu”, **imię asystenta, mikrofon** |
| Pokaż chmurę | chowa chmurę bez zamykania |
| Zablokuj pozycję | odznaczone: chmurę da się chwycić i przeciągnąć, gdzie chcesz; zaznaczone: klik w kulę tylko otwiera czat |
| Okno debug | odpala `wigner-debug.exe` obok |
| Zakończ | zapisuje i zamyka **cały Wigner**: widget, asystenta z mózgiem i narzędziami, serwer głosu i bramkę `basal-serve` (szukane po portach 8000 i 47801, ok. 1,5 s). Ollamy nie rusza |

### 💬 Czat i historia: pisz zamiast mówić

<img src="docs/chat.png" alt="Czat Wignera: jeden wątek z bąbelkami (pisane, mówione, odpowiedzi) i zwiniętą rozmową w pokoju" width="420">

Czasem gadać się nie da (dziecko śpi, open space, call), a czasem chcesz zobaczyć, co Wigner odpowiedział 10 minut temu. Do tego jest panel czatu, który **wyrasta z kuli**:

| jak otworzyć | |
|---|---|
| klik w kulę | po najechaniu pod kulą pojawia się „napisz”, klik wysuwa panel obok chmury |
| `Ctrl+Alt+Space` | globalny skrót z dowolnego okna, drugi raz chowa (Win+Shift+W i podobne bywają zajęte) |
| tray → Czat | jak wyżej |
| `Esc` / klik obok / ✕ | zwija (przypięty 📌 zostaje na wierzchu) |

- **Jeden wątek, jak w komunikatorze.** Nie ma „nowych tematów”, więc nie ma zakładek: na start ładuje się ostatnie ~120 linii, a starsze **dociągają się stronami przy przewijaniu do góry** (widok nie skacze), aż do początku bufora (365 dni). Nic nie wisi w pamięci na zapas.
- Twoje zdania po prawej (szare = powiedziane, z ikonką mikrofonu i imieniem z diaryzacji; niebieskie = napisane), Wigner po lewej w ramce. Trzy bursztynowe kropki = myśli, odpowiedź rośnie zdanie po zdaniu. Po przerwie > 15 min stoi separator z godziną.
- **Tylko rozmowa z Wignerem.** W wątku są zdania z jego imieniem, napisane w czacie i te, na które naprawdę odpowiedział albo coś zrobił. Przepuszczone przez bramkę, ale przemilczane przez mózg ([CISZA]), zostają gadaniem w pokoju. Ikonka 👥 w nagłówku odsłania resztę (zwinięte pigułki do rozwinięcia). Asystent filtruje już w bazie (kolumna `to_me`), więc doczytywanie nie przewala gadania pod nosem.
- **Pisanie:** `Enter` wysyła, `Shift+Enter` to nowa linia. Tekst idzie do mózgu **bez bramki**, jak „Wigner, …”, a mózg widzi go jako `CZŁOWIEK (napisał w czacie)`. Szybkie komendy („zgaś światło”) działają tak samo jak głosem.
- **Wtrąć się** zaprasza Wigner do rozmowy nawet w ciszy. Korzysta z tej samej sesji, modelu, pełnego profilu i pamięci co zwykłe pytanie. Do modelu trafia taki sam kontekst rozmowy (do 100 ostatnich wiadomości, w tym rozmowy w pokoju ukryte w czacie, oraz do 5 odgłosów). Szkic i załącznik zostają w polu. Przycisk działa niezależnie od automatycznych wtrąceń.
- **Mikrofon** uruchamia dyktowanie do pola wiadomości. Whisper dopisuje krótkie fragmenty podczas mówienia. Kliknij stop, popraw tekst i wyślij go Enterem.
- **🔊 / 🔇** obok imienia Wignera to ten sam przełącznik co „Odpowiadaj głosem” w trayu: wyłączony = odpowiedź tylko na ekranie.
- **Ikona mikrofonu** obok głośnika w nagłówku czatu albo **Nasłuchuj** w trayu i w **Preferencje → Asystent → Mikrofon**. Wyłączenie zamyka wejście audio, zwalnia Whispera i wstrzymuje bramkę, w tym jej rozgrzewanie. Przy lokalnej bramce w Ollamie zwalnia też jej model. Nadal można pisać w czacie. Ustawienie przeżywa restart, a powrót do nasłuchu wymaga ponownego załadowania Whispera.

Zaznacz fragment wiadomości myszą albo kliknij słowo dwukrotnie. Prawy klik → **Kopiuj** lub **Ctrl+C** skopiuje zaznaczony tekst.

Pod spodem: komendy `chat_send` / `chat_history` i zdarzenia `chat_line`, `chat_mark`, `chat_history` na tej samej szynie co reszta ([protokół](#protokół-zdarzeń)). Projekt powstał najpierw na kanwie, jak preferencje. Zrzut bez otwierania okna na pulpicie: `WIGNER_CHAT=1 wigner-widget --screenshot plik.pam`.

### 🎛️ Style animacji

![style](docs/styles.png)

Siedem naprawdę różnych form, a nie przefarbowań. Wszystkie liczą się w tym samym compute shaderze ([sim.wgsl](ui/crates/wigner-cloud/src/shaders/sim.wgsl)) i reagują na nastrój i głos. Wybór: Preferencje → CHMURA → żetony.

| styl | wygląd | co robi przy mowie / myśleniu |
|---|---|---|
| **chmura** | dymna kula z curl noise (domyślna) | kształt i kolor zmieniają się z nastrojem |
| **knight rider** | rząd 12 czerwonych lamp, skaner biega tam i z powrotem z ogonem poświaty | gdy mówi, lampy przelewają się w **„głos” KITT-a**: 3 kolumny od środka w rytm amplitudy |
| **orb** | wielobarwna kula (cyjan → magenta → fiolet) z falującymi płatami | płaty rosną z głosem |
| **halo** | pierścienie HUD-a w stylu Jarvisa: przerywane łuki, podziałka, pulsujący rdzeń | przy myśleniu pierścienie kręcą się szybciej |
| **fala** | 4 nakładające się sinusy w stylu Siri | amplituda = głos |
| **galaktyka** | dysk z dwoma ramionami spirali i jasnym jądrem, wiruje różnicowo | jądro puchnie z głosem |
| **czarna dziura** | prawdziwie czarny cień, dysk akrecyjny prawie z boku, łuk soczewkowania nad cieniem i pierścień fotonowy | przy myśleniu dysk się rozkręca i rozżarza, przy mowie wnętrze i pierścień pulsują w rytm głosu |

Płaskie style (skaner, halo, fala) patrzą prosto w kamerę, a galaktyka jest widoczna pod kątem z góry.

#### 🕳️ Czarna dziura

<img src="docs/blackhole.png" alt="Styl czarna dziura: czarny cień, dysk akrecyjny, łuk soczewkowania" width="100%">

Uproszczona, ale uczciwa fizyka czarnej dziury, w całości na cząsteczkach:
- **Dysk akrecyjny** widziany prawie z boku, z rotacją keplerowską: wewnętrzna krawędź kręci się kilka razy szybciej niż zewnętrzna (ω ~ r^-1,5).
- **Kolory jak ciało doskonale czarne:** biało-złoty środek, pomarańcz i czerwony brzeg.
- **Efekt Dopplera:** strona lecąca na kamerę świeci jaśniej, odlatująca ciemniej.
- **Soczewkowanie grawitacyjne:** tylna część dysku, którą zasłania dziura, wraca jako jasny łuk nad cieniem i cieńszy pod nim. Do tego cienki pierścień fotonowy na krawędzi cienia.
- **Cień jest naprawdę czarny:** cząstki świecą addytywnie, więc czerni nie dałoby się nimi namalować. Dorysowuje ją ostatni przebieg (composite) jako nieprzezroczysty dysk, który zasłania tapetę. Przednia część dysku przechodzi przed cieniem i zostaje widoczna.

Przy okazji poprawiłem poświatę wszystkich stylów. Wcześniej brała 4 próbki w rosnących odstępach (1,5 / 6 / 13,5 / 24 px), co przy jasnych, cienkich liniach robiło przesunięte „duchy” pierścieni. Teraz to gwiazdka z 8 kierunków, z próbkami co 2,5 px i wygasaniem.

### ⚙ Preferencje „2099”

![preferencje](docs/prefs-2099.png)

Okno preferencji wygląda jak z końcówki XXI wieku: ciemne szkło, neonowa poświata w kolorach chmury, wszystko rysowane ręcznie w egui ([look.rs](ui/crates/wigner-widget/src/look.rs), strony w [prefs_pages.rs](ui/crates/wigner-widget/src/prefs_pages.rs)). Projekt powstaje najpierw na kanwie jako klikalny prototyp, a potem przechodzi do Rusta 1:1.

Zamiast jednej długiej ściany jest **pasek nawigacji po lewej**: na górze żywa kula, imię (edytujesz je w miejscu) i pigułka mikrofonu, pod spodem 7 stron. Przy „Teraz” świeci fioletowa plakietka z minutami, gdy trwa jakaś sytuacja, przy Przypomnieniach ich liczba, a przy Asystencie czerwone „steruje”, gdy Wigner trzyma mysz.

| strona | co tam jest |
|---|---|
| **Asystent** | mózg (Claude / Codex, model, ✦ myślenie), głos (kropka = głos, ▶ odsłuch, tempo, jakość), **Odpowiadaj głosem** (wyłączone = same napisy pod chmurą; przypomnienia i odsłuch mówią zawsze; to samo jest w menu traya) i **sterowanie komputerem**: ramka „Wigner steruje komputerem” i szybkie komendy jako wiersze z przełącznikiem |
| **Personalizacja** | szybkie wybory jak w ChatGPT (ton, entuzjazm, zwięzłość, forma), podgląd „Jaka jutro pogoda?” na żywo, imię, „Ty i Twój dom”, własne instrukcje ([niżej](#-personalizacja-wigner-wie-kim-jesteś-i-jak-ma-gadać)) |
| **Teraz** | chwilowy kontekst: „Co teraz robisz?”, karta sytuacji, szybkie akcje do edycji ([niżej](#-sytuacja-wigner-sam-ustawia-sobie-kontekst-np-prowadzę-prezentację)) |
| **Przypomnienia** | kolorowa godzina (bursztyn = minutnik, cyjan = cykliczne, fiolet = jednorazowe), × po najechaniu i wiersz dodawania z palca: godzina, treść, ↻ powtarzanie, „+” albo Enter |
| **Integracje** | lista z kropkami stanu + galeria gotowców (Hue, Home Assistant, Pamięć, Pliki, własny MCP) |
| **Wygląd** | podgląd stanów w kuli (pokaz · czeka · słucha · myśli · mówi · na żywo), suwaki, 7 stylów, **na wierzchu: nigdy · gdy myśli · gdy do niego · zawsze**, płynność, widoczna / napisy / przypięta |
| **System** | aktualizacje i diagnostyka (czasy etapów z rozkładem opóźnień) |

- **Podgląd stanów:** domyślnie leci pokaz, czyli kula w pasku sama przechodzi przez wszystkie stany, z tymi samymi „kopnięciami” co na żywo i udawanym głosem. Widać, jak styl wygląda, kiedy asystent myśli albo mówi, zanim się go wybierze. Podgląd ma własnego reżysera i chmury na pulpicie nie rusza.

  <img src="docs/preview-states.png" alt="Podgląd w preferencjach: Knight Rider czeka, słucha, myśli, mówi (głos KITT-a)" width="100%">
- **Gdy do niego** — chmura wyskakuje po rozpoznaniu imienia, przyjęciu komendy lub pozytywnym werdykcie bramki. Potwierdzenie trwa 2 s, a podczas myślenia i odpowiedzi chmura zostaje na wierzchu. Ta opcja zastępuje „gdy słyszy”.
- **Gdy myśli i odpowiada** — chmura wyskakuje nad okna również podczas odpowiedzi bez głosu. Przy włączonych napisach ostatni tekst wygasa przez 2,5 s.
- **Odgłosy otoczenia** — lokalny YAMNet rozpoznaje m.in. kichnięcia, beknięcia, śmiech, klaskanie i miauczenie również poza rozmową. Trafiają do transkryptu na 365 dni i do okna debug. Podczas rozmowy Wigner widzi np. `OTOCZENIE: [kichnięcie]` i może powiedzieć „na zdrowie”. Sam odgłos nie wywołuje odpowiedzi ani komendy. Przy pierwszym uruchomieniu model pobiera się w tle.
- **Płynnie i oszczędnie:** płynność 30 · 60 · 120 · 240 FPS (domyślnie 60). Wiadomości z asystenta nie dokładają klatek ponad limit. Panel preferencji to osobny, odroczony viewport z własnym rytmem (podgląd ok. 30 FPS, niezależnie od chmury na pulpicie). Zasłonięta albo ukryta chmura nic nie rysuje i budzi się 2×/s. Ikonę w trayu i kolejność okien ruszamy tylko przy zmianie, bo `Shell_NotifyIcon` w każdej klatce zjadał ponad połowę CPU. Na RTX 2070 widoczna chmura to ok. 0,18% rdzenia na 1 FPS (60 FPS ≈ 11%), zasłonięta 0% GPU. Profil: `WIGNER_PROF=1`, a z `--features prof` dochodzi top 25 scope'ów egui/eframe/wgpu.

Wąskie okno (poniżej 720 px) zwija pasek do samych ikon. Czcionki są systemowe: Segoe UI / Segoe UI Light / Consolas. Zrzut dowolnej strony bez otwierania okna na pulpicie: `WIGNER_PAGE=teraz wigner-widget --prefs --screenshot plik.pam` (okno idzie poza ekran, obok działającego widgetu).

Kiedy asystent mówi, pod chmurą lecą **napisy**, a chmura pulsuje w rytm **prawdziwej amplitudy głosu** z Chatterboxa (przy SAPI rytm jest syntetyczny). Preferencje zapisują się w `%APPDATA%\Wigner\widget.json`.

> ⚠️ Win+D („pokaż pulpit”) chowa też widget, bo to dalej okno, a nie część tapety. Wraca po kliknięciu czegokolwiek.

### Wtrącanie się w rozmowę

**Preferencje → Asystent → Zachowanie → Zagadywanie** pozwala Wigner samodzielnie dołączyć do rozmowy, a nawet zacząć nowy temat w ciszy. To oddzielny przełącznik, domyślnie wyłączony. Wymaga nasłuchu i odpowiedzi głosem. Każda ocena korzysta z konta i sesji zwykłego czatu. Do modelu w chmurze może trafić do 100 wiadomości, w tym rozmowy w pokoju, oraz do 5 odgłosów. Model może wybrać ciszę.

Wigner rozważa komentarz po 12 sekundach pauzy w rozmowie lub po 3 minutach ciszy. Między ocenami czeka przynajmniej 90 sekund. Po odezwaniu się czeka na człowieka i robi co najmniej 5 minut przerwy. Jeśli w ciszy nie zabierze głosu, ma jeszcze jedną próbę po 15 minutach. Nowa wypowiedź człowieka odnawia te próby. Dyktowanie, aktywna sytuacja i zajęty asystent wstrzymują zagadywanie. Gdy ktoś zacznie mówić podczas generowania, przygotowany komentarz nie trafi do głośnika.

Pod kafelkami jest **czułość**: Rzadko, Normalnie, Często, Non stop. Dotyczy zagadywania i wtrącania się naraz. Zmienia przerwę po wtrąceniu (10 min, 5 min, 2 min, 45 s), długość pauzy przed zagadaniem (20, 12, 7, 4 s), próg pewności lokalnej oceny i to, jak śmiało model ma się odzywać. Im wyżej, tym więcej zapytań do modelu w chmurze. Reguły prywatności, telefonu i mediów są takie same na każdym poziomie.

W **Preferencje → Asystent → Zachowanie → Wtrącanie się** można pozwolić Wigner odezwać się bez wywołania. Domyślnie opcja jest wyłączona. Wymaga włączonego nasłuchu i głosu.

Po przynajmniej dwóch wypowiedziach i 2,5 s pauzy od oceny bramki lokalny Basal szuka sprawdzalnego twierdzenia albo nierozwiązanego problemu. Jeśli znajdzie kandydata, **do modelu w chmurze (Claude lub Codex) może trafić do 6 wypowiedzi z rozmowy obok, łącznie do 1800 znaków**. To dodatkowe użycie konta, najwyżej raz na 45 s. Model może milczeć albo zaproponować krótkie sprostowanie lub podpowiedź. Nie sprawdza faktów w internecie i może się mylić.

Pytanie do wszystkich („Kojarzy ktoś…?”, „Czy ktoś wie…?”) może trafić do modelu już po jednej wypowiedzi. Wigner daje ludziom co najmniej 7 s na odpowiedź. Jeśli rozpoznała głos osoby z przypisanym imieniem lub głos właściciela, może odpowiedzieć mimo grającego TV, radia czy YouTube. Podczas oczekiwania na wtrącenie co 4 s sprawdza fragment trwającej mowy. Ocenia treść, więc czasem pomyli audycję z rozmową. Przy wątpliwościach ustępuje ludziom.

Opcjonalne **Koryguj media** pozwala też sprostować rażący błąd w nagraniu. Wigner ocenia zakończoną wypowiedź, a sprostowanie może paść w trakcie kolejnej. Do modelu w chmurze trafia tylko ta jedna wypowiedź (do 1800 znaków). Model ma pomijać reklamy, opinie i pytania z nagrania. Korekty nie są sprawdzane w sieci. Wyłączenie głównej opcji wyłącza też tę funkcję.

Propozycje wygasają po 18 s. Sama cisza nie wystarczy. Po wtrąceniu Wigner daje rozmówcom 5 minut spokoju. Zwykłe pytania do niej działają cały czas.

### ⚡ Szybkie komendy: „Już gaszę.” bez czekania na mózg

Preferencje → **zaawansowane** → **⚡ szybkie komendy**. Domyślnie **wyłączone**, bo to opcja dla tych, co lubią, jak jest szybko.

Proste polecenia rozpoznaje lokalnie [fast.py](fast.py) i wykonuje od razu. Asystent w tym samym momencie mówi „Już gaszę.”, nie czekając na Claude'a. Odpowiedź do pierwszego dźwięku spada z ~3,5 s do ~1,5–2 s (z czego 0,7 s to czekanie, aż skończysz mówić).

| co | przykłady | odpowiedź |
|---|---|---|
| 💡 światła Hue | „zgaś światło”, „zapal lampę w salonie”, „przyciemnij światło”, „rozjaśnij w kuchni” | „Już gaszę.”, „Zapalam w salonie.” |
| 🎵 muzyka | „pauza”, „zrób pauzę”, „wznów”, „następny utwór”, „poprzednia piosenka” | „Pauza.”, „Następny.” |
| 🔊 głośność | „głośniej”, „ciszej”, „wycisz”, „ustaw głośność na 30 procent” | „Ciszej.” |
| ⏲️ minutnik | „nastaw minutnik na pięć minut”, „timer na dwadzieścia pięć minut”, „minutnik na pół godziny” | „Nastawione.” |

**Żeby nie gasło, jak tylko wspomnisz o świetle:**
- Działa tylko na zdania, które i tak poszłyby do asystenta (po imieniu, przez bramkę albo w oknie rozmowy). Rozmowę o świetle z kimś innym bramka odrzuca jak dotąd.
- Całe zdanie musi być **samą komendą**. Poza imieniem i wypełniaczami („proszę”, „teraz”, „wszystkie”) nie może zostać żadne słowo. „Zgaś światło, jak wyjdziesz” czy „zgaś światło i powiedz, jaka pogoda” idą do mózgu.
- „nie” albo „czy” w zdaniu blokuje: „nie gaś światła”, „czy zgasiłeś światło w kuchni?” idą do mózgu.
- Nieznany pokój, kolor („zapal na czerwono”) albo „włącz” bez „światła” („włącz muzykę”) też idą do mózgu, bo tam trzeba pomyśleć.
- Przekręcenia Whispera są wyłapywane ostrożnie: „Wiktor zgać proszę światło” działa, ale „zgasiłeś” to nie „zgasisz”.

Testy: `python test_fast.py`, **38/38** (22 komendy i 16 zdań, które **nie** mogą niczego odpalić, w tym prawdziwe zdania z logów). Potwierdzenie trafia do transkrypcji, więc mózg wie, że to już zrobione.

### 🎬 Sytuacja: Wigner sam ustawia sobie kontekst (np. „prowadzę prezentację”)

Bramka przy każdej wypowiedzi widzi tylko ostatnie 90 s i działa jak złota rybka. Przy prezentacji to nie wystarcza: przez dwie minuty mówisz do sali, potem rzucasz „przełącz na następny”. Okno rozmowy (12 s) dawno się zamknęło, a basal widzi same „mówi do osoby”. Dlatego mózg ustawia **sytuację**, gdy z rozmowy wynika, że coś się zaczęło:

```
[SYTUACJA 60 | prowadzi prezentację w PowerPoincie i mówi głównie do publiczności; do asystenta mówi
 tylko krótkie polecenia slajdów | dalej, następny slajd, następny = right; wstecz, poprzedni slajd = left]
```

To jedna linia, ale robi trzy rzeczy:

1. **Opis trafia do bramki** jako „Bieżąca sytuacja” nad transkrypcją ([gate.py](gate.py) `build_state`). Basal to LLM, a nie regex, więc odróżni polecenie od gadki do sali.
2. **Szybkie akcje** to frazy przypięte do klawiszy. „Dalej” wciska strzałkę w prawo w aktywnym oknie **od razu: bez bramki, bez mózgu i bez gadania** (na prezentacji z głośników nie ma lecieć „Dalej.”). Działają niezależnie od przełącznika ⚡ szybkich komend, bo mózg ustawił je sam, na wyraźną sytuację, i same wygasają.
3. **Mózg widzi sytuację** w każdym pytaniu, więc wie, co ustawił. „Koniec prezentacji” czyści ją tagiem `[SYTUACJA koniec]`.

**A/B na bramce** (`eval_gate.py`, te same sceny z opisem sytuacji i bez niego, gadka do sali przez ostatnie 90 s):

| wypowiedź | do asystenta? | p bez sytuacji | p z sytuacją |
|---|:-:|:-:|:-:|
| „Dobra, przełącz na następny.” | ✅ | 0,48 | **0,86** |
| „Cofnij o dwa slajdy.” | ✅ | 0,72 | **0,89** |
| „Pokaż slajd z wykresem sprzedaży.” | ✅ | 0,76 | **0,86** |
| „Na następnym slajdzie zobaczymy wyniki za trzeci kwartał.” | ❌ | 0,05 | 0,25 |
| „Czy ktoś ma pytania do tej części?” | ❌ | 0,07 | 0,08 |
| „Wróćmy na chwilę do tego, co mówiłem o kosztach.” | ❌ | 0,05 | 0,09 |

Polecenia skaczą wysoko ponad próg 0,3, a gadka do sali zostaje pod nim. Uczciwie: zapowiedź „na następnym slajdzie…” podskoczyła do 0,25, czyli blisko progu. Przy kalibracji na prawdziwych logach trzeba na to patrzeć (`gate_log.jsonl` ma teraz pole `situation`).

**Bezpieczniki** ([situation.py](situation.py)):
- Fraza musi być całym zdaniem **albo jego ostatnim członem** (po ostatniej kropce czy przecinku), poza imieniem i wypełniaczami („proszę”, „dobrze, komputer”). Na prezentacji polecenie zwykle leci na końcu gadki do sali: „…ale tam przejdziemy za chwilę. Dobrze, komputer, następny slajd proszę.” odpala strzałkę od razu, a „Na następnym slajdzie zobaczymy…” czy „i tak dalej” nie. „Nie”, „czy” i znak zapytania blokują jak w szybkich komendach.
- Gdy polecenie i tak dotrze do mózgu (innymi słowami, „cofnij o dwa”), mózg odpowiada tagiem `[KLAWISZ left left]`: klawisz leci od razu, po cichu. Wcześniej wołał do tego operatora na Opusie (zrzuty ekranu, 10–15 s), a spóźniona strzałka potrafiła przeskoczyć dwa slajdy.
- **Tylko bezpieczne klawisze**: strzałki, PgUp/PgDn, Home/End, spacja, Enter, Esc, F1–F12, pojedyncza litera lub cyfra (np. `b` = czarny ekran w PowerPoincie) i shift/ctrl przed nimi. `alt+f4`, `win+…`, `delete` czy `ctrl+s` są odrzucane przy parsowaniu, bo akcja leci bez potwierdzenia do okna z fokusem.
- Czas ważności: domyślnie 60 min, najwyżej 8 h. Sytuacja przeżywa restart (`data/situation.json`), ale po czasie znika sama.
- Czas ważności: domyślnie 60 min, najwyżej 8 h. Sytuacja przeżywa restart (`data/situation.json`), ale po czasie znika sama.
- **Wczesny podgląd:** w trakcie sytuacji Wigner nie czeka na pełne 0,7 s ciszy końca wypowiedzi. Przy każdej krótkiej pauzie (0,28 s) Whisper bierze samą końcówkę, czyli to, co padło od poprzedniej pauzy (max 3 s), i sprawdza frazy. Bramka i mózg dalej dostają całe wypowiedzi, jak wcześniej. Gdy pełna wypowiedź dojdzie na końcu, klawisz drugi raz się nie wciśnie. Jednowyrazowe „dalej” w środku gadki („idziemy… dalej… z tematem”) czeka na jej pełny koniec, żeby nie przeskakiwało. Gdy poprzedni podgląd jeszcze mieli, następna pauza go nie odpala, więc ciągła gadka do sali nie robi Whisperowi korka.

  Zmierzone na nagraniach z prawdziwej prezentacji (`python tools/test_peek.py data/segments/….wav`, RTX 2070 dzielony z Wignerem i bramką):

  | wypowiedź | wcześniej | z podglądem |
  |---|:-:|:-:|
  | „Następny, proszę.” | 1,3 s | **0,88 s** |
  | „No następny.” | 1,3 s | **0,78 s** |
  | „…ale tam przejdziemy za chwilę. Dobrze, komputer, następny slajd proszę.” | 3,8 s (mózg + operator) | **0,83 s** |
  | „…przypały są, jak widać, gęste, ale następny slajd.” | 4,3 s + 15 s operatora | **0,95 s** |
  | „No i tutaj mamy slajd, w którym będziemy mówić…” | nic | nic |

  Czas liczony od końca mowy do klawisza. Większość to Whisper na końcówce (~0,4–0,5 s).

**Nie tylko klawisze.** Akcja to jeden z bezpiecznych typów, więc może ją ustawiać sam mózg:

| typ | zapis | przykład |
|---|---|---|
| ⌨️ klawisz | `right`, `shift+f5`, `ctrl+plus`, `left left` | slajdy, zoom, czarny ekran |
| 🎵 muzyka | `muzyka:pauza` · `muzyka:następny` · `muzyka:poprzedni` | „stop” przy filmie |
| 🔊 głośność | `głośność:-10` · `głośność:+10` · `głośność:wycisz` · `głośność:40` | „ciszej” |
| 💡 światło | `światło:przyciemnij` · `światło:zgaś@salon` · `światło:jasność 30` | „ciemniej” na film |

Kliki w konkretne miejsce i skrypty są celowo poza listą. Taka akcja leci od razu, bez potwierdzenia, a mózg mógłby się nabrać na tekst ze strony czy ekranu. Jeśli się pojawią, to tylko jako zakładane ręcznie przez człowieka.

**Basal jako drugie sito.** Frazy porównuje tekst, bez modelu, więc 0 ms, ale bez synonimów. Gdy wypowiedź nie trafi dosłownie, a i tak idzie przez bramkę, basal dostaje w tym samym żądaniu piąte pytanie wyboru: „która szybka akcja, albo żadna?”. Akcja leci bez mózgu, jeśli pewność wyboru ≥ 0,6 i pewność + 0,3 × p(do mnie) ≥ 0,85. Zapowiedzi typu „na następnym slajdzie zobaczymy…” mają niskie oba i przechodzą do mózgu. Zysk: ~0,5–0,6 s basala zamiast ~3–4 s mózgu dla „poproszę następne przeźrocze”, „możesz przejść do kolejnego?”, „zatrzymaj na sekundę”, „podgłośnij”.

`python tools/eval_actions.py`: **23/23** na parafrazach i gadce, która nic nie może odpalić (prezentacja + film), mediana basala z 5 pytaniami 0,62 s. Uczciwie: próg dobrany na tym samym zestawie, a margines jest wąski (najgorsza fałszywa 0,81, najsłabsza prawdziwa 0,90). Do sprawdzenia na prawdziwych logach.

**Strona „Teraz” w preferencjach:**

<img src="docs/prefs-teraz.png" alt="Strona Teraz: pole „Co teraz robisz?”, karta sytuacji i szybkie akcje" width="100%">

- **„Co teraz robisz?”**: piszesz „oglądam zdjęcia”, to idzie do mózgu, a on odpowiada samym tagiem `[SYTUACJA …]` (nic nie mówi na głos) i układa opis oraz akcje: następne → `→`, powiększ → `Ctrl++`, pełny ekran → `F11`. Na zoom są klawisze `plus` / `minus` (z Ctrl wolno).
- **Karta sytuacji**: opis (pisze go Wigner), ile minut zostało, **+15 min**, **+1 h** i **Zakończ teraz**.
- **Szybkie akcje**: frazy w fioletowych pigułkach → klawisz narysowany jak klawisz. Każdą akcję można osobno edytować (frazy po przecinku, klawisz z listy albo wpisany, zły klawisz od razu dostaje czerwoną podpowiedź) albo wywalić. Jest też „+ dodaj akcję”. Edycja idzie przez te same bezpieczniki co tag (`set_situation`, [situation.py](situation.py) `from_ui`).
- **Pusty stan**: trzy gotowce do kliknięcia (Prezentacja, Film, Gotowanie).

Testy: `python test_situation.py`, **74/74** (frazy, które mają odpalić, polecenie na końcu gadki do sali, zdania, które **nie** mogą, odrzucane klawisze, edycja z okna, wygasanie i restart).

### 🪪 Personalizacja: Wigner wie, kim jesteś i jak ma gadać

<img src="docs/prefs-personalizacja.png" alt="Strona Personalizacja: szybkie wybory, podgląd odpowiedzi, imię" width="100%">

Strona **Personalizacja** to stały profil, który ląduje w prompcie systemowym mózgu (Claude i Codex) przy każdej sesji.

| co | opcje |
|---|---|
| **Ton** | domyślny · ciepły · rzeczowy · zabawny · bezpośredni |
| **Entuzjazm** | mniej · domyślnie · więcej |
| **Zwięzłość** | zwięźle (zwykle jedno zdanie) · domyślnie · szczegółowo (do 4–5 zdań, gdy temat tego wymaga) |
| **Forma** | na ty · per pan · per pani |
| **Twoje imię** | jak Wigner ma się do Ciebie zwracać |
| **Ty i Twój dom** | „Mieszkam w Krakowie. W domu jest jeszcze Tomek i kot Mruczek. Pracuję z domu, w gabinecie.” |
| **Własne instrukcje** | wszystko, czego nie ma w szybkich wyborach („temperatury bez »około«, przy pracy bez żartów”) |

- Szybkie wybory zapisują się od razu, pola tekstowe przyciskiem **Zapisz** (albo **Cofnij**). Pod wyborami jest podgląd: na „Jaka jutro pogoda?” Wigner odpowiada inaczej przy każdym kliknięciu.
- Zmiana startuje nową sesję mózgu w tle, ale dopiero po 2 s spokoju, więc klikanie po opcjach nie restartuje sesji pięć razy. Profil działa od następnego pytania.
- Profil **nie zmienia zasad**: Wigner dalej milczy, gdy to nie do niego, i dopytuje przed rzeczami nieodwracalnymi. Prompt mówi to wprost.
- Plik: `data/profile.json`, najwyżej 2000 znaków na pole. Bramka profilu nie widzi (każdy token to opóźnienie przy każdej wypowiedzi), więc to kontekst dla mózgu, nie dla „czy to do mnie”.

### 👥 Kto mówi: Wigner rozróżnia ludzi w pokoju i sam łapie imiona

Dwie osoby w pokoju, jeden mikrofon. Mówisz „siema, jestem Spider, jest ze mną Józef”, Józef rzuca „siema, co tam?”, a Wigner od tej chwili wie, które zdania są Józefa. Nikt niczego nie klika i nie nagrywa próbek głosu. Imiona nadaje mózg, z samej rozmowy.

```
segment z VAD ─┬─► Whisper ──────────────────────────► tekst ─┐
               └─► 👥 Nemotron 3 Diarization (strumień) ─► kto ┴─► „Józef (głos 2): siema, co tam?”
                   pamięć głosów między wypowiedziami          │
                                                                               ▼
               przedstawienie / powitanie + głos bez imienia ─► 🤫 Haiku / gpt-6-sol w tle
                                                                 → [OSOBA 2 = Józef]
```

- **Model**: [NVIDIA Nemotron 3 Diarization](https://huggingface.co/nvidia/Nemotron-3-Diarization) (100M, do 8 osób, licencja OpenMDW 1.1). Siedzi w osobnym procesie [diar_server.py](diar_server.py) (venv `.venv-diar`, HTTP `127.0.0.1:47802`). Asystent wysyła mu każdy segment mowy, ten sam co Whisperowi. Serwer skleja segmenty w jeden ciągły strumień i karmi nim model kawałek po kawałku, z pamięcią mówców (*speaker cache*). Dzięki temu „głos 2” za godzinę to dalej Józef.
- **Równolegle z Whisperem**: diaryzacja leci w osobnym wątku w tym samym czasie co rozpoznawanie mowy, więc odpowiedź nie czeka na nią ani chwili dłużej.
- **Zmiana mówcy w środku segmentu**: szybka wymiana zdań bez pauzy („— Idziemy? — No.”) wpada do VAD jako jedna wypowiedź. Model rozdziela ją co do dziesiątych sekundy, a kawałki Whispera (z czasami) trafiają do bufora jako osobne linie, każda ze swoim mówcą.
- **Imiona daje model językowy, nie regex**: bramka nie przepuściłaby „siema” (to nie polecenie), więc gdy padnie przedstawienie albo powitanie, a w ostatnich 90 s mówi głos bez imienia, asystent pyta **w tle** osobny, jednorazowy model, kto jest kim. Mózg na Claudzie: `claude -p` na Haiku (bez narzędzi, bez MCP, bez domyślnego promptu Claude Code). Mózg na Codexie: `codex exec` na gpt-6-sol (sandbox tylko do odczytu, bez `config.toml`, sesja ulotna). Jak brakuje jednego CLI, bierze drugie. Wraca same `[OSOBA 2 = Józef]` albo `[CISZA]`. To wywołanie idzie obok sesji mózgu: nie bierze jej zamka, więc odpowiedzi nie czekają, kula w widgecie nie „myśli” od samego „cześć”, a sesja nie traci tur. Mózg zna ten sam tag z promptu systemowego, więc może nadać albo poprawić imię w zwykłej odpowiedzi, a `[OSOBA 2 = -]` zapomina. Bez obu CLI tagowania w tle nie ma, imiona nadaje wtedy tylko mózg w odpowiedziach.
- **Mózg widzi imiona**: transkrypcja dla mózgu ma `Spider (głos 1): …`, `Józef (głos 2): …`, `głos 3: …` zamiast samego „człowiek”. Może więc odpowiedzieć „Józef, jest czternasta dwadzieścia pięć”, kiedy Spider prosi „powiedz Józefowi, która godzina”, i pamięta, kto o co prosił.
- **Restart**: imiona są w `data/speakers.json`, per „epoka” serwera. Asystent może się restartować do woli, a numery głosów i imiona zostają. Restart **serwera** (albo `POST /reset`) to nowa numeracja, więc stare imiona dostają dopisek „(wcześniej)”.
- **Bez serwera wszystko działa jak dawniej** (każdy to „człowiek”). Asystent co 30 s sprawdza, czy serwer wstał, i wtedy sam włącza mówców, łącznie z nową sesją mózgu.

Zmierzone na RTX 2070 (fp16, tryb `low_latency`), na syntetycznej rozmowie trzech głosów ([tools/make_dialog.py](tools/make_dialog.py)):

| co | wynik |
|---|---|
| głos przypisany do wypowiedzi | **6/6**, Spider po dwóch cudzych zdaniach dalej jest głosem 1 |
| zmiana mówcy w sklejonym segmencie | **3/3** |
| diaryzacja segmentu 1,5–4,4 s | 165–440 ms (równolegle z Whisperem) |
| imiona z tagowania w tle, rozmowa trzech głosów | **3/3** i gpt-6-sol, i Haiku: Spider, Józef po „siema, siema, co tam?”, Kasia; 4–6 s, nic nie blokuje |
| 6 scenek: przedstawienie, zapowiedź + „siema”, dwie osoby naraz, „Kaśka, podasz…?”, oraz bez podstaw: samo „cześć”, „Józef zaraz przyjdzie”, lektor z TV | gpt-6-sol **6/6**, Haiku **5/6** (raz za ostrożny, nic nie zmyślił), gpt-6-luna odpadła |

```powershell
py -3.12 -m venv .venv-diar
.venv-diar\Scripts\pip install torch --index-url https://download.pytorch.org/whl/cu126
.venv-diar\Scripts\pip install git+https://github.com/huggingface/transformers accelerate numpy
.\start.ps1 -Widget                      # serwer mówców wstaje sam, gdy jest .venv-diar
.venv\Scripts\python tools\test_diar.py data\dialog_test.wav --reset     # sama diaryzacja na pliku
.venv\Scripts\python tools\test_tagging.py data\dialog_test.wav          # + imiona od prawdziwego mózgu
```

Venv waży ~4,4 GB (torch CUDA), wagi ~0,4 GB (cache Hugging Face), VRAM ~230 MB w fp16 (plus kontekst CUDA procesu). Model jest trenowany głównie na angielskim, mandaryńskim i językach Indii, ale głos to akustyka, nie słownik: na polskim rozróżnia ludzi bez problemu. Myli się przy gadaniu naraz i przy wtrąceniach krótszych niż ~0,6 s, które doklejamy do dominującego mówcy.

### ⏱ Tryb debug: na którym etapie czkawka

Preferencje → **zaawansowane** → **⏱ czasy etapów**. Pod kulą pojawia się rozkład ostatnich odpowiedzi: od końca twojej mowy do pierwszego dźwięku albo akcji (np. zgaszenia światła). Każdy etap ma swój kolor, a czerwona ramka i ⚠ znaczą, że przekroczył budżet. Obok stoi przyczyna, jeśli asystent ją zna („zimna: basal wczytywał model do VRAM”, „zimny start sesji”). Na pulpicie, nad chmurą, przez 20 s po odpowiedzi wisi skrót: `⏱ 3.7 s  whisper 0.7  bramka 0.6  mózg 1.4  głos 0.9`.

<img src="docs/debug-timing.png" alt="Tryb debug: rozkład opóźnień pod kulą w preferencjach" width="100%">

| etap | co mierzy | budżet |
|---|---|---|
| cisza | ile VAD czeka, aż skończysz mówić (`--silence-ms`, 0,7 s) | stałe |
| whisper | mowa → tekst | 1 s |
| bramka | basal: „czy to do mnie?” | 1 s |
| kolejka | mózg kończył poprzednią odpowiedź | 0,5 s |
| mózg | do pierwszego słowa Claude'a / Codexa | 3 s |
| głos | pierwsze słowo → pierwszy dźwięk (synteza pierwszego zdania) | 1,5 s |
| akcja | np. Hue, liczone od końca mowy | 1 s |

Asystent wysyła to jako zdarzenie `latency` na szynę i pisze w logu linijkę `⏱️ 15.3 s od końca mowy — wolno: bramka 4.2 s, mózg 8.7 s`.

**Pierwsza ofiara trybu debug:** „zgaś światło” po pół godzinie ciszy zajmowało **15 s**. Winne były dwa zimne starty naraz. Basal trzyma model w VRAM 30 min (`keep_alive`), więc bramka liczyła 4,2 s zamiast 0,4. Sesja Claude'a po 30 min odświeżała się dopiero przy pytaniu, więc pierwsze słowo przychodziło po 8,7 s zamiast 1,4. Teraz asystent sam to podgrzewa w tle: co minutę, w ciszy, pinguje bramkę (gdy minęło 10 min) i odświeża sesję mózgu, zanim się zestarzeje. Sesję odświeża tylko wtedy, gdy ktoś mówił w ostatnich 3 h, żeby w nocy nie palić tur.

## 🗣️ Głos: Supertonic 3 (domyślnie)

[Supertonic 3](https://huggingface.co/Supertone/supertonic-3) od Supertone: 99M parametrów, ONNX, 31 języków, w tym polski. Chodzi w osobnym procesie ([tts_server.py](tts_server.py), venv `.venv-tts`), a asystent gada z nim po HTTP (`127.0.0.1:47801`). Jak serwer nie stoi, mówi Paulina z SAPI.

```powershell
python -m uv pip install --python .venv-tts\Scripts\python.exe --no-deps supertonic==1.3.1   # bez deps: nie dociągaj CPU-owego onnxruntime obok GPU-owego
.\start.ps1 -Widget -Tts                                       # model (385 MB) ściąga się sam do models\supertonic3
.venv-tts\Scripts\python tts_server.py --style F3              # głos: M1–M5, F1–F5 (próbki: data\supertonic\*.wav)
```

**Zmierzone na RTX 2070 (karta dzielona z Whisperem, Ollamą, OBS-em):**

| | Supertonic 3 | Chatterbox ONNX Q4 | Chatterbox torch fp16 |
|---|---|---|---|
| start serwera | **~6 s** | ~3 min | ~50 s |
| 10 s mowy | **~0,3–0,6 s** (RTF ~0,05) | ~14 s | ~45 s |
| pierwsze słowo odpowiedzi | **~0,5 s** | ~3,7 s | ~10 s |
| pauzy między zdaniami | **brak** | 2–3,5 s | duże |
| polski (Whisper na wygenerowanym audio) | co do słowa | prawie co do słowa | |
| klonowanie głosu | ❌ (10 gotowych głosów) | ✅ | ✅ |

Na CPU Supertonic robi RTF ~0,55, czyli też szybciej niż mowa.

**Głos ustawisz w UI** (preferencje widgetu albo okno debug): **10 głosów** (M1–M5 męskie, F1–F5 żeńskie), **tempo** 0,7–2,0× i **jakość** (5–12 kroków syntezy), do tego przycisk **🔊 posłuchaj**. Zmiana działa w locie i zapisuje się w `data/settings.json`, a asystent przywraca ją, gdy serwer TTS się zrestartuje. Pierwsze zdanie każdej odpowiedzi leci z maks. 5 krokami (szybszy pierwszy dźwięk), reszta z wybraną jakością. Pod spodem: `POST /voice {"style": "F3", "speed": 1.1, "steps": 8}`.

**Licencja (przeczytaj, zanim coś z tym zrobisz publicznie):**
- kod SDK: **MIT**;
- wagi modelu: **BigScience OpenRAIL-M**. Użytek komercyjny jest dozwolony, ale z **ograniczeniami użycia** (Attachment A), m.in.:
  - nie wolno podszywać się pod inne osoby bez ich zgody (deepfake);
  - nie wolno rozpowszechniać generowanych treści, udając, że nie są generowane maszynowo;
  - zakazane są też porady medyczne, nękanie, dyskryminacja i w pełni automatyczne decyzje wpływające na czyjeś prawa;
- przy dystrybucji modelu (także zmienionego) trzeba przekazać dalej te same ograniczenia i kopię licencji;
- Supertone **zarchiwizował projekt 9.09.2026**: żadnych aktualizacji ani poprawek. Wagi dalej leżą na HF, a SDK przypina konkretną rewizję.

Dla prywatnego asystenta na własnym kompie te ograniczenia praktycznie nie przeszkadzają.

### Phonon PL

W **Ustawienia → Asystent → Głos → Tempo** ustawisz prędkość mowy od 0,70× do 2,00× co 0,05×. Wigner pamięta tempo osobno dla Phonona i Supertonica. Przy 1,00× odtwarza głos Phonona bez dodatkowej obróbki. Przy innych ustawieniach zmienia tempo po syntezie, zachowując wysokość głosu.

W **Ustawienia → Asystent → Głos → Syntezator** możesz przełączyć Supertonic 3 i Phonon PL podczas pracy. Przycisk odsłuchu używa aktywnego silnika. Wybór zapisuje się po udanym załadowaniu w `data/tts-engine.json`. Jawny parametr `tts_server.py --engine` ma pierwszeństwo przy starcie.

Wybierz Phonon PL. Jeśli Hugging Face wymaga logowania, pod listą syntezatorów pojawią się dwa linki. Pierwszy prowadzi do [warunków modelu](https://huggingface.co/gradium/phonon-40m-pl), drugi do utworzenia tokenu z dostępem do odczytu na tym samym koncie. Wklej token w zamaskowane pole Wignera i kliknij **Pobierz i włącz Phonon PL**. Wigner używa tokenu do tego pobrania. Jeśli klient Hugging Face jest już zalogowany i ma dostęp, pobieranie rusza od razu.

Wagi Q8, tokenizer i domyślny głos trafiają do `models/phonon-40m-pl`. Kolejne uruchomienia działają offline. Wigner buduje brakujący program `wigner-phonon` za pomocą Cargo przy pierwszym wyborze. Podczas pobierania i po błędzie nadal działa poprzedni głos.

Polskie wagi mają licencję **CC BY-NC 4.0** (użytek niekomercyjny). Silnik korzysta z biblioteki Rust `ptts` (MIT lub Apache-2.0) z funkcją `hf` do tokenizacji i generuje bezpośrednio mono PCM. Oprócz głosu domyślnego Wigner pobiera z [katalogu Gradium](https://huggingface.co/gradium/phonon-voices) sześć polskich głosów (Karolina, Marta, Natalia, Paweł, Łukasz i Michał). Lista pokazuje głosy wczytane lokalnie. Każdy silnik pamięta swój wybór. Tempo i kroki jakości dotyczą Supertonica.

#### Do sprawdzenia po zakupie nowego GPU — emocje w polskiej mowie

Przetestować lokalnie [Fish Audio S2 Pro](https://huggingface.co/fishaudio/s2-pro) jako opcjonalny silnik Wignera. Na tym samym głosie porównać neutralne „Paweł, pobudka!” z wersjami `[whisper]`, `[angry]`, `[shouting]` i `[screaming]`. Wyrównać głośność przy odsłuchu, żeby ocenić, czy krzyk brzmi naturalnie. Sprawdzić też śmiech, westchnienia i zmianę emocji w połowie wypowiedzi.

Zmierzyć zużycie VRAM i czas do pierwszego dźwięku przy działającym Wignerze. Jeśli polska wymowa, ekspresja i opóźnienie wypadną dobrze, dodać wybór emocji przez asystenta. Zachować Phonon jako lekką opcję na CPU.

## 🗣️ Głos alternatywny: Chatterbox Q4 w ONNX (`--engine onnx`)

[Chatterbox Multilingual](https://github.com/resemble-ai/chatterbox) (500M, polski), ale **bez torcha w inferencji**: ONNX Runtime na CUDA, z modelem językowym skwantyzowanym przez nas do **Q4**. Siedzi w osobnym procesie z osobnym venvem ([tts_server.py](tts_server.py) + [tts_onnx.py](tts_onnx.py)). Asystent gada z nim po HTTP (`127.0.0.1:47801`), a jak serwer nie stoi, mówi Paulina z SAPI.

**Dlaczego nie gotowe Q4 z Hugging Face:** wszystkie, które znalazłem (np. `Vocabook/chatterbox-multilingual-ONNX-q4`), są zrobione z eksportu `onnx-community`, który [ma zepsuty polski](https://huggingface.co/Folx/chatterbox-ONNX-polish): zły checkpoint (`t3_23lang` zamiast `t3_mtl23ls_v2`), ucięta tablica embeddingów, brak `lower()`+NFKD. Bierzemy więc naprawione wagi od Folx i kwantyzujemy je sami (`MatMulNBitsQuantizer`, 4 bity, blok 32): **2 GB → 320 MB w 18 s**.

```powershell
python -m uv venv .venv-tts --python 3.12
python -m uv pip install --python .venv-tts\Scripts\python.exe torch==2.6.0 torchaudio==2.6.0 --index-url https://download.pytorch.org/whl/cu124
python -m uv pip install --python .venv-tts\Scripts\python.exe chatterbox-tts "onnxruntime-gpu==1.22.0" onnx onnx-ir
.venv-tts\Scripts\hf.exe download Folx/chatterbox-ONNX-polish --local-dir models\chatterbox-onnx-pl
.venv-tts\Scripts\python tts_onnx.py quantize       # language_model.onnx -> language_model_q4.onnx
.\start.ps1 -Widget -Tts                             # albo: .venv-tts\Scripts\python tts_server.py
```

- `onnxruntime-gpu` **1.22**, nie najnowsze: 1.32 chce CUDA 13, a torch cu124 przynosi DLL-e CUDA 12 i cuDNN 9, których ORT używa.
- KV cache modelu językowego siedzi **na GPU przez IOBinding**. Bez tego każdy krok kopiował 60 rosnących tensorów tam i z powrotem, a GPU było tak samo wolne jak CPU.
- Głos (speech encoder) liczony jest raz przy starcie, a nie co zdanie.
- Odpowiedź jest cięta na zdania. **Pierwszy kawałek zostaje krótki**, żeby szybko padło pierwsze słowo, a kolejne generują się w trakcie grania.
- W trakcie mówienia leci **amplituda głosu** (zdarzenie `voice`, ~30 Hz), więc chmura pulsuje w rytm słów.
- `--engine torch` w serwerze = stary Chatterbox w torchu. `--tts sapi` w asystencie = zawsze Paulina.

**Zmierzone na RTX 2070 8 GB, dzielonym z Whisperem, basalem w Ollamie, OBS-em itd.:**

| wariant | pamięć | 5 s mowy | uwagi |
|---|---|---|---|
| torch, fp32 | ~3 GB VRAM → karta pełna | ~2 s **na token** | nie do użytku |
| torch, CPU | 0 VRAM | 124 s (RTF ~22) | |
| torch, T3 w fp16 | 2,1 GB VRAM (szczyt 3,1) | ~24 s (RTF ~4,5) | dusi resztę: Whisper 0,5 → 5 s, bramka timeoutuje |
| ONNX Q4, CPU | 0 VRAM | ~36 s (RTF 7,2) | 70% czasu to dekoder |
| **ONNX Q4, CUDA + IOBinding** (domyślnie) | **~1,2 GB VRAM** | **~7 s (RTF ~1,4)** | start serwera ~3 min |

Na prawdziwej odpowiedzi („Jasne, już sprawdzam. Jutro w Krakowie… Wieczorem może popadać…”) **pierwsze słowo pada po 3,7 s**, a między zdaniami zostają pauzy po 2–3,5 s, bo synteza jest jeszcze trochę wolniejsza od mówienia. Polski sprawdzony Whisperem: transkrypcja wygenerowanego audio zgadza się z tekstem niemal słowo w słowo.

> ⚠️ Start serwera ONNX na CUDA trwa ~3 minuty (samo wczytanie grafu dekodera). Do tego czasu mówi Paulina, a asystent przełącza się sam, jak serwer wstanie. Chatterbox jest od sierpnia 2026 „retired” i nikt go już nie rozwija, a wagi od Folx to praca społeczności.

## 🧠 Mózg: Claude albo Codex, strumieniem i z przerywaniem

Mózg to **jeden proces, który chodzi cały czas**, a nie nowy `claude -p` przy każdym pytaniu. Start CLI kosztował 3–6 s. Odpowiedź przychodzi **strumieniem**: pierwszy kawałek leci do Supertonica, zanim model skończy pisać resztę. Pierwszy kawałek jest cięty już na przecinku, średniku albo myślniku (po co najmniej 3 słowach), więc długie pierwsze zdanie („Jutro w Krakowie będzie słonecznie, około osiemnastu stopni…”) nie blokuje dźwięku. Dalej synteza idzie zdaniami: gdy gra jedno, następne już się generuje. „18,5 stopnia” zostaje w całości. `[CISZA]` i tagi `[MINUTNIK …]` są wycinane w locie.

| mózg | jak | pierwsze słowo (kolejne pytania) | pierwsza tura |
|---|---|---|---|
| **Claude** Sonnet 5.5 (domyślnie) | `claude -p --input-format stream-json` | **0,5–0,75 s** | ~2 s |
| **Codex** gpt-6-luna, effort low | `codex app-server` (JSON-RPC, ten sam co w aplikacji) | 0,8–1,2 s | ~2 s |
| Codex gpt-5.6-luna / gpt-6.1-sol | jw. | 0,9–1,3 s | 2,3–2,4 s |
| *dla porównania: `claude -p` / `codex exec` per pytanie* | *proces na pytanie, bez strumienia* | *5–7,5 s / 4,2–5,3 s* | |

**Wybór:** preferencje widgetu albo okno debug (mózg, model, effort), w locie, z zapisem do `data/settings.json`. Z linii poleceń: `--brain codex --model gpt-6-luna --effort low`. Lista modeli Codexa pochodzi z twojego konta (`model/list`), np. `gpt-6.2-*` na koncie ChatGPT nie działa i nie jest pokazywany.

**Myślenie (thinking)** jest domyślnie **wyłączone** (checkbox w UI, `--thinking`). Claude dostaje wtedy `MAX_THINKING_TOKENS=0` i `--effort low`, a Codex effort `low`. Przy pytaniach asystenta Sonnet i tak prawie nie myśli (0 bloków thinking w testach), więc różnica jest głównie w zwięzłości: „Stolicą Australii jest Canberra.” zamiast wykładu o Sydney.

**Twoje globalne instrukcje nie przeciekają:** Claude dostaje `--setting-sources project` (bez `~/.claude/CLAUDE.md`). Codex nie da się zmusić do pominięcia `~/.codex/AGENTS.md`, więc jego prompt bazowy jest zastąpiony głosowym, a instrukcje dewelopera wprost nadpisują styl („bez przekleństw”).

### ✋ Przerywanie: „dobra, dość”

Kiedy asystent mówi, mikrofon **dalej słucha**. Segmenter czeka na pauzę w mowie, także po 25 sekundach. Whisper sprawdza bieżący fragment z ostatnich ~2,5 s, a po pauzie rozpoznaje całą wypowiedź:
- słowa, które asystent właśnie mówi, to **echo z głośników** i są odrzucane;
- wyraźne „stop”, „dość”, „zamknij się” albo „Wigner, utkaj” zatrzymuje głos i przerywa generowanie bieżącej odpowiedzi;
- gdy Basal uzna fragment za wypowiedź do Wignera, głos może zrobić krótką pauzę tylko między gotowymi fragmentami syntezy. Jeśli czas pauzy minie w trakcie odtwarzania, Wigner mówi dalej bez przerwy. W logu `tts_pause` podaje rzeczywisty czas oczekiwania;
- po odpowiedzi na pytanie wtrącone głosem lub na czacie Wigner sam wraca do pierwszego niedokończonego zdania. Przy kilku zmianach tematu domyka najpierw najnowszy wątek. Wyraźne „stop” podczas odpowiedzi kasuje również oczekujący powrót.

`--no-barge-in` wraca do starego trybu (mikrofon wyciszony na czas mówienia).

## 🛠️ Uprawnienia mózgu: internet i pełny agent (ze zgodami)

Domyślnie mózg ma tylko `Read` i `WebSearch` (snippety z wyszukiwarki) plus nasze narzędzia MCP. Więcej włączysz w preferencjach → **Asystent** → **Zachowanie**:

| poziom | co dochodzi | pytanie o zgodę |
|---|---|---|
| 🌐 **Internet** | `WebFetch`: czytanie stron i API (pogoda z Open-Meteo, kursy, artykuły) | nie, bo to tylko czytanie |
| 🛠️ **Pełny agent → Pytaj** (domyślnie) | Claude Code z okienkiem zgód, własna powłoka Codexa tylko do odczytu | Claude pyta o akcje wymagające zgody |
| **Auto** | Claude Code ocenia ryzyko, Codex używa `workspace-write` w wybranym folderze | Claude może jeszcze zapytać, Codex odmawia eskalacji |
| **Full access** | Claude `bypassPermissions`, Codex `danger-full-access` | bez okienek, także poza folderem |

Zmiana trybu dotyczy kolejnych tur. Folder w Full access określa miejsce pracy. Wbudowane narzędzia PC i serwery MCP mają własne uprawnienia, niezależne od ograniczeń powłoki Codexa.

**Głos szefa** — powiedz coś sam przy włączonym rozpoznawaniu mówców. W sekcji **Pełny agent** kliknij **Ustaw jako szefa** przy swoim ostatnim głosie. Wigner zapamięta numer głosu wraz z epoką rozpoznawania. Po resecie epoki przypisz głos od nowa. Samo przedstawienie się nie daje uprawnień. Głosowe „tak” i „zawsze” wymagają tego głosu, odmówić może każdy. Okienko nadal działa bez mikrofonu.

W każdym trybie prompt wymaga konkretnego zlecenia destruktywnej operacji na czacie lub od szefa. Przy braku rozpoznania lub kilku mówcach użyj czatu. Model może się pomylić, a rozpoznawanie mówców nie weryfikuje tożsamości biometrycznie. W Full access narzędzia nie wymuszają tej zasady technicznie.

**Jak działa zgoda:** Claude Code w trybie bez okienek ma haczyk `--permission-prompt-tool`. Podpinamy pod niego [perm_server.py](perm_server.py), mały serwer MCP. Przy każdej ryzykownej akcji pyta asystenta przez szynę zdarzeń, a asystent ([perms.py](perms.py)):

<img src="docs/perm-zgoda.png" alt="Okienko „Wigner prosi o zgodę”: polecenie, opis, Pozwól / Zawsze / Odmów" width="480">

- pokazuje **okienko w prawym dolnym rogu**, zawsze na wierzchu i **bez kradzieży fokusu**, żeby klawisze dalej szły tam, gdzie piszesz. Masz w nim polecenie, opis od Claude'a, ptaszek **Pozwól raz** (Enter), krzyżyk **Odmów** (Esc) oraz **Zawsze…**, które pokazuje zakres reguły przed jej zapamiętaniem,
- **pyta głosem** („Potrzebuję zgody: sprawdzić, ile zajmuje folder Pobrane.”) i łapie odpowiedź **tak / nie / zawsze**. Liczy się pierwsza: klik albo głos,
- czeka na decyzję bez limitu czasu. Gdy asystent nie żyje, serwer zgód też odmawia, nigdy nie przepuszcza sam.

**„Zawsze” jest wąskie:** konkretne polecenie (`git status`, `du`) albo folder dla zmian w plikach. Polecenia złożone (`;` `&&` `|` `>` `` ` `` `$(`) i niebezpieczne (`rm`, `del`, `format`, `powershell`, `curl`, `git push`…) nigdy nie dostają „zawsze”. Zapamiętane zgody widać w preferencjach, każdą można wywalić ✕. Polecenia tylko do odczytu (`ls`, `echo`, `pwd`…) Claude Code przepuszcza sam, bez pytania, tak jak w terminalu.

Sprawdzone na prawdziwym `claude -p`: po „Pozwól” `mkdir` utworzył folder, po „Odmów” folderu nie ma, a Claude odpisał, że nie będzie obchodził decyzji, i zapytał, co zrobić inaczej. Okienko zgód obsługuje tylko Claude.

**Cache promptów:** mózg to jeden proces Claude Code na wiele pytań, więc stały prompt systemowy i dotychczasowa rozmowa idą z cache. Log pokazuje to przy każdej odpowiedzi: `🤖 …  (Claude: pierwsze słowo … s, całość … s, sesja, cache NN% z N tok.)`, czyli jaka część wejścia przyszła z cache. Nowa sesja (zmiana ustawień, imienia, profilu, uprawnień albo co 20 tur / 30 min) zaczyna cache od nowa.

## 🖥️ Asystent na kompie: narzędzia (MCP)

Mózg (Claude albo Codex) dostaje **własny serwer narzędzi** [pc_tools.py](pc_tools.py) przez MCP. Woła je ze strukturalnymi parametrami, a wynik wraca do niego:

| narzędzie | co robi |
|---|---|
| `media`, `volume`, `now_playing` | play/pauza/następny, głośność (ustaw, zmień o, wycisz), co gra (Spotify / TIDAL / YouTube z tytułów okien) |
| `open`, `search_web` | program po nazwie (Menu Start + aplikacje ze sklepu, ~850 pozycji: „kalkulator”, „spotify”, „vs code”), strona, plik; wyszukiwanie w Google / YouTube / mapach / Wikipedii / Allegro |
| `list_windows`, `window`, `close_app` | okna: pokaż, przełącz, zminimalizuj, zamknij; zamknięcie programu (grzecznie albo `force`) |
| `system_action`, `system_info`, `screenshot` | zablokuj / uśpij / **wyłącz (`shutdown /s /hybrid /t 0`)** / restart / wyloguj; CPU, RAM, dysk, co zjada pamięć; zrzut ekranu do Obrazy/Wigner |
| `notify` | natywne powiadomienie Windows od Wignera z tytułem i treścią |
| `clipboard`, `type_text` | schowek (odczyt/wstaw), wpisanie tekstu w aktywne okno |
| `note`, `open_folder`, `find_files` | listy w `data/notes/` (zakupy, notatki, do zrobienia…), foldery (pobrane, dokumenty…), szukanie plików po nazwie |
| **`reminder`** | przypomnienia na godzinę / dzień, **cykliczne** (codziennie, w dni robocze, co tydzień), lista, usuwanie. Przeżywają restart |
| **`watch_words`**, **`standing_order`** | **zlecenia na rozmowie nie do Wignera**: strażnik słów (regex albo `@wulgaryzmy`) i cykliczne zlecenie w osobnej sesji, wiersze do .xlsx / .csv / .txt. Szczegóły niżej ⬇️ |
| **`look_at_screen`** | **widzi ekran**: zrzut aktywnego okna / monitora / wszystkich monitorów, pomniejszony do 1568 px, JPEG, wraca do mózgu jako obraz MCP |
| **`office`** | **Excel i Word bez okna i bez focusu**: czytanie, wpisywanie (z formułami), czyszczenie, nowe arkusze i pliki, zamiana tekstu w Wordzie. Szczegóły niżej ⬇️ |
| **`powershell`** | **dowolne polecenie**, gdy nie ma gotowego narzędzia |

W zadaniach cyklicznych opcja **Powiadomienia o nowych wpisach** włącza dymek Windows po każdym zapisanym wierszu. Możesz też poprosić Wignera o zmianę tej opcji dla istniejącego zlecenia.

**Bezpiecznik jest w prompcie, nie w kodzie:** przed rzeczami nieodwracalnymi (wyłączenie / uśpienie / restart, zamknięcie programu, kasowanie, zmiany w systemie) asystent **pyta głosem** („Na pewno wyłączyć komputer?”) i wykonuje dopiero po „tak”. Tryb rozmowy łapie odpowiedź bez imienia. Test: „wyłącz komputer” → pytanie i zero wywołań narzędzi; „nie” → „Spokojnie, nic nie wyłączam.”

Odpowiedź zaczyna się od krótkiego „Już sprawdzam.” (pierwsze słowo ~0,8 s), a narzędzie działa w tle; cała tura z narzędziem trwa ~4–5 s. Każde wywołanie trafia do logu sesji (`tool_call` / `tool_result`) i do `data/logs/tools.jsonl`. Claude dostaje serwer przez `--mcp-config`. Codex przez `mcp_servers`, a jego prośby o zgodę akceptujemy **tylko dla serwera `pc`** (własny shell Codexa dalej jest zablokowany). Ręczny test narzędzia:

```powershell
.venv\Scripts\python pc_tools.py call volume "{}"
.venv\Scripts\python pc_tools.py call note '{"action": "read", "list": "zakupy"}'
```

### 🖱️ Sterowanie pulpitem: operator na mocniejszym modelu

„Wigner, znajdź mi w przeglądarce rozkład pociągów do Krakowa” → szybki mózg (Sonnet) mówi „Dobra, przejmuję pulpit” i dodaje tag `[STERUJ …]`. Pulpit przejmuje wtedy **operator**, czyli osobna sesja na **mocniejszym modelu**: **Opus** u Claude'a, a u Codexa pierwszy model z „sol” w nazwie z listy twojego konta. Model wybierasz w preferencjach → **Asystent** → **Sterowanie komputerem** → **Osobny model do sterowania pulpitem**: z ptaszkiem operator jedzie na wybranym modelu (domyślnie Opus), bez ptaszka na tym samym co rozmowa (np. Sonnet: szybciej i taniej, ale gorzej celuje myszą). W pliku: `data/settings.json` → `"operator_separate"` i `"operator": {"claude": "opus", "codex": "gpt-6.1-sol"}`. Operator jedzie w pętli `look_at_screen` → `mouse` / `key` / `type_text` → `look_at_screen` i mówi tylko na starcie, przy ważnych momentach i na koniec.

| narzędzie | co robi |
|---|---|
| `mouse` | click / double_click / right_click / move / drag / scroll w punktach **ostatniego zrzutu** (przeliczanie na prawdziwe piksele z DPI robi `pc_tools`) |
| `key` | skróty i klawisze: `ctrl+l`, `alt+tab`, `win`, `tab tab enter` |

**Widać, że AI steruje:** dookoła ekranu świeci cyjanowa ramka z błyskiem, który obiega obwód, a u góry jest pigułka „Wigner steruje komputerem · Esc albo klik = stop” ([takeover.py](takeover.py)). Nakładka jest przezroczysta dla myszy i **wyłączona z przechwytywania ekranu**, więc model jej nie widzi na zrzutach.

Ramka przeszkadza (nagrywasz ekran, prezentujesz, po prostu wkurza)? Preferencje → **Asystent** → **Sterowanie komputerem** → **Ramka „Wigner steruje komputerem”**. Wyłączona chowa ramkę i pigułkę, ale **hamulec zostaje**: hooki dalej chodzą w tle (`takeover.py --headless`), więc twój klik albo Esc nadal zatrzymuje AI. Ustawienie siedzi w `data/settings.json` → `"takeover_overlay": false`.

**Ikona w trayu pokazuje stan:** szara = brak połączenia, fioletowa = czeka, zielona z pierścieniem = słucha, bursztynowa z kropkami = myśli, cyjanowa ze słupkami = mówi. Kula wypełnia całą ikonę i ma ciemną obwódkę, więc widać ją i na jasnym, i na ciemnym pasku zadań. Rysowana w kodzie (`tray.rs`, wygładzanie z odległości do krawędzi), podmieniana tylko przy zmianie stanu.

<img src="docs/tray-icons.png" alt="Ikony traya: brak połączenia, czeka, słucha, myśli, mówi — w 32 i 16 px, na ciemnym i jasnym pasku, bez i z czerwoną kropką operatora" width="100%">

**Kropka w trayu:** dopóki operator trzyma pulpit, ikonka Wignera w trayu ma czerwoną kropkę (jak „nagrywanie”), a dymek mówi „steruje komputerem — klik albo Esc = stop”. Działa też z wyłączoną ramką. Podmiana ikony to jedno `Shell_NotifyIcon`, natychmiastowe. Opóźnienie to najwyżej jedna klatka widgetu (przy schowanej chmurze 0,5 s), a operator i tak myśli kilka sekund przed pierwszym ruchem.

**Koniec imprezy jednym ruchem:** twój **klik** albo **Esc**. Hooki niskiego poziomu odróżniają cię od AI, bo ruchy wysłane programowo Windows oznacza flagą *injected*. Po stopie:
- `pc_tools` odmawia kolejnych ruchów („ZATRZYMANE przez człowieka”),
- asystent przerywa turę operatora i mowę,
- ramka robi się czerwona i znika.

Inne bezpieczniki:
- limit 60 ruchów na zadanie,
- zakaz wpisywania haseł, PIN-ów i danych kart,
- przed nieodwracalnym klikiem (wysłanie, zakup, kasowanie) operator staje i pyta.

Sprawdzone: Opus dostał zadanie „najedź na zegar i powiedz, która godzina” i trafił w zegar w rogu paska zadań co do piksela (16 s, 2 narzędzia).

### ⏰ Przypomnienia, które przeżyją restart

„Przypomnij mi jutro o dziewiątej, żeby zadzwonić do mamy” → narzędzie `reminder` → [data/reminders.json](reminders.py). Minutniki z tagu `[MINUTNIK …]` lądują w tym samym pliku, więc wyłączenie asystenta ich nie kasuje. Wątek w asystencie co sekundę sprawdza, co wybiło, i mówi to na głos („Przypomnienie: …”, „Minutnik: makaron. Czas minął.”). Jak asystent był wyłączony, po starcie powie **„Przegapione przypomnienie z 9:00: …”**. Cykliczne przesuwają się na następny termin, a jeśli komputer leżał kilka dni, doganiają teraźniejszość zamiast wystrzelić serią. Lista z odliczaniem i 🗑 jest w preferencjach widgetu i w oknie debug.

### 🤬 „Zapisuj wszystkie przekleństwa”, czyli zlecenia na rozmowie, która nie jest do Wignera

Bramka basala słusznie uznaje „kurwa mać” za zdanie nie do asystenta, więc mózg nigdy go nie widzi. Zlecenie „zapisuj w Excelu każdy wulgaryzm” obiecane zwykłym mózgiem po prostu by nie działało. Dlatego idzie ono **obok bramki** ([standing.py](standing.py)), na dwa sposoby:

| | 👂 strażnik słów (`watch_words`) | 📋 stałe zlecenie (`standing_order`) |
|---|---|---|
| kiedy | przy **każdej** usłyszanej linii, jeszcze przed bramką | od 2 minut do 24 godzin, tylko gdy padło coś nowego |
| czym | wzorzec: regex albo gotowy zestaw `@wulgaryzmy` | osobna sesja z narzędziami, równolegle z rozmową |
| co widzi | jedną linię | profil użytkownika, bieżącą sytuację i transkrypcję **od poprzedniego przebiegu** (według `last_t`, w granicach bufora transkrypcji) |
| koszt | zero, wiersz w pliku po ~1 s | jedno wywołanie na przebieg, nic w ciszy |
| do czego | „zapisuj przekleństwa”, „licz, ile razy pada «w sumie»” | „notuj pomysły na prezenty”, „wypisuj zadania z narady” |

Harmonogram wykonuje raporty po kolei. Każdy przebieg używa osobnej sesji z aktualnie wybranym modelem i odczytuje nowe wpisy z ostatniej doby. W trakcie raportu można rozmawiać z Wignerem.

Serwer PC może jednocześnie wykonywać trzy niezależne odczyty (okna, odtwarzacz, stan systemu, wyszukiwanie plików i rozmów). Operacje zmieniające stan czekają na wcześniejsze odczyty. Przy włączonych szybkich komendach minutnik, multimedia i głośność mogą działać w trakcie wyszukiwania, o ile nie ma odtwarzania odpowiedzi ani oczekującej zgody.

Mózg sam wybiera narzędzie i zapisuje je w `data/watchers.json` / `data/orders.json`. Asystent przeładowuje je po zmianie pliku, bez restartu. Wiersze trafiają do **.xlsx** (przez `office`, w tle, także do skoroszytu otwartego u ciebie, pod ostatnim zajętym wierszem), **.csv** albo **.txt**. Zapisy idą przez jeden wątek z kolejką: kilka przekleństw z jednego zdania to jedno otwarcie pliku, a Excel z otwartym oknem dialogowym dostaje ponowną próbę za 20 s. Zestaw `@wulgaryzmy` łapie rdzenie z odmianami i przedrostkami („zajebisty”, „spierdalaj”, „chujowym”), ale nie „duplikat”, „principal” ani „Kurdystan”. Tekst od `=`/`-` nie zamienia się w formułę.

W zadaniu cyklicznym układ raportu możesz wpisać w treści polecenia. Do **.txt** i **.md** model przygotowuje blok tekstu. Do **.csv** i **.xlsx** dobiera kolumny przy pierwszym zapisie nowego raportu, a kolejne wpisy trzymają układ tabeli. Żeby zacząć raport z innym układem, wskaż nowy plik.

Każdemu zleceniu możesz ustawić osobne myślenie i kontekst. Na przykład „W zleceniu Kronika włącz myślenie, dołącz ostatni wpis i trzy minuty wcześniejszej rozmowy”. Opcje znajdziesz też w edycji zlecenia w sekcji **Co jakiś czas**. Narzędzie `standing_order` przyjmuje je przy `add` i przy `configure` (podaj nazwę lub id w `name`). Zmiana samych opcji zachowuje harmonogram i pozycję w transkrypcji.

| Opcja | Działanie |
|---|---|
| `thinking` | `true` włącza myślenie, `false` je wyłącza, `"inherit"` przywraca ustawienie rozmowy (domyślne). |
| `context_min` | Od 0 do 1440 pełnych minut przed pierwszą nową linią. Domyślnie 0. Tło kończy się na ostatniej przetworzonej linii i nie sięga przed utworzenie lub wznowienie zadania. |
| `previous_entry` | Przy `true` dołącza ostatni zapisany wiersz Excela lub CSV albo końcówkę TXT lub Markdown (do 6000 znaków). Domyślnie wyłączone. |

Model dostaje wcześniejszą rozmowę i fragment raportu osobno, z instrukcją zachowania stylu i pomijania starych zdarzeń w nowym okresie. Samo tło nie wywołuje modelu. Po dłuższej ciszy w oknie może nie być wcześniejszych wypowiedzi.

Test bez asystenta: `python tools/test_standing.py` (zdania-pułapki + prawdziwe zlecenie na Haiku: z rozmowy o urodzinach wyciąga „słuchawki do biegania” i „kurs sushi” dla Marka w ~5 s).

### 👀 Co mam na ekranie?

„Co to za błąd?”, „przeczytaj mi to”, „co tu jest?” → `look_at_screen` robi zrzut aktywnego okna (bez niewidzialnej ramki cienia, z prawdziwymi pikselami przy skalowaniu DPI) i oddaje go jako `{"type": "image"}` w wyniku MCP. Claude i Codex widzą obraz, a odpowiedź jest krótka i na głos. Zmierzone: ~3,6 s na całą turę z patrzeniem (Claude Sonnet), ~5 s na Codexie. Zrzut nie zostaje na dysku. `screenshot` jest osobny i zapisuje plik do Obrazy/Wigner.

### 📊 Excel i Word bez otwierania okna

„Wpisz do budżetu czynsz 2500 pod prądem”, „ile wyszło w kolumnie C?”, „zamień w umowie Kowalskiego na Nowaka” → narzędzie `office` ([office.py](office.py)). Bez `open`, bez myszy, bez całego sterowania pulpitem i **bez kradzieży focusu**: dalej piszesz, gdzie pisałeś.

- **Plik otwarty u ciebie** w Excelu/Wordzie → edycja w twojej instancji, zmiana pojawia się na żywo, a okno się nie aktywuje. `save=false` zostawia zmianę niezapisaną (widzisz ją i sam decydujesz). Instancję łapie po oknach (`XLMAIN`→`EXCEL7`, `OpusApp`→`_WwG`, `AccessibleObjectFromWindow`), bo `GetActiveObject` zawodzi: Excel rejestruje się w ROT dopiero po pierwszej utracie focusu i przy kilku instancjach widać tylko jedną. Zapasowo moniker pliku w ROT.
- **Plik zamknięty** → osobna, **ukryta** instancja Office z wyłączonymi makrami (`AutomationSecurity` = force disable), alertami i aktualizacją linków. Po wywołaniu zamyka swoje pliki i wychodzi, ale tylko jeśli to na pewno jej własna, niewidoczna i pusta instancja. Gdyby `CreateObject` podpiął się pod twojego Office, narzędzie nic nie rusza.
- **Excel:** `info` (arkusze i zakresy), `read` (zakres albo cały używany, `formulas=true` pokazuje formuły), `write` (komórka startowa + lista wierszy, `=` na początku to formuła), `append` (wiersze pod ostatnim zajętym, nagłówek dla pustego arkusza), `clear`, `add_sheet`, `create`. **Word:** `info`, `read`, `replace` (wszystkie wystąpienia), `append`, `create`. `create` nigdy nie nadpisuje istniejącego pliku.
- Zmierzone: ~3–4 s na wywołanie w tle (sam start ukrytego Excela/Worda); na pliku otwartym u ciebie szybciej, bo nic nie startuje. Okno z focusem przed i po: to samo.

```powershell
.venv\Scripts\python pc_tools.py call office '{"app": "excel", "action": "read", "file": "budzet.xlsx"}'
```

### Kasowanie transkrypcji na hasło

W **Preferencje → Asystent → Ochrona transkrypcji** wpisz słowo lub całe zdanie i wybierz, ile ostatnich sekund usunąć. **Przetestuj hasło** przez 20 sekund pokazuje na żywo tekst rozpoznany przez Whispera. Liczy się kolejność słów, a wielkość liter i interpunkcja są pomijane. Podgląd jest tylko w ustawieniach, a próba zachowuje historię. Po zapisaniu włączonej opcji wypowiedz hasło w jednej wypowiedzi przed kolejnym poleceniem. Wigner pomija wypowiedź zawierającą hasło, usuwa zakres z bieżącej historii i jej eksportu oraz zaczyna nową sesję modelu. Następne polecenie działa od razu. Kasowanie dotyczy historii Wignera. Dane już wysłane do modelu, zapisane w osobnych raportach lub logach sprzed kasowania pozostają tam.

### Lokalne skille Wignera

Gdy mózgiem jest Claude, Wigner ładuje własne skille z `data/.claude/skills/<nazwa>/SKILL.md`. Możesz poprosić go o utworzenie lub poprawienie skilla. Zapis wykonuje narzędzie `save_skill` i ogranicza się do plików `SKILL.md` w tym katalogu. Claude wykrywa nowe pliki i poprawki podczas tej samej sesji.

### 🧩 Integracje z palca (bez grzebania w JSON-ie)

![integracje](docs/integrations.png)

Preferencje → **INTEGRACJE** → „+”. Po lewej lista tego, co jest podłączone: kafelek z ikoną, stan (np. „9 narzędzi” albo „nie można połączyć”) i kropka. Po prawej galeria gotowców i formularze:

| gotowiec | co wpisujesz |
|---|---|
| **Philips Hue** | nic: „szukaj mostka” → „naciśnij przycisk na mostku” (pulsująca kula) → pokoje jako żetony |
| **Home Assistant** | adres i token |
| **Zitter** | nic, Wigner wykrywa zainstalowany Zitter Browser Bridge |
| **Pamięć** | nic, jeden klik |
| **Pliki** | folder |
| **Własny serwer MCP** | nazwa, opis dla asystenta, *program* (polecenie + zmienne) albo *adres* (URL + token) |

Każdy wpis ma przełącznik „asystent może używać bez pytania”. Klik w integrację otwiera ją do edycji, a „usuń” trzeba kliknąć dwa razy. Sekrety nie wracają do UI (lecą jako `••••`), a puste pole tokenu przy edycji znaczy „zostaw, jak było”. Błędy, np. nieistniejący folder, pokazują się przy formularzu. Zapis to nowa sesja mózgu z rozgrzewką w tle ([integrations.py](integrations.py)).

### Zitter

W Windows otwórz w Zitterze **Ustawienia → Asystent AI** i dodaj mostek do Codexa lub Claude Code. Jeśli już go masz, pomiń instalację. W menu rozszerzeń włącz **Zitter Browser Bridge** dla wybranego profilu. W Wignerze wybierz **Preferencje → Integracje → Zitter** i zapisz. Gotowiec szuka programu w `%LOCALAPPDATA%\ZitterBrowserBridge\venv\Scripts\zitter-browser-mcp.exe`.

Powiedz „Wigner, streść aktywną kartę w Zitterze” albo „Otwórz Wikipedię w nowej karcie i wyszukaj efekt Dopplera”. Wigner może też przewijać, klikać i wypełniać formularze. Ma dostęp do stron po zalogowaniu. Mostek może ponownie uruchomić zamkniętą przeglądarkę. Żeby odciąć dostęp do profilu wszystkim klientom, wyłącz go w rozszerzeniu. Żeby odłączyć tylko Wignera, wyłącz integrację w jego preferencjach.

### 🔌 Własne serwery MCP

**Filmy z subskrypcji Gemini (Windows, Edge).** Włącz wpis `gemini-video` z przykładu poniżej, ustawiając ścieżki do Pythona Wignera i `gemini_video.py`. Serwer potrzebuje pakietu `playwright` z `requirements.txt` i zainstalowanego Edge. Przy ręcznej zmianie konfiguracji uruchom Wignera ponownie.

Z katalogu projektu uruchom `.\.venv\Scripts\python.exe gemini_video.py login`. W otwartym oknie zaloguj się na konto z generowaniem filmów, sprawdź opcję „Utwórz film”, a następnie zamknij okno. Profil sesji znajduje się w `%LOCALAPPDATA%\Wigner\GeminiEdge`. Powtórz logowanie, jeśli sesja wygaśnie.

Powiedz np. „Wigner, wygeneruj film z kotem za kierownicą malucha”. `generuj_film(opis)` zwraca ID, a `status_filmu(id)` podaje stan i ścieżkę do MP4 w `data/gemini_video`. Generowanie działa w tle, po jednym filmie naraz, i zużywa limit konta Gemini. Jeśli pobieranie się nie uda po wysłaniu opisu, sprawdź historię Gemini przed ponowieniem.

Po zapisaniu MP4 Wigner sam dodaje do czatu ścieżkę i ID filmu. Przy włączonym głosie mówi też, że film jest gotowy. Jeśli zadanie się nie uda, w czacie pojawi się przyczyna. Wigner odbiera zaległe wyniki również po ponownym uruchomieniu.

Każdy serwer MCP, który działa z Claude Code, podepniesz do Wignera. Skopiuj [mcp_servers.example.json](mcp_servers.example.json) do `data/mcp_servers.json` (plik jest w `.gitignore`, więc tokeny nie pojadą do repo) i dopisz swoje:

```json
{
  "mcpServers": {
    "pamiec": { "description": "trwała pamięć o domownikach", "command": "npx", "args": ["-y", "@modelcontextprotocol/server-memory"] },
    "dom":    { "description": "Home Assistant", "type": "http", "url": "http://homeassistant.local:8123/api/mcp",
                "headers": { "Authorization": "Bearer …" } }
  }
}
```

Format jest jak w Claude Code (`command`/`args`/`env` albo `type: http` + `url` + `headers`), plus trzy nasze pola:

| pole | co robi |
|---|---|
| `description` | trafia do promptu mózgu: do czego jest ten serwer |
| `disabled: true` | serwer wyłączony (przełącznik w UI zapisuje dokładnie to) |
| `allow: false` | nie zezwalaj z góry na jego narzędzia. W trybie `-p` nie ma kogo pytać, więc Claude ich po prostu nie użyje |

Claude dostaje scaloną konfigurację przez `--mcp-config` + `--allowedTools mcp__<serwer>`. Codex dostaje ją w `mcp_servers` wątku, a prośby o zgodę akceptujemy tylko dla serwerów z tej listy. Stan połączenia (🟢 connected / 🔴 failed) i liczba narzędzi przychodzą z mózgu: od Claude'a ze zdarzenia `init`, od Codexa z `mcpServerStatus/list`. Widać je w preferencjach i w oknie debug, a w logu jako `🔌 MCP w sesji …`. Włączenie albo wyłączenie serwera w UI to nowa sesja mózgu z rozgrzewką w tle. Sprawdzone end-to-end na testowym serwerze-kostce: „rzuć kostką dwudziestościenną” → `mcp__kostka__rzuc` → „Wypadło jedenaście.”, na Claudzie i na Codexie.

Wigner sprawdza `data/mcp_servers.json` co 2 sekundy. Po dwóch zgodnych odczytach zmienionej konfiguracji aktywnych serwerów odświeża sesję w przerwie w rozmowie. Dotyczy to zarówno HTTP (np. nowy token w nagłówkach), jak i stdio (np. nowa komenda lub zmienne środowiskowe). Niepełny JSON i zmiany formatowania nie wywołują restartu. Plik `data/mcp.json` powstaje automatycznie dla Claude'a.

Gdy silnik zgłosi awarię lub pominie włączony serwer na liście, Wigner ponawia połączenie po 10, 30 i 120 sekundach od kolejnych niepowodzeń. Jeśli serwer plików wskazuje nieistniejący katalog lokalny, Wigner czeka z ponowieniem na jego powrót. Jedno odświeżenie sesji łączy ponownie wszystkie serwery. Każdy ma osobny limit, który odnawia się po udanym połączeniu lub zmianie jego ustawień. Po wyczerpaniu prób pozostaje zwykła rotacja sesji albo ręczne `reload_mcp`. Wigner nie powtarza poleceń użytkownika.

## Sesje Claude Code i Codexa

Włącz tryb agenta w ustawieniach mózgu. Do uruchamiania zadań, wysyłania i przerywania
w trybie „pytaj” Wigner używa tego samego mechanizmu zgód co przy poleceniach powłoki.
Sprawdzone na Windows z Claude Code CLI 2.1.327, Claude Desktop z silnikiem 2.1.352
i Codex CLI 0.178.0-alpha.5 z aplikacji. Potrzebne są zalogowane aplikacje i ich CLI w PATH.

- „Wigner, odpal nową sesję w projekcie Microchasm” użyje aktualnego mózgu. Bez zadania
  wyśle krótkie polecenie potwierdzenia gotowości, żeby powstała trwała rozmowa.
- „Uruchom Codexa w Microchasm, sprawdź testy i daj znać, jak skończy”.
- „Odpal w Claude na Fable nową sesję w Microchasm”.
- „Odpal w Codexie na Astrze z myśleniem xhigh w projekcie Wigner”.
- „Co ostatnio odpowiedział Claude w projekcie Wigner?”.
- „Odpisz mu, żeby sprawdził też obsługę błędów” albo „Pokaż tę rozmowę w aplikacji”.

Nazwy projektów mogą zawierać spacje. Wigner przeszukuje katalog nadrzędny repozytorium,
`~/Projects`, `F:/Projects` i `G:/Projects`. Dla Codexa sprawdza też projekty aplikacji
i używa pierwszego katalogu projektu. Dowiązania do tego samego folderu liczy raz.
Można podać pełną ścieżkę. Rozmowa docelowa działa we własnym kontekście i ma własne
uprawnienia, więc wysłanie zadania może spowodować zmiany w projekcie.

Domyślnie nowe sesje otwierają się w aplikacji i mogą przełączyć okno. Dopisz „w tle”
albo „bez okna” (`show=false`), żeby uruchomić zadanie bez interfejsu. Jeśli aplikacja
nie potwierdzi startu, sprawdź stan w oknie przed ponownym wysłaniem.

W `agent_start` można podać `model` i `effort` niezależnie. Bez obu parametrów Wigner
zostawia ustawienia aplikacji. W Codexie nazwa rodziny (np. `astra`) oznacza najnowszą
widoczną wersję z listy konta. Można wskazać też `gpt-6.2-astra`. Samo `effort`
używa domyślnego modelu z listy. Przed wysyłką Wigner odczytuje zapisane ustawienia
wątku. Niedostępny wybór zatrzymuje wysyłkę. Model samej Wignera się nie zmienia.

**Codex.** Wigner tworzy pusty trwały wątek przez app-server i zamyka to połączenie.
Otwiera wątek po ID w aplikacji i przekazuje jej pierwszą wiadomość przez kolejkę.
Sprawdza identyfikator wiadomości w historii rozmowy. Do istniejącego wątku dopisuje
wiadomość przez `thread/queue/add`. Zamknięty wątek może podjąć kolejkę dopiero po
otwarciu. „Pokaż tę rozmowę” otwiera go po ID. Status `notLoaded` opisuje połączenie
Wignera, więc do sprawdzania wyniku służy ostatnia zapisana tura. Nowy proces nie zatwierdza
automatycznie próśb o dodatkowe uprawnienia.

**Claude Desktop, zakładka Code.** Wigner otwiera nową rozmowę przez `claude --desktop`
i korzysta z Windows UI Automation. Wymaga angielskich etykiet w aplikacji, trybu Local
i pustego formularza w wybranym folderze. Przy otwieraniu pozwól aplikacji przejąć
fokus. Po rozpoznaniu formularza Wigner śledzi to samo okno także w tle. Sprawdza
treść przed wysyłką i nie powtarza kliknięcia po błędzie. Przy problemach sprawdź
szkic i historię. Etap ostatniej awarii i dostępny kod COM znajdziesz w
`data/agent_sessions/last_claude_ui_error.json`, bez treści rozmowy.
Jeżeli Claude pyta o zaufanie do folderu, decyzja należy do Ciebie. Wigner nie potwierdza
takich okien. Tytuł ustala Desktop. Wigner wybiera Fable, Opus, Sonnet lub Haiku z głównego
menu formularza i sprawdza etykietę przed wysyłką. Poziomy to `low`, `medium`, `high`,
`xhigh` (Extra) i `max`. Aplikacja może zapamiętać wybór dla kolejnych rozmów.
Wigner adresuje działającą rozmowę po ID i sprawdza
unikalność jej nazwy przed użyciem `SendMessage`. Wymaga to dodatkowego wywołania Sonnet.
Wiadomość może czekać na zgodę odbiorcy. Dla zadania uruchomionego na wyraźną prośbę
w tle „Pokaż w aplikacji” przenosi rozmowę do Desktop przez `--desktop --resume`.
Jeśli Claude nadal pracuje, osobny proces czeka do 24 godzin na zwolnienie historii.
Stan przeniesienia widać w polu `handoff` narzędzia `agent_read`. Po takim przeniesieniu
Claude może wymagać pierwszej wiadomości wpisanej w oknie (stan `spare`). Zamkniętą sesję
utworzoną przez Wignera można kontynuować bez otwierania okna. Wigner nie próbuje
równolegle wznawiać aktywnej rozmowy.

Serwer MCP `pc` wystawia `agent_list`, `agent_read`, `agent_start`, `agent_send`,
`agent_open`, `agent_watch` i `agent_stop`. Odczyt pokazuje do 12 ostatnich wiadomości
po 4000 znaków. Obserwacja przez `notify=true` lub `agent_watch` działa raz, maksymalnie
dobę. Powiadomienie trafia do czatu i korzysta z ustawień głosu. `agent_stop` obejmuje
tylko zadania prowadzone przez proces roboczy Wignera. Stan i obserwacje są w
`data/agent_sessions/`. Historia pozostaje u dostawców. Dla Claude'a Wigner czyta lokalne
pliki JSONL, a dla Codexa używa metod app-server, w tym eksperymentalnych.

## 💡 Philips Hue

Sterowanie światłem głosem przez **lokalne API mostka** (po LAN, bez chmury Philipsa):

```powershell
.venv\Scripts\python hue.py pair                  # znajdzie mostek w sieci; wtedy wciśnij przycisk na mostku
.venv\Scripts\python hue.py list                  # pokoje, strefy, lampy i ich stan
.venv\Scripts\python hue.py do salon "kolor #ff6a00 jasność 40"
```

Po sparowaniu (klucz ląduje w `data/settings.json`) asystent przy starcie czyta pokoje i lampy i dopisuje je do promptu mózgu. Mówisz „Wigner, zgaś światło w salonie”, a model dopisuje do odpowiedzi tag, który asystent wyłapuje ze strumienia i wykonuje w tle:

| tag | co robi |
|---|---|
| `[ŚWIATŁO salon \| wyłącz]` / `włącz` | gasi / zapala pokój, strefę albo pojedynczą lampę |
| `[ŚWIATŁO sypialnia \| kolor #ff2a00 jasność 30]` | kolor z HEX (przeliczany na CIE xy wzorem Philipsa) + jasność w % |
| `[ŚWIATŁO wszystkie \| ciepłe]` | biel: `ciepłe` / `neutralne` / `zimne` albo `temperatura 4000` (K) |

Kolor model wybiera sam („daj coś romantycznego” → ciepła czerwień). Nazwy pokoi dopasowuję bez polskich znaków i po fragmencie, a pokój wygrywa z lampą o podobnej nazwie. Jak coś nie wyjdzie (zła nazwa, mostek offline), asystent mówi to na głos.

## 🔬 Okno debug

Cały stan asystenta na jednym ekranie, plus ta sama chmura w podglądzie.

```powershell
cd ui
cargo run --release -p wigner-debug              # łączy się z asystentem na 127.0.0.1:47800
cargo run --release -p wigner-debug -- --demo    # udawany asystent, bez Pythona, Ollamy i mikrofonu
..\start.ps1 -Device 4 -Ui                        # cały stos + okno
```

**Co widać w oknie:**

| panel | co pokazuje |
|---|---|
| 🛠 Ustawienia | **imię asystenta** i **wybór mikrofonu** z listy, zmiana w locie, bez restartu |
| 🚥 Stan | połączenie, gotowość, VAD, Whisper, bramka, Claude, TTS, wyciszenie mikrofonu |
| 🎤 Mikrofon | RMS w dBFS, peak, wykres z ostatnich 20 s |
| 🚦 Bramka | ostatni werdykt: `p` z progiem i wszystkie sygnały basala (`directed`, `to_assistant`, `reply_to_human`, `phone`) |
| ⏱ Latencje | Whisper / bramka / Claude: ostatnia, średnia, p95 |
| 🕒 Oś czasu | tor na każdy etap pipeline'u (mowa → Whisper → bramka → Claude → TTS), 30 s–5 min, tooltip z treścią |
| 📜 / ⚡ / 🗒 | transkrypcja z werdyktami, surowe zdarzenia JSON z filtrem, log konsoli asystenta, złe linie protokołu |
| ☁ Chmura | ręczne wymuszenie nastroju i dźwięku, „kopnij”, suwaki (liczba cząsteczek do 1M, smugi, ekspozycja, kamera, tempo czasu) |
| 🖥 GPU | karta, backend, sterownik, rozmiar HDR, pamięć, czas klatki |

### Jak to jest poskładane

```
assistant.py ──► events.py ── TCP 127.0.0.1:47800, JSON lines ──► wigner-proto ──► AssistantModel
                 (hello + powtórka                                (klient z auto-     │
                  500 ostatnich zdarzeń)                           reconnectem)       ▼
                                                                         Mood (uśpiony / nasłuch / słyszy /
                                                                         rozważa / myśli / mówi / błąd)
                                                                                     │
                                                       wigner-cloud::Director ◄──────┘  płynny morf parametrów
                                                                 │
                         ┌───────────── GPU (wgpu 30, jeden encoder na klatkę) ─────────────┐
                         │ compute `sim`  → fizyka 64k+ cząsteczek w storage bufferze       │
                         │ render → HDR   → wygaszanie (smugi) + addytywne billboardy       │
                         │ composite      → tonemap + glow, premultiplied alpha             │
                         └──────────────────────────────────────────────────────────────────┘
```

| crate | rola |
|---|---|
| [`wigner-proto`](ui/crates/wigner-proto) | typy zdarzeń (serde), klient TCP w wątku, `AssistantModel` składany ze strumienia |
| [`wigner-cloud`](ui/crates/wigner-cloud) | `Director` (CPU: nastrój → parametry) + `CloudRenderer` (wgpu). **Zero zależności od egui/okien** |
| [`wigner-debug`](ui/crates/wigner-debug) | okno debug (eframe) |
| [`wigner-widget`](ui/crates/wigner-widget) | przezroczysta chmura na pulpicie + tray + preferencje |
| [`wigner-setup`](ui/crates/wigner-setup) | instalator: 5 ekranów, chmura z pyłu jako postęp, idempotentne kroki (uv, hf, ollama, cargo); `--update` robi pull, przebudowę i restart |

Ikona „Mgławica” mieszka w [`ui/assets`](ui/assets): `wigner.ico` (16–256 px, małe rozmiary rysowane osobno grubszą spiralą) i `wigner.png` dla okien egui. `build.rs` w widgecie, instalatorze i debugu wszywa ją w exe, więc łapie ją też skrót w menu Start. Po zmianie wyglądu: `.venv/Scripts/python ui/assets/make_icon.py`.

`wigner-cloud` ma dwa opcjonalne featury: `egui` (klej `egui_wgpu::CallbackTrait`) i `assistant` (stan asystenta → nastrój i dźwięk). Dzięki temu debug i widget reagują identycznie, a rdzeń renderera dalej nie wie nic o oknach.

**Dlaczego tak, a nie prościej:**
- Chmura renderuje się do **własnej tekstury HDR**, a do okna trafia przez kompozyt z premultiplied alpha. W egui siedzi na ciemnym tle, a w przyszłym widgecie siądzie tak samo na przezroczystym oknie bez przepisywania czegokolwiek.
- Kształty (kula, torus, pierścienie, mgławica) to **cele, do których cząsteczki ciągną sprężyną**, a nie geometria. Zmiana nastroju to płynna zmiana wag, a curl noise (pole bez dywergencji, liczone analitycznie) robi z tego dym zamiast galarety.
- Jasność jest normalizowana do liczby cząsteczek i długości smug, więc suwakiem od 1k do 1M zmieniasz gęstość, a nie prześwietlenie.
- SAPI nie oddaje amplitudy głosu, więc kiedy asystent mówi, `Director` sam syntetyzuje obwiednię mowy (sylaby ~4–6 Hz, frazy ~0,5 Hz).

### Protokół zdarzeń

Jedna linia = jeden obiekt z `t` (unix, s) i `type`. Asystent wystawia serwer i działa tak samo bez UI (`--events-port 0` wyłącza szynę).

| `type` | pola |
|---|---|
| `hello` | `pid`, `version`, `config`, `state{ready,vad,thinking,speaking,muted}` |
| `status` / `ready` | etap startu / wszystko wstało |
| `level` | `rms`, `peak`, `muted`, ~15 Hz (nie idzie do powtórki) |
| `vad` | `active` |
| `segment` → `asr` → `gate` | `dur_s` → `text`, `ms` → `p`, `directed`, `threshold`, `signals`, `ms` |
| `brain_start` → `brain_end` | → `reply`, `silent`, `secs` |
| `tts_start` → `tts_end` | `text` |
| `timer` / `timer_ring` | `secs`, `what` / `what`, `id`, `kind`, `late_s` |
| `reminders` | `items[{id,text,due,repeat,kind,label}]`, po każdej zmianie pliku (sticky) |
| `watch_hit` / `standing_order` | `name`, `file`, `rows` / `id`, `name`, `engine`, `prompt`, `reply`, `rows`, `secs` |
| `situation` | `text` (puste = brak), `until`, `since`, `actions[{phrases,keys}]` — sytuacja od mózgu (sticky) |
| `profile` | `name`, `about`, `style`, `tone`, `enthusiasm`, `length`, `address` — Personalizacja (sticky) |
| `perm_request` → `perm_done` | `id`, `tool`, `title`, `detail`, `note`, `always` → `id`, `decision`, `via` |
| `brain_perms` | `web`, `agent`, `dir`, `rules`, `mode`, `boss`, `last_voice`, `voice_label` — uprawnienia mózgu (sticky) |
| `situation_asking` | `text` — mózg układa sytuację z „Co teraz robisz?” (puste = skończył) |
| `operator_start` → `operator_end` | `task`, `brain`, `model` → `secs`, `interrupted` (czerwona kropka w trayu) |
| `mcp` / `mcp_status` | serwery `[{name,builtin,enabled,status,description,tools}]` (sticky) / surowy stan z mózgu |
| `log` / `error` | lustro konsoli / `msg` |
| `chat_line` / `chat_mark` / `chat_history` | nowa linia bufora `{t,kind,who,text,to_me}` (`kind`: heard / typed / assistant / sound) / linia `t` była „do mnie” / strona historii `items[…]`, `before`, `more` — czat w widgecie |

| `devices` | `devices[{index,name,default}]`, `current` (`null` = domyślny), `switchable` |
| `name` | `name`: imię, na które reaguje bramka i którym przedstawia się Claude |

**Kanał zwrotny (UI → asystent)** to ta sama linia JSON, tylko z kluczem `cmd`:

| `cmd` | co robi |
|---|---|
| `list_devices` | odśwież listę wejść |
| `set_device` + `index` | przełącz mikrofon w locie: nowy strumień wstaje, zanim stary się zamknie, więc jak się nie uda, nic nie milknie |
| `set_name` + `name` | zmień imię asystenta (bramka i prompt Claude'a od następnej wypowiedzi) |
| `add_reminder` + `text`, `at` (`GG:MM` albo `RRRR-MM-DD GG:MM`), `repeat` | dodaj przypomnienie z UI |
| `remove_reminder` + `id` | usuń przypomnienie |
| `clear_situation` | zakończ bieżącą sytuację przed czasem |
| `set_profile` + pola `profile` | zapisz Personalizację (`data/profile.json`); nowa sesja mózgu po 2 s spokoju |
| `set_situation` + `text`, `minutes`, `actions` | edycja sytuacji z okna (te same bezpieczniki klawiszy co tag) |
| `ask_situation` + `text` | „Co teraz robisz?”: mózg sam ustawia sytuację tagiem, bez mówienia |
| `set_brain_perms` + `web`, `agent`, `dir`, `mode`, `boss` / `remove_perm_rule` + `index` | uprawnienia mózgu i zapamiętane zgody |
| `perm_answer` + `id`, `decision` | odpowiedź na prośbę o zgodę: `allow` / `always` / `deny` |
| `set_operator` + `separate`, `model` | operator pulpitu: osobny model czy ten sam co rozmowa; `model` dla bieżącego mózgu |
| `set_voice_replies` + `enabled` | odpowiedzi głosem albo same napisy (`data/settings.json` → `voice_replies`) |
| `set_overlay` + `enabled` | pokaż / schowaj ramkę „Wigner steruje komputerem” (hamulec klik/Esc działa zawsze) |
| `set_mcp` + `name`, `enabled` / `reload_mcp` | włącz/wyłącz własny serwer MCP / przeczytaj `data/mcp_servers.json` od nowa |
| `chat_interject` | jednorazowe „Wtrąć się” bez wiadomości użytkownika |
| `chat_send` + `text` / `chat_history` + `before`, `limit`, `all` | wiadomość z czatu (bez bramki, jak „Wigner, …”) / strona historii: `limit` linii starszych niż `before` (brak = najnowsze), `all` = też rozmowa w pokoju |

Mikrofon i imię zmienione z UI lądują w `data/settings.json` i przeżywają restart. Jawne `--device` / `--name` z linii poleceń wygrywają, więc jak chcesz, żeby wybór z UI się trzymał, odpalaj bez `-Device`.

Nieznane typy UI łyka jako `Unknown` i pokazuje w logu zdarzeń, więc protokół można rozszerzać bez synchronizacji wersji.

## 🐞 Debugowanie: log sesji

Każde uruchomienie asystenta pisze **pełny log sesji** do `data/logs/<data>-<pid>.jsonl`, linijka po linijce, więc przeżyje nawet crash. Lecą tam wszystkie zdarzenia z szyny, plus to, czego UI nie pokazuje:

| zdarzenie | co |
|---|---|
| `session` | PID, argumenty, ustawienia, konfiguracja |
| `segment_dropped` / `asr_dropped` | odrzucone wypowiedzi z powodem (za krótkie, „cisza” wg Whispera, typowa halucynacja) |
| `respond_queued` | wypowiedź „do mnie” w trakcie myślenia/mówienia, czyli odpowiedź poszła do kolejki |
| `brain_debug` | ostatnie 8 000 znaków promptu, surowa odpowiedź, stderr, kod wyjścia, numer rundy |
| `tts_engine` / `tts_chunk` | którym silnikiem mówi (i czemu nie Supertonic), synteza zdanie po zdaniu z czasami |
| `crash` | nieobsłużony wyjątek z pełnym tracebackiem, też z wątków |

```powershell
python tools\show_log.py            # ostatnia sesja, po ludzku
python tools\show_log.py --full     # z pełnymi promptami Claude'a
python tools\show_log.py -f         # na żywo
python tools\show_log.py --last 10  # ostatnie 10 minut
```

**Jedna instancja:** asystent trzyma blokadę `data/assistant.lock`, a szyna zdarzeń i serwer TTS biorą porty na wyłączność. Widget ma nazwany mutex. Drugi egzemplarz od razu mówi „już działa” i wychodzi. Wcześniej dwa asystenty potrafiły słuchać jednego mikrofonu i odpowiadać jeden przez drugiego.

## 🧪 Testy

```powershell
.venv\Scripts\python eval_gate.py                          # bramka na scenariuszach + tabela progów
.venv\Scripts\python test_fast.py                          # szybkie komendy: co odpala, a co musi iść do mózgu
.venv\Scripts\python test_situation.py                     # sytuacja: tag, bezpieczne klawisze, frazy, wygasanie
.venv\Scripts\python assistant.py --wav data\scena.wav --no-tts   # cały pipeline z pliku zamiast mikrofonu
cd ui; cargo test                                           # protokół, model stanu, walidacja WGSL nagą
cargo run -p wigner-debug -- --demo --screenshot shot.png --screenshot-after 6   # zrzut okna i wyjście
```

## 📁 Pliki

| plik | co robi |
|---|---|
| [assistant.py](assistant.py) | pętla główna: audio → VAD → Whisper → bramka → Claude → TTS + akcje |
| [gate.py](gate.py) | bramka basala: stan rozmowy, 4 pytania, `combine()` |
| [perm_server.py](perm_server.py) · [perms.py](perms.py) | zgody w trybie agenta: serwer MCP pod `--permission-prompt-tool`, reguły „zawsze”, odpowiedź głosem |
| [situation.py](situation.py) | sytuacja od mózgu (`[SYTUACJA …]`): opis dla bramki, szybkie akcje fraza → klawisze, wygasanie |
| [brain.py](brain.py) | mózg: trwała sesja Claude Code albo `codex app-server`, strumień, przerywanie, cięcie odpowiedzi na zdania |
| [transcript.py](transcript.py) | bufor transkrypcji w SQLite, retencja 365 dni |
| [scenarios.py](scenarios.py) · [eval_gate.py](eval_gate.py) | zestaw testowy i ewaluacja |
| [events.py](events.py) | szyna zdarzeń dla UI (TCP, JSON lines, powtórka po połączeniu) |
| [speakers.py](speakers.py) · [diar_server.py](diar_server.py) | kto mówi: serwer Nemotron 3 Diarization (osobny venv, HTTP na 127.0.0.1:47802, strumień z pamięcią głosów) + imiona z tagu `[OSOBA …]` w `data/speakers.json` |
| [tts_server.py](tts_server.py) · [tts_onnx.py](tts_onnx.py) | serwer głosu (osobny venv), HTTP na 127.0.0.1:47801: Supertonic 3 / Chatterbox ONNX Q4 / torch |
| [pc_tools.py](pc_tools.py) | narzędzia „na kompie” dla mózgu (serwer MCP): media, okna, programy, system, notatki, przypomnienia, ekran, PowerShell |
| [office.py](office.py) | narzędzie `office`: Excel i Word przez COM, w twojej instancji albo w ukrytej, bez okna i bez focusu |
| [takeover.py](takeover.py) | nakładka „Wigner steruje komputerem”: świecąca ramka, stop klikiem albo Esc (hooki niskiego poziomu) |
| [integrations.py](integrations.py) | integracje z UI: gotowce (Pamięć, Pliki, Home Assistant) i własne serwery MCP → `data/mcp_servers.json`, bez sekretów w UI |
| [reminders.py](reminders.py) | przypomnienia i minutniki w `data/reminders.json`: terminy, powtarzanie, zapis atomowy |
| [standing.py](standing.py) · [tools/test_standing.py](tools/test_standing.py) | strażnicy słów i stałe zlecenia na rozmowie nie do Wignera, zapis wierszy do .xlsx / .csv / .txt |
| [mcp_servers.example.json](mcp_servers.example.json) | przykład własnych serwerów MCP → skopiuj do `data/mcp_servers.json` |
| [hue.py](hue.py) | Philips Hue: wyszukiwanie mostka, parowanie, pokoje/lampy, kolory → tag `[ŚWIATŁO …]` |
| [tools/make_dialog.py](tools/make_dialog.py) · [tools/test_diar.py](tools/test_diar.py) · [tools/test_tagging.py](tools/test_tagging.py) | rozmowa kilku głosów z Supertonica → diaryzacja na pliku → imiona od prawdziwego mózgu |
| [tools/show_log.py](tools/show_log.py) | podgląd logu sesji (`data/logs/*.jsonl`) |
| [tools/eval_actions.py](tools/eval_actions.py) | basal jako dopasowanie szybkich akcji: parafrazy i gadka, która nic nie może odpalić |
| [tools/test_peek.py](tools/test_peek.py) | wczesny podgląd szybkich akcji na nagraniach: segmenter + VAD + Whisper, bez mózgu i bez wciskania klawiszy |
| [ui/](ui) | widget na pulpicie + okno debug, chmura cząsteczek w Rust (wgpu + egui) |

## 🪤 Miny, na które już wdepnąłem (żebyś ty nie musiał)

- **Parakeet TDT v3 i Canary 1B v2 zamiast Whispera? Nie.** A/B na 100 prawdziwych nagraniach z mikrofonu (Whisper large-v3-turbo na GPU kontra oba modele NVIDIA w int8 na CPU przez `onnx-asr`):
  - **Parakeet** jest szybszy (mediana 0,28 s na CPU kontra 0,42 s Whispera na GPU) i na dłuższych zdaniach równie dobry. Nie da się mu jednak wymusić polskiego, więc krótkie zdania bierze za angielskie („Tak.” → „Yeah.”, „Dobre.” → „Do you think that's the same?”). Imienia nie łapie nigdy: „Wigner zgaś światło” → „Wigners światło”, „Wignar” → „Big Nar”.
  - **Canary** ma polski wymuszony, ale na ciszy i szumie wymyśla liczby („zero”, „pięć”, „osiem”), raz się zapętlił na 107 s, a „Wigner zgaś światło” to u niego „Biegnij, zgasz światło”.
  - **Whisper** z filtrem halucynacji wygrywa na tym, co tu najważniejsze: krótkie polecenia i imię. Na długich wypowiedziach wszystkie trzy wypadają podobnie.

- **`claude -p` wisi** na „ustaw minutnik”: Claude Code odpala sobie `sleep` w tle i czeka. Rozwiązanie: `--tools Read,WebSearch` plus własne lokalne akcje przez tagi `[MINUTNIK …]`.
- **`claude -p` wisi bez `stdin=DEVNULL`.**
- **`hotwords=imię` w Whisperze** sprawia, że Whisper wstawia imię wszędzie. Nie używać.
- **SAPI `PromptBuilder` bez `pl-PL`** czyta polski tekst angielską fonetyką („Kurta GJA Polozylum Teokulary”).
- **Whisper na CPU** (Threadripper 1920X): ~18 s na 3 s audio. Na GPU ~0,5 s. Pod Windowsem trzeba dociągnąć `nvidia-cublas-cu12` i `nvidia-cudnn-cu12`.
- **Excel przez COM z Pythona:** krotka krotek (`((1, 2), (3, 4))`) przypisana do `Range.Formula` przez comtypes **nie** staje się tablicą 2D, arkusz zostaje pusty bez błędu. Zapis idzie wiersz po wierszu (1-D tablica = wiersz). `Range.Offset` liczy od 0, a `Cells` od 1.
- **Excel z `UserControl=False` sam zamyka skoroszyt**, gdy zniknie ostatnia zewnętrzna referencja COM. Na żywej instancji `office` ustawia `UserControl=True`, zanim cokolwiek zrobi.
- **Asystent słyszy sam siebie**, więc mikrofon jest wyciszany na czas TTS.

## 🗺️ Co dalej

- [ ] tydzień logów z prawdziwego mikrofonu → `basal-calibrate` na własnych danych
- [x] kto mówi: Nemotron 3 Diarization strumieniowo + imiona nadawane przez mózg z samej rozmowy („jestem Spider, jest ze mną Józef”)
- [ ] mówcy w instalatorze (`.venv-diar`) i w oknie debug / widgecie (etykiety głosów, lista osób w „Teraz”)
- [ ] głos właściciela na stałe (odcisk z kreatora), żeby przeżył restart serwera i dał tryb „polecenia tylko od szefa”
- [x] więcej lokalnych akcji (notatki, lista zakupów, sterowanie kompem)
- [ ] streaming odpowiedzi Claude'a → TTS, żeby nie czekać 7 s w ciszy
- [x] okno debug w Rust z chmurą cząsteczek na GPU
- [x] chmura jako przezroczysty widget na pulpicie + tray z preferencjami
- [x] prawdziwa amplituda głosu asystenta (Chatterbox) → chmura mówi w rytm słów
- [x] Chatterbox Q4 w ONNX: 1,2 GB VRAM, RTF ~1,4
- [ ] TTS szybciej niż realtime: fp16 w KV cache, CUDA graphs albo streaming tokenów z T3 do dekodera
- [x] Supertonic 3 jako domyślny głos: pierwsze słowo po ~0,5 s
- [ ] wybór głosu Supertonica w preferencjach widgetu
- [ ] chmura wpięta w tapetę (WorkerW), żeby przeżyła Win+D
- [x] kanał zwrotny UI → asystent: wybór mikrofonu, imię
- [x] przerywanie głosem („dobra, dość”) i wybór mózgu Claude / Codex z UI
- [ ] przerwanie + od razu nowe pytanie w jednym zdaniu („dość, a kto był królem strzelców?”)
- [x] Philips Hue: zgaś / zapal / kolor / jasność głosem
- [x] narzędzia na kompie (MCP): media, okna, programy, system, schowek, notatki, pełny PowerShell — z głosowym potwierdzaniem rzeczy nieodwracalnych
- [x] przypomnienia na godzinę / cykliczne, trwałe, z „przegapionymi” po starcie
- [x] zlecenia na rozmowie nie do Wignera: strażnik słów (`@wulgaryzmy` → Excel) i stałe zlecenia dla małego modelu w tle
- [x] rozumienie ekranu: „co to za błąd?” → zrzut jako obraz do mózgu
- [x] własne serwery MCP z pliku, ze stanem i przełącznikiem w UI
- [x] 6 stylów animacji: chmura, Knight Rider (z głosem KITT-a), orb, halo, fala, galaktyka
- [x] panel integracji: Hue z parowaniem, Home Assistant, Pamięć, Pliki, własny MCP
- [x] sterowanie pulpitem: operator na Opusie / sol, ramka „AI steruje”, stop klikiem albo Esc
- [x] instalator z chmurą z pyłu i automatyczne aktualizacje z GitHuba
- [x] szybkie komendy (światła, muzyka, głośność, minutnik) bez czekania na mózg — opcja
- [x] tryb debug z czasami etapów i podgrzewanie bramki / sesji w tle (koniec zimnych startów po przerwie)
- [x] mniej gadania: filtr grzeczności, bramka w oknie rozmowy, twarde [CISZA]; „Wigner?” wraca do przegapionej prośby
- [x] sytuacja ustawiana przez mózg (prezentacja): kontekst dla bramki + ciche szybkie akcje „dalej” → →
- [x] uprawnienia mózgu: internet (WebFetch) i pełny agent (Bash, pliki) ze zgodami w okienku i głosem
- [x] szybkie akcje: klawisz, muzyka, głośność, światło; basal łapie parafrazy („poproszę następne przeźrocze”)
- [x] wczesny podgląd szybkich akcji: slajd przeskakuje ~0,8 s po poleceniu, także na końcu gadki do sali
- [x] preferencje z paskiem nawigacji: Asystent, Personalizacja (szybkie wybory jak w ChatGPT), Teraz (sytuacja i akcje do edycji), Przypomnienia, Integracje, Wygląd, System
- [x] czerwona kropka w trayu, gdy operator trzyma pulpit; ramkę można schować (hamulec zostaje)
- [ ] Hue: sceny, stan świateł na żywo w prompcie („czy w kuchni się świeci?”)
- [ ] więcej komend z UI: wycisz, próg bramki

## 📜 Licencja

[MIT](LICENSE). Bierz, zmieniaj, buduj swojego Wignera.
