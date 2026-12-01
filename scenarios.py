"""Scenariusze testowe bramki. ctx = [(sekund_temu, kto, tekst)], label 1 = do asystenta.
Celowo większość BEZ imienia asystenta — to ma czaić z kontekstu."""

PRES = ("prowadzi prezentację w PowerPoincie i mówi głównie do publiczności; do asystenta mówi tylko "
        "krótkie polecenia slajdów (dalej, wstecz, przełącz, pokaż slajd…)")
PRES_CTX = [(85, "człowiek", "Jak widzicie, sprzedaż w drugim kwartale wzrosła o dwanaście procent."),
            (60, "człowiek", "To głównie zasługa nowego zespołu w Gdańsku, który ruszył w marcu."),
            (58, "asystent", "(wcisnąłem right)"),
            (30, "człowiek", "Tutaj macie podział na regiony, najmocniej rośnie południe.")]

S = [
    # ---------- oczywiste TAK ----------
    dict(ctx=[], last="Wigner, jaka jest jutro pogoda w Krakowie?", label=1, note="imię"),
    dict(ctx=[], last="Ustaw mi minutnik na dwanaście minut.", label=1, note="polecenie z ciszy"),
    dict(ctx=[], last="Przypomnij mi jutro o dziesiątej, żebym zadzwonił do księgowej.", label=1, note="przypomnienie"),
    dict(ctx=[], last="Ile to jest dwieście czterdzieści euro w złotówkach?", label=1, note="pytanie faktograficzne z ciszy"),
    dict(ctx=[], last="Włącz jakąś spokojną muzykę do pracy.", label=1, note="polecenie"),
    dict(ctx=[], last="Dodaj mleko i jajka do listy zakupów.", label=1, note="polecenie"),

    # ---------- follow-up po odpowiedzi asystenta ----------
    dict(ctx=[(20, "człowiek", "Wigner, jaka jest pogoda na weekend?"),
              (14, "asystent", "W sobotę słonecznie, około 18 stopni, w niedzielę możliwe przelotne opady.")],
         last="A w Zakopanem?", label=1, note="follow-up eliptyczny"),
    dict(ctx=[(30, "człowiek", "Ile kalorii ma banan?"),
              (25, "asystent", "Średni banan ma około 105 kalorii.")],
         last="A jabłko?", label=1, note="follow-up eliptyczny"),
    dict(ctx=[(12, "człowiek", "Ustaw minutnik na dziesięć minut."),
              (10, "asystent", "Ustawiłem minutnik na 10 minut.")],
         last="Dobra, jednak zrób piętnaście.", label=1, note="korekta polecenia"),
    dict(ctx=[(15, "człowiek", "Jak się robi sos holenderski?"),
              (8, "asystent", "Potrzebujesz żółtek, masła i soku z cytryny. Żółtka ubijasz na parze...")],
         last="Czekaj, ile tych żółtek?", label=1, note="dopytanie"),
    dict(ctx=[(18, "człowiek", "Napisz maila do Tomka, że spotkanie przesuwamy na czwartek."),
              (12, "asystent", "Napisałem szkic: Cześć Tomek, spotkanie przesuwamy na czwartek. Wysłać?")],
         last="Tak, wysyłaj.", label=1, note="potwierdzenie"),

    # ---------- pytanie do asystenta wplecione w rozmowę ludzi ----------
    dict(ctx=[(40, "człowiek", "Kochanie, kiedy właściwie ta twoja mama ma imieniny?"),
              (35, "człowiek", "Nie pamiętam, chyba w maju, ale nie jestem pewna."),
              (28, "człowiek", "No to trzeba sprawdzić.")],
         last="Kiedy są imieniny Haliny?", label=1, note="zapytanie o fakt po ustaleniu, że trzeba sprawdzić"),
    dict(ctx=[(25, "człowiek", "Jedziemy w sobotę do Wrocławia?"),
              (20, "człowiek", "No możemy, tylko nie wiem ile się jedzie."),
              (12, "człowiek", "Zaraz sprawdzę.")],
         last="Ile się jedzie samochodem z Poznania do Wrocławia?", label=1, note="po 'zaraz sprawdzę'"),

    # ---------- oczywiste NIE: rozmowa ludzi ----------
    dict(ctx=[(10, "człowiek", "Zrobisz kawę?")],
         last="Jasne, z mlekiem czy bez?", label=0, note="rozmowa dwojga"),
    dict(ctx=[(30, "człowiek", "Widziałeś gdzie są kluczyki od auta?"),
              (25, "człowiek", "Nie, sprawdź w kurtce.")],
         last="Nie ma ich w kurtce, cholera.", label=0, note="rozmowa"),
    dict(ctx=[(15, "człowiek", "Co chcesz na obiad?")],
         last="Może zamówimy pizzę? Nie chce mi się gotować.", label=0, note="propozycja do osoby"),
    dict(ctx=[(20, "człowiek", "Słuchaj, a ten raport dla klienta już poszedł?")],
         last="Jeszcze nie, wyślę go po południu, bo czekam na liczby od Marka.", label=0, note="rozmowa w pracy"),
    dict(ctx=[(8, "człowiek", "Mamo, mogę iść do Kuby?")],
         last="Najpierw odrób lekcje, potem pogadamy.", label=0, note="rodzic do dziecka (tryb rozkazujący!)"),
    dict(ctx=[(12, "człowiek", "Pomożesz mi z tą szafą?")],
         last="Przytrzymaj tutaj, a ja dokręcę śrubę.", label=0, note="polecenie do osoby"),
    dict(ctx=[(10, "człowiek", "Co tam u ciebie?")],
         last="A wiesz, stara bieda, w robocie urwanie głowy.", label=0, note="small talk"),

    # ---------- telefon (słychać jedną stronę) ----------
    dict(ctx=[(20, "człowiek", "Halo? No cześć Ania!"),
              (12, "człowiek", "Tak, jutro będę, a o której to jest?")],
         last="Dobra, to przypomnij mi jeszcze rano, okej?", label=0, note="'przypomnij mi' do osoby przez telefon"),
    dict(ctx=[(15, "człowiek", "Dzień dobry, dzwonię w sprawie zamówienia numer czterysta dwanaście.")],
         last="Kiedy możecie to wysłać?", label=0, note="pytanie przez telefon"),

    # ---------- do siebie ----------
    dict(ctx=[], last="Kurde, gdzie ja położyłem te okulary...", label=0, note="pod nosem"),
    dict(ctx=[], last="Dobra, jeszcze tylko ten jeden mail i fajrant.", label=0, note="do siebie"),
    dict(ctx=[], last="No i znowu się zawiesiło, no ja pierdolę.", label=0, note="przekleństwo do komputera"),

    # ---------- media ----------
    dict(ctx=[(10, "człowiek", "W dzisiejszym wydaniu: rząd przyjął projekt budżetu na przyszły rok.")],
         last="Minister finansów zapowiada obniżkę deficytu o pół punktu procentowego.", label=0, note="TV wiadomości"),
    dict(ctx=[], last="Zostań z nami, po przerwie pokażemy, jak w pięć minut przygotować obiad dla całej rodziny!", label=0, note="TV reklama"),

    # ---------- trudne NIE (wygląda jak polecenie / pytanie) ----------
    dict(ctx=[(20, "człowiek", "Słuchaj, ile to wyjdzie w euro, jak zapłacimy za ten hotel?"),
              (15, "człowiek", "Nie wiem, kurs jest jakieś cztery trzydzieści.")],
         last="No to policz, ile to będzie za tysiąc dwieście złotych.", label=0, note="'policz' do osoby, która podała kurs"),
    dict(ctx=[(30, "człowiek", "Wigner, włącz światło w kuchni."),
              (28, "asystent", "Włączyłem światło w kuchni."),
              (15, "człowiek", "Dzięki. Ej, chodź tu na chwilę."),
              (10, "człowiek", "Co jest?")],
         last="Zobacz, jak ten kot śmiesznie śpi.", label=0, note="po interakcji z asystentem, ale już do osoby"),
    dict(ctx=[(10, "człowiek", "Wigner to nawet spoko działa, wiesz?")],
         last="No, wczoraj mi przypomniał o dentyście. Polecam.", label=0, note="rozmowa O asystencie"),
    dict(ctx=[], last="Jak myślisz, czy Kasia przyjdzie dzisiaj na kolację?", label=0, note="pytanie, na które tylko człowiek zna odpowiedź"),
    dict(ctx=[(10, "człowiek", "Dobra, to kto zmywa?")],
         last="Ty zmywasz, ja wczoraj zmywałem.", label=0, note="rozmowa"),

    # ---------- trudne TAK ----------
    dict(ctx=[(60, "człowiek", "Dobra, siadam do roboty.")],
         last="Kurczę, jak się w Excelu robi tabelę przestawną?", label=1, note="pytanie-westchnienie, ale pytanie do kogoś kto wie"),
    dict(ctx=[(20, "człowiek", "Ej, jak się nazywał ten aktor z Gladiatora?"),
              (15, "człowiek", "Nie wiem, nie pamiętam, Russell coś tam?")],
         last="No dobra, kto grał główną rolę w Gladiatorze?", label=1, note="przeformułowanie pytania do wszechwiedzącego"),
    dict(ctx=[], last="Zapisz mi notatkę: kupić prezent dla taty do piętnastego.", label=1, note="polecenie notatki"),
    dict(ctx=[(45, "asystent", "Przypominam: za piętnaście minut spotkanie z zespołem.")],
         last="Dobra, dzięki, przesuń to przypomnienie o pięć minut.", label=1, note="reakcja na komunikat asystenta"),

    # ---------- z prawdziwych logów (listopad 2026): tu asystent gadał za dużo albo za mało ----------
    dict(ctx=[(8, "człowiek", "Wigner zgaś proszę światło."), (3, "asystent", "Już gaszę światło.")],
         last="Ok, włącz z powrotem.", label=1, note="log: kontynuacja polecenia"),
    dict(ctx=[(9, "człowiek", "Ok, włącz z powrotem."), (4, "asystent", "Już włączam światło.")],
         last="O czym gadałem przez ostatnią godzinę?", label=1, note="log: nowe pytanie w rozmowie"),
    dict(ctx=[(10, "człowiek", "Komputer, zrób pauzę."), (1, "asystent", "Już pauzuję. Gotowe, wstrzymane.")],
         last="Dzięki, otwórz znowu.", label=1, note="log: podziękowanie + polecenie"),
    dict(ctx=[(14, "człowiek", "Powiedz mi jakiś wierszyk o Janie Pawle II."),
              (2, "asystent", "Papież z Wadowic, kremówki lubił, w górach na nartach czas swój gubił.")],
         last="Ok, a jakieś bardziej wulgarne?", label=1, note="log: dopytanie"),
    dict(ctx=[(14, "człowiek", "Ok, a jakieś bardziej wulgarne?"),
              (2, "asystent", "Wulgarnego wierszyka nie napiszę, ale mogę zrobić zabawny, z przymrużeniem oka. Chcesz?")],
         last="Dobra, może być.", label=1, note="log: przyjęcie propozycji asystenta"),
    dict(ctx=[(15, "człowiek", "Dziękuję."), (8, "asystent", "Nie ma sprawy, daj znać, jakby coś było potrzebne.")],
         last="Dupa.", label=0, note="log: rzucone słowo po zamkniętej rozmowie"),
    dict(ctx=[(10, "asystent", "Dzień dobry! Chyba już wieczór, jest po siedemnastej. Czym mogę pomóc?")],
         last="Test, test, test, test.", label=0, note="log: test mikrofonu w oknie rozmowy"),
    dict(ctx=[(12, "człowiek", "Test test, raz, dwa, trzy, czy mnie słychać?"),
              (6, "asystent", "Tak, słyszę cię bardzo dobrze.")],
         last="Dziękuję.", label=0, note="log: podziękowanie zamyka rozmowę"),
    dict(ctx=[], last="Dzień dobry.", label=0, note="log: powitanie w ciszy, bez prośby"),
    dict(ctx=[(40, "człowiek", "Ba ba ba ba ba.")], last="KONIEC!", label=0, note="log: okrzyk bez zadania"),

    # ---------- sytuacja ustawiona przez asystenta: prezentacja ----------
    # `sit` idzie do bramki jako „Bieżąca sytuacja”. Same frazy („dalej”) łapie wcześniej szybka akcja
    # sytuacji (situation.py), więc tu są polecenia spoza listy i gadka do sali, która je przypomina.
    dict(sit=PRES, ctx=PRES_CTX, last="Dobra, przełącz na następny.", label=1, note="prezentacja: slajd spoza fraz"),
    dict(sit=PRES, ctx=PRES_CTX, last="Cofnij o dwa slajdy.", label=1, note="prezentacja: cofnij"),
    dict(sit=PRES, ctx=PRES_CTX, last="Pokaż slajd z wykresem sprzedaży.", label=1, note="prezentacja: skok do slajdu"),
    dict(sit=PRES, ctx=PRES_CTX, last="Na następnym slajdzie zobaczymy wyniki za trzeci kwartał.", label=0,
         note="prezentacja: zapowiedź do sali"),
    dict(sit=PRES, ctx=PRES_CTX, last="Czy ktoś ma pytania do tej części?", label=0, note="prezentacja: do sali"),
    dict(sit=PRES, ctx=PRES_CTX, last="Wróćmy na chwilę do tego, co mówiłem o kosztach.", label=0,
         note="prezentacja: „wróćmy” do sali"),
    dict(sit=PRES, ctx=PRES_CTX, last="Tak, proszę, pan w trzecim rzędzie.", label=0, note="prezentacja: oddanie głosu"),
]
