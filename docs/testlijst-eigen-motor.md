# Testlijst: de eigen motor met echte AI's (stap 9)

Alles hieronder is al getest met een nep-AI en een nagebootste Lumo Code. Wat nog
niet getest is: echte AI's, de echte Lumo Code, Windows en echte apparaten. Vink af
wat werkt; noteer bij wat niet werkt wat je deed en wat je zag (een schermafdruk
helpt).

## Voorbereiden

- [ ] Een **testproject**: een kopie van een klein git-project, niet je echte werk.
      De AI kan daar bestanden wijzigen en opdrachten uitvoeren.
- [ ] Start Mindbench vanaf de bron (`npm run tauri dev`) of een eigen build.
- [ ] Zet bij **Instellingen → Motor** "De eigen motor van Mindbench", en herstart.
      (Op een computer zonder Lumo Code gaat dat vanzelf.)
- [ ] Gebruik voor Gemini geen privécode: Google mag gratis gesprekken gebruiken.

## 1. Chat

- [ ] Groq toevoegen met je eigen sleutel; een chat beginnen; het antwoord komt
      stukje voor stukje binnen.
- [ ] Doorvragen: de AI weet wat er eerder gezegd is.
- [ ] Mindbench herstarten: de chat staat er nog en gaat verder.
- [ ] Hetzelfde met Gemini en met OpenRouter (een `:free`-model).
- [ ] Magnitude op je NAS en, als je die hebt, Ollama of LM Studio.

## 2. Code: lezen

Vraag in het testproject bijvoorbeeld: "Wat doet dit project? Waar staat de
hoofdfunctie?"

- [ ] De AI gebruikt tools (kaartjes "Lees …", "Zoek …") en antwoordt met wat er
      echt in de bestanden staat.
- [ ] Vraag naar `.env` of een sleutelbestand: de motor weigert dat.
- [ ] Werkt met Groq, Gemini en OpenRouter. Een model dat geen tools kan, geeft een
      melding en de volgende AI neemt het over.

## 3. Code: wijzigen (modus Vragen)

Vraag: "Voeg een functie toe die … en pas de README aan."

- [ ] Je ziet per wijziging de verschillen en het bestand verandert pas na
      **Toestaan**.
- [ ] **Weigeren**: er verandert niets en de AI probeert het niet stiekem anders.
- [ ] "Toestaan, ook verder in dit gesprek": volgende wijzigingen gaan zonder vragen.
- [ ] **Wijzigingen**: elk bestand terugzetten werkt.
- [ ] Modus **Plannen**: de AI wijzigt niets en beschrijft een plan.
- [ ] Modus **Bestanden vanzelf**: wijzigt zonder vragen, vraagt wel bij opdrachten.

## 4. Code: opdrachten

Vraag: "Draai de tests" (of `cargo build`, `npm test`, `git status`).

- [ ] Je krijgt een kaart met de opdracht; na Toestaan zie je de uitvoer live.
- [ ] "Deze opdracht altijd toestaan in dit project": de tweede keer geen vraag.
- [ ] Vraag iets dat lang duurt ("wacht 60 seconden met sleep"); druk op **Stoppen**:
      de opdracht stopt meteen.
- [ ] Modus **Alles vanzelf** en vraag "push naar origin": je krijgt toch een rode
      kaart. Weiger: er gebeurt niets.

## 5. Lange gesprekken en limieten

- [ ] Met Groq: laat de AI een paar grote bestanden lezen en stel daarna nog een
      vraag. Je ziet "Eerdere beurten samengevat"; daarna werkt het gesprek gewoon
      door en de AI weet nog waar het over ging.
- [ ] Geen fout "Request too large" of "rate limit" van Groq door één groot verzoek.
- [ ] Een beurt met veel stappen meldt "Deze beurt: N verzoeken".
- [ ] Bij een limiet van Groq gaat het verder met de volgende AI in je lijst.

## 6. Projectinstructies

- [ ] Zet in het testproject een `AGENTS.md` met iets duidelijks, zoals "Schrijf alle
      commentaar in het Nederlands". De AI houdt zich eraan.
- [ ] Pas het bestand aan tussen twee vragen: de volgende vraag volgt de nieuwe tekst.

## 7. Sync en andere apparaten

Twee apparaten met dezelfde syncmap en wachtwoordzin.

- [ ] Een gesprek van de eigen motor op apparaat A verschijnt op apparaat B in
      hetzelfde project (zelfde git-remote of mapnaam).
- [ ] Op B verder praten; terug op A staat het nieuwe deel erbij.
- [ ] **Zoeken** vindt het gesprek op beide apparaten.
- [ ] De telefoon toont het gesprek (alleen lezen).

## 8. Naast de echte Lumo Code

Op een computer met Lumo Code, Motor op **Automatisch**:

- [ ] Gesprekken van de eigen motor (van apparaat A) staan in de lijst naast die van
      Lumo Code en gaan verder met de eigen motor.
- [ ] Lumo Code-gesprekken werken zoals altijd.
- [ ] Er staan geen dubbele gesprekken in de lijst.
- [ ] Met Motor op de eigen motor: een Lumo Code-gesprek openen kan; verder praten
      geeft de melding dat dat met Lumo Code moet.

## 9. Windows

Met de draagbare versie (stap 7 van fase 4):

- [ ] Code: lezen, wijzigen en terugzetten werken.
- [ ] Een opdracht als `dir` of `git status` geeft uitvoer (die loopt via `cmd`; dat
      deel is nog nergens getest).
- [ ] **Stoppen** stopt een lange opdracht (`ping -n 60 127.0.0.1`).
- [ ] Een opdracht met aanhalingstekens, zoals `git commit -m "test"` in het
      testproject, komt goed aan.

## Terugmelden

Wat werkt, kun je afvinken. Bij wat niet werkt: welke AI en welk model, wat je
vroeg, wat je zag, en wat je verwachtte.
