<h1 align="center">Windive</h1>

<p align="center"><a href="README.md">English</a> · <b>Deutsch</b></p>

<p align="center"><b>Sag es. Windive klickt.</b><br>
Ein Sprach- und Bildschirm-Assistent für Windows, der deine Programme für dich bedient.</p>

<p align="center">
  <a href="https://github.com/keinemhier1-sys/windive/releases/latest/download/Windive-Setup.exe"><img src="https://img.shields.io/badge/Download-Windive%20f%C3%BCr%20Windows-0078D4?style=for-the-badge&logo=windows" alt="Windive für Windows herunterladen"></a>
</p>
<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/Lizenz-MIT-blue" alt="Lizenz: MIT"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?logo=windows" alt="Windows 10 und 11">
  <img src="https://img.shields.io/badge/basiert%20auf-Freefall-black" alt="Basiert auf Freefall">
</p>

---

Du sagst **„Hey Windy, öffne Outlook und schreib Anna eine Mail mit Betreff Einkauf“**, und Windive macht es: Es öffnet das Programm, findet die Felder, tippt und fragt nach, bevor etwas gesendet, gelöscht oder gekauft wird.

Windive ist eine Windows-App auf Basis von [Freefall](https://github.com/walidboulanouar/freefall), dem quelloffenen Sprach- und Bildschirm-Agenten. Freefall liefert das „Gehirn“ (Planung, Sicherheitsprüfung, Modellanbindung). Windive baut darauf eine Oberfläche, die man unter Windows den ganzen Tag per Stimme benutzen kann.

## Was Windive kann

### Sprechen statt klicken
- **Eigenes Codewort.** Neben „Hey Jarvis“ lernst du in einer Minute dein eigenes Wort ein, z. B. „Hey Windy“: fünfmal sagen, einmal einen normalen Satz, fertig. Es bleiben nur Zahlen gespeichert, die Aufnahmen werden gelöscht.
- **Gesprächsmodus.** Nach dem Wecken hört Windive weiter zu. Du gibst einfach den nächsten Auftrag, ohne erneutes Codewort. „Danke“ beendet das Gespräch.
- **Dazwischenreden.** Während Windive arbeitet, sagst du „nein, der Betreff soll Einkauf heißen“, und es korrigiert mitten in der Aufgabe. „Stopp“ hält sofort an.
- **Andere Programme werden leiser**, solange Windive zuhört. Ein YouTube-Video im Hintergrund stört so nicht mehr.
- **Erkennt das Satzende auch bei Geräuschen.** Es misst das Grundgeräusch im Raum, statt auf völlige Stille zu warten.
- **Rechte Strg-Taste halten und sprechen** geht immer, ganz ohne Codewort.
- **Liest Antworten vor** (Windows-Stimmen, auf Wunsch abschaltbar).

### Arbeitet in deinen Programmen
- **Modus „Handeln“:** Windive bedient das Zielprogramm im Hintergrund. Du kannst daneben weiterarbeiten.
- **Felder direkt ansprechen** über die Windows-Bedienungshilfen (UI Automation): Betreff, Empfänger und Suchfelder werden gezielt gefüllt, statt blind zu klicken. Einzeilige Felder werden ersetzt, Mailtexte ergänzt.
- **Schnell:** Nach jeder Aktion kommen sofort drei kurze Bilder, und Klicks auf Links und Tabs brauchen keine lange Prüfung.
- **Kurzbefehle auf Deutsch:** „neuer Tab“, „größer“, „rückgängig“, „wie spät ist es“, „suche nach …“, „gehe zu …“ laufen sofort, ohne KI-Aufruf.
- **Diktieren mit Absätzen:** „neuer Absatz“ und „neue Zeile“ werden zu Umbrüchen.
- **Begleiter „Windi“** fliegt dorthin, wo Windive gerade klickt, damit du siehst, was passiert.
- **Gedächtnis:** „Merk dir: …“ und Vorlieben wie „nenn mich Alex“ (abschaltbar, lokal gespeichert).

### Sicher
- **Senden, Löschen, Kaufen, Bezahlen fragt immer nach.** Das ist im Code festgelegt, nicht nur in der Anleitung für das Modell.
- Passwortfelder werden nie gelesen oder befüllt.
- Deine Schlüssel liegen im Windows-Tresor, nicht in Dateien.
- Esc zweimal schnell stoppt alles.

## Installation

1. **[Windive-Setup.exe herunterladen](https://github.com/keinemhier1-sys/windive/releases/latest/download/Windive-Setup.exe)** und starten. Das Setup ist noch nicht signiert: Windows SmartScreen fragt nach, dann auf „Weitere Informationen“ → „Trotzdem ausführen“ klicken. GitHub Actions baut das Setup bei jeder Änderung aus diesem Quellcode ([Windive-Workflow](https://github.com/keinemhier1-sys/windive/actions/workflows/windive.yml)); ab dem nächsten Release ist der Download genau dieser Bau.
2. Beim ersten Start öffnet sich die **Einrichtung**. Dort trägst du einen API-Schlüssel ein, z. B. von [DeepSeek](https://platform.deepseek.com) (günstig, auch für die Spracherkennung) oder [OpenRouter](https://openrouter.ai) (viele Modelle). Die Kosten richten sich nach deinem Anbieter; Windive selbst ist kostenlos.
3. Rechtsklick auf das Windive-Symbol unten rechts → **„Auf Startwort hören“** und optional **„Eigenes Codewort einlernen …“**.

Das Gehirn (Python) ist im Setup enthalten, du musst nichts weiter installieren. Für das Startwort lädt Windive einmalig etwa 115 MB Erkennungsmodelle (mit geprüften Prüfsummen).

## Beispiele zum Ausprobieren

| Du sagst | Windive |
|---|---|
| „Hey Windy, wie spät ist es?“ | sagt die Uhrzeit, sofort |
| „Öffne Opera und gehe zu wikipedia.de“ | öffnet den Browser und die Seite |
| „Suche nach Bremen“ (ohne Codewort, im Gespräch) | sucht auf der offenen Seite |
| „Scrolle runter“ | scrollt im Programm, in dem es gerade arbeitet |
| „Schreib Anna eine Mail mit Betreff Einkauf und Text Hallo, neuer Absatz, bis später“ | füllt Outlook aus und fragt vor dem Senden |
| „Nein, der Betreff soll Wochenende heißen“ (während es arbeitet) | korrigiert mitten in der Aufgabe |
| „Stopp“ | hält sofort an |
| „Erinnere mich in 20 Minuten an die Wäsche“ / „Timer 10 Minuten“ | meldet sich pünktlich mit Ton und Stimme |
| „Pause“, „nächster Titel“, „lauter“, „Ton aus“ | Medien- und Lautstärketasten, ganz ohne KI |
| „Lies mir das vor“ | liest den markierten Text vor |
| „Schreib mit“ … „Diktat Ende“ | tippt alles Gesagte ins Programm vorne, mit Absätzen |
| „Nochmal“ | wiederholt den letzten Auftrag |
| „Was ist 15 Prozent von 80?“ | rechnet sofort, ohne KI |
| „Wie ist das Wetter in Bremen?“ | fragt wttr.in und liest es vor |
| „Setz Milch und Eier auf die Einkaufsliste“ / „Was steht auf der Einkaufsliste?“ | führt Listen, liest sie vor |
| „Lautstärke auf 30“, „Mach einen Screenshot“, „Sperre den Bildschirm“ | direkt erledigt |
| „Klick auf Speichern“, „Zeig auf Suchen“ | findet den Knopf über Windows selbst und drückt ihn in unter 0,1 s, ohne Screenshot und ohne KI |
| „Nummern zeigen“ → „Klick 12“ | nummeriert alle Bedienelemente, Auswahl per Zahl |
| „Neue Mails?“ | liest Absender und Betreff der ungelesenen vor |
| „Danke“ | beendet das Gespräch |

## KI-Modus: vier zur Wahl

Im Menü am Symbol unter „KI-Modus“:

| Modus | Was er tut |
|---|---|
| Schnell | Claude Haiku (oder das erste Modell, für das ein Schlüssel da ist). Standard, günstig |
| Gründlich | Claude Sonnet: weniger Fehlklicks, teurer |
| Lokal | ein Bildmodell in [Ollama](https://ollama.com) auf diesem PC, z. B. `ollama pull qwen2.5vl:7b`. Bildschirm und Planung verlassen den PC nicht, keine Kosten |
| Live | ein Dauergespräch mit Gemini Live oder OpenAI Realtime, das den Bildschirm mitsieht und antwortet, während du sprichst. Sprechtaste oder Mikrofonknopf startet und beendet es, Esc zweimal auch |

## Aus dem Quellcode bauen

```powershell
# Rust (stable) und eine installierte Freefall-Python-Umgebung vorausgesetzt
cd clients
cargo test -p windive -p freefall-client-core -p freefall-windows
cd windive
.\build-installer.ps1   # erzeugt dist\Windive-Setup.exe
```

Der Windows-Teil liegt in `clients/windive` (Oberfläche, Sprache, Codewort) und `clients/windows` (Eingabe, Bildschirm, UI Automation). Das Gehirn liegt in `src/freefall`.

## Stand und nächste Schritte

Windive ist jung und wird täglich benutzt und verbessert. Seit 0.2.0 hat es ein eigenes, dunkles Aufgabenfenster. Als Nächstes geplant:
- Mails prüfen, vorlesen und beantworten als fertige Abläufe
- Signiertes Setup

Fehler und Ideen gerne als [Issue](https://github.com/keinemhier1-sys/windive/issues).

## Danke, Freefall

Windive steht auf den Schultern von **[Freefall](https://github.com/walidboulanouar/freefall)** von Walid Boulanouar und Mitwirkenden. Die gesamte Freefall-Geschichte ist in diesem Repository erhalten. Das ursprüngliche Freefall-README findest du unter [docs/FREEFALL.md](docs/FREEFALL.md). Beide stehen unter der [MIT-Lizenz](LICENSE).

