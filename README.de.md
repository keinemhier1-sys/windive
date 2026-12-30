<h1 align="center">Windive</h1>

<p align="center"><a href="README.md">English</a> · <b>Deutsch</b></p>

<p align="center"><b>Sag es. Windive klickt.</b><br>
Der Sprach- und Bildschirm-Assistent für Windows, der deine Programme für dich bedient.<br>
Quelloffen, mit eigenem Schlüssel, auf Wunsch komplett lokal.</p>

<p align="center">
  <a href="https://github.com/keinemhier1-sys/windive/releases/latest/download/Windive-Setup.exe"><img src="https://img.shields.io/badge/Download-Windive%20f%C3%BCr%20Windows-0078D4?style=for-the-badge&logo=windows" alt="Windive für Windows herunterladen"></a>
</p>
<p align="center">
  <a href="https://github.com/keinemhier1-sys/windive/releases/latest"><img src="https://img.shields.io/github/v/release/keinemhier1-sys/windive?label=Version" alt="Neueste Version"></a>
  <a href="https://github.com/keinemhier1-sys/windive/actions/workflows/windive.yml"><img src="https://github.com/keinemhier1-sys/windive/actions/workflows/windive.yml/badge.svg" alt="Bau"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/Lizenz-MIT-blue" alt="Lizenz: MIT"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?logo=windows" alt="Windows 10 und 11">
  <img src="https://img.shields.io/badge/basiert%20auf-Freefall-black" alt="Basiert auf Freefall">
</p>

<p align="center"><img src="assets/windive-panel.jpg" width="460" alt="Das Windive-Fenster: Eingabe mit Mikrofon, Modusschalter und die Antwort auf „Wie ist das Wetter in Hamburg?“"></p>

---

Du sagst **„Hey Windy, öffne Outlook und schreib Anna eine Mail mit Betreff Einkauf“**, und Windive macht es: Es öffnet das Programm, findet die Felder, tippt und fragt nach, bevor etwas gesendet, gelöscht oder gekauft wird.

## Auf einen Blick

| | |
|---|---|
| ⚡ **Schnell ohne KI** | Knöpfe per Name drücken, rechnen, Wetter, Listen, Medien, Timer: in Millisekunden, ohne Modell |
| 🔴 **Live-Gespräch** | Dauergespräch mit Gemini Live oder OpenAI Realtime, das den Bildschirm mitsieht und mitten im Satz handelt |
| 🏠 **Komplett lokal** | Mit Ollama bleiben Bildschirm und Planung auf deinem PC |
| 🎙 **Eigenes Codewort** | „Hey Windy“ in einer Minute eingelernt, erkannt auf dem eigenen Rechner |
| 🗣 **Dazwischenreden** | „Nein, der Betreff soll Wochenende heißen“ korrigiert die laufende Aufgabe |
| 🔒 **Sicher im Code** | Senden, Löschen, Kaufen und Bezahlen fragen immer nach. Esc zweimal stoppt alles |

## So schnell wie möglich

Windive nimmt immer den schnellsten Weg und fragt die KI nur, wenn es nötig ist:

```mermaid
flowchart TD
    A["Du sagst etwas"] --> B{"Kurzbefehl?<br/>rechnen, Wetter, Timer,<br/>Lautstärke, Listen"}
    B -- ja --> B1["sofort erledigt<br/>(Millisekunden)"]
    B -- nein --> C{"Knopf mit Namen?<br/>„Klick auf Speichern“"}
    C -- ja --> C1["über Windows gedrückt<br/>(~0,1 s, kein Bildschirmfoto)"]
    C -- nein --> D["KI plant mit Blick<br/>auf den Bildschirm"]
    D --> E{"Senden, Löschen,<br/>Kaufen, Bezahlen?"}
    E -- ja --> F["fragt dich zuerst"]
    E -- nein --> G["handelt"]
```

Gemessen: „Klick auf Sieben“ im Windows-Rechner dauerte **72 ms**, der Weg über ein Modell mehrere Sekunden.

## Die vier KI-Modi

Im Menü am Symbol unter **„KI-Modus“** wählst du, wie Windive denkt:

| Modus | Wofür | Was er tut |
|---|---|---|
| **Schnell** | Alltag | Claude Haiku oder das erste Modell, für das ein Schlüssel da ist. Standard, günstig |
| **Gründlich** | knifflige Programme | Claude Sonnet: weniger Fehlklicks, teurer |
| **Lokal** | Privatsphäre, keine Kosten | ein Bildmodell in [Ollama](https://ollama.com) auf diesem PC, z. B. `ollama pull qwen2.5vl:7b`. Das Gehirn bekommt keinen Schlüssel und kann deshalb nichts ins Netz schicken. Dazu im Menü *Spracherkennung auf diesem PC* einschalten, dann bleibt auch die Stimme auf dem PC |
| **Live** | Gespräch statt Auftrag | Gemini Live oder OpenAI Realtime sieht den Bildschirm, antwortet mit Stimme und handelt, während du sprichst. Sprechtaste oder Mikrofonknopf startet und beendet es, Esc zweimal auch. Tippen geht ebenfalls |

## Alle Funktionen

<details open>
<summary><b>🎙 Sprechen statt klicken</b></summary>

- **Eigenes Codewort.** Neben „Hey Jarvis“ lernst du in einer Minute dein eigenes Wort ein: fünfmal sagen, einmal einen normalen Satz. Es bleiben nur Zahlen gespeichert, die Aufnahmen werden gelöscht. Die Erkennung läuft auf deinem PC.
- **Gesprächsmodus.** Nach dem Wecken hört Windive weiter zu, der nächste Auftrag braucht kein Codewort. „Danke“ beendet das Gespräch.
- **Dazwischenreden.** Mitten in der Aufgabe korrigieren; „Stopp“ hält sofort an.
- **Andere Programme werden leiser**, solange Windive zuhört.
- **Erkennt das Satzende auch bei Geräuschen**, weil es das Grundgeräusch im Raum misst.
- **Rechte Strg-Taste halten und sprechen** geht immer.
- **Liest Antworten vor** mit den Windows-Stimmen (abschaltbar).
- **Diktieren** ins Programm vorne, „neuer Absatz“ und „neue Zeile“ werden zu Umbrüchen.
</details>

<details open>
<summary><b>⚡ Sofort, ohne KI</b></summary>

- **Knöpfe per Name:** „Klick auf Speichern“, „Drück OK“, „Zeig auf Suchen“ (rahmt nur ein).
- **Nummern:** „Nummern zeigen“ nummeriert alle Bedienelemente, „Klick 12“ wählt eins.
- **Rechnen:** „Was ist 15 Prozent von 80?“, „Wurzel aus 144“, „12 mal 7“.
- **Wetter:** „Wie ist das Wetter in Hamburg?“ über wttr.in.
- **Listen:** Einkaufsliste, Aufgabenliste, Merkliste: hinzufügen, vorlesen, leeren.
- **Erinnerungen und Timer:** „Erinnere mich in 20 Minuten an die Wäsche“, „Erinnere mich um 9:30 an die Tabletten“. Sie überstehen einen Neustart.
- **Medien und System:** Pause, nächster Titel, lauter, stumm, „Lautstärke auf 30“, Bildschirmfoto, Bildschirm sperren, PC herunterfahren, neu starten oder schlafen legen (mit Rückfrage und Countdown).
- **Vorlesen:** „Lies das vor“ liest den markierten Text.
- **Nochmal:** wiederholt den letzten Auftrag.
- **Umrechnen:** „5 Meilen in Kilometer“, „100 Fahrenheit in Celsius“, Kilo und Pfund, Liter und Gallonen, km/h und mph.
- **Datum:** „Wie viele Tage bis Weihnachten?“, „Welcher Wochentag ist der 24.12.2027?“, „Welche KW haben wir?“.
- **Fenster:** „Fenster links“, „Fenster rechts“, „Wechsle zu Outlook“.
- **Timer im Blick:** „Welche Timer laufen?“, „Alle Timer löschen“.
- **Zwischenablage vorlesen:** „Was habe ich kopiert?“.
- **Browser-Kurzbefehle:** „neuer Tab“, „größer“, „rückgängig“, „suche nach …“, „gehe zu …“, „wie spät ist es“.
</details>

<details open>
<summary><b>🖥 Arbeitet in deinen Programmen</b></summary>

- **Vier Arten zu helfen:** *Probe* (zeigt nur), *Zeigen* (erklärt mit Markierungen), *Handeln* (im Hintergrund, deine Maus bleibt frei), *Steuern* (echte Maus und Tastatur).
- **Felder direkt ansprechen** über die Windows-Bedienungshilfen: Betreff, Empfänger und Suchfelder werden gezielt gefüllt statt blind angeklickt.
- **Diktieren mit Format und Korrektur:** „Neuer Brief an die Stadtwerke“ oder „Schreib mit“. Beim Sprechen gehen „neuer Absatz“, „Leerzeile“, „fett an … fett aus“, „mach Rechnung fett“, „zentriert“, „Schriftgröße 14“, „Aufzählung“, „ersetze Montag durch Dienstag“, „streich das“, „letzten Satz löschen“, „rückgängig“, „korrigiere den Text“, „formuliere den letzten Absatz höflicher“, „speichern“, „als PDF speichern“. Word und Outlook-Mails schreibt Windive direkt, andere Programme über die Tastatur. „Wörtlich …“ schreibt einen Befehl als Text, „Diktat Ende“ hört auf.
- **Outlook (klassisch) direkt:** „Schreib eine Mail an Anna vom Konto Firma“, „Öffne den Posteingang von Firma“, „Verschiebe die Mail in den Ordner Rechnungen“, „Lösch die Mail von Post“ (kommt in „Gelöschte Elemente“), „Hol die Mail zurück“, „Antworte, dass es passt“, „Häng die Datei Rechnung an“. Vor dem Senden nennt die Rückfrage Konto, Empfänger, Betreff und Anhang.
- **WhatsApp:** „Schreib Anna auf WhatsApp: Ich komme später“ sucht den Chat, prüft den Namen und fragt vor dem Senden.
- **Mail:** „Neue Mails?“ liest Absender und Betreff vor, „Lies die Mail vor“, „Antworte …“ schreibt die Antwort und hält vor dem Senden an.
- **Begleiter „Windi“** fliegt dorthin, wo Windive gerade klickt.
- **Gedächtnis:** „Merk dir: …“ und Vorlieben wie „nenn mich Alex“ (abschaltbar, lokal gespeichert).
- **Aufgabenfenster** mit Status, Mikrofonknopf, Modusschalter und einer Karte je Auftrag mit allen Schritten und Zeiten.
- **Updates:** prüft beim Start auf GitHub, Installation mit einem Klick.
</details>

<details open>
<summary><b>🔒 Sicher</b></summary>

- **Senden, Löschen, Kaufen, Bezahlen fragt immer nach.** Im Code festgelegt, nicht nur in der Anleitung für das Modell, und das in jedem KI-Modus.
- Passwortfelder werden nie gelesen oder befüllt.
- Deine Schlüssel liegen im Windows-Tresor, nicht in Dateien.
- Esc zweimal schnell stoppt alles.
- Das Setup wird von GitHub Actions aus genau diesem Quellcode gebaut.
</details>

## Installation

1. **[Windive-Setup.exe herunterladen](https://github.com/keinemhier1-sys/windive/releases/latest/download/Windive-Setup.exe)** und starten. Das Setup ist noch nicht signiert: Windows SmartScreen fragt nach, dann auf „Weitere Informationen“ → „Trotzdem ausführen“ klicken.
2. Beim ersten Start öffnet sich die **Einrichtung**. Dort trägst du einen API-Schlüssel ein, z. B. von [Anthropic](https://console.anthropic.com), [OpenRouter](https://openrouter.ai), [Google Gemini](https://aistudio.google.com) (auch für Live) oder [DeepSeek](https://platform.deepseek.com) (günstig, auch für die Spracherkennung). Die Kosten richten sich nach deinem Anbieter; Windive selbst ist kostenlos. Für den Modus *Lokal* und die Spracherkennung auf diesem PC brauchst du keinen.
3. Rechtsklick auf das Windive-Symbol unten rechts → **„Auf Startwort hören“** und optional **„Eigenes Codewort einlernen …“**.

Das Gehirn (Python) ist im Setup enthalten. Für das Startwort lädt Windive einmalig etwa 115 MB Erkennungsmodelle mit geprüften Prüfsummen.

## Beispiele zum Ausprobieren

| Du sagst | Windive |
|---|---|
| „Hey Windy, wie spät ist es?“ | sagt die Uhrzeit, sofort |
| „Öffne Opera und geh auf wikipedia.org“ | öffnet den Browser und die Seite |
| „Schreib Anna eine Mail, Betreff Einkauf, Text Hallo, neuer Absatz, bis später“ | füllt Outlook aus und fragt vor dem Senden |
| „Nein, der Betreff soll Wochenende heißen“ (während es arbeitet) | korrigiert mitten in der Aufgabe |
| „Klick auf Speichern“, „Zeig auf Suchen“ | findet den Knopf über Windows und drückt ihn in unter 0,1 s |
| „Nummern zeigen“ → „Klick 12“ | nummeriert alle Bedienelemente, Auswahl per Zahl |
| „Was ist 15 Prozent von 80?“ | rechnet sofort |
| „Wie ist das Wetter in Bremen?“ | fragt wttr.in und liest es vor |
| „Setz Milch und Eier auf die Einkaufsliste“ | führt Listen, die du dir vorlesen lassen kannst |
| „Erinnere mich in 20 Minuten an die Wäsche“ | meldet sich pünktlich, auch nach einem Neustart |
| „Pause“, „nächster Titel“, „Lautstärke auf 30“ | Medien und Lautstärke, ohne KI |
| „Schreib mit“ … „Diktat Ende“ | schreibt mit, was du sagst, mit Absätzen, Fettschrift und Korrekturen |
| „Schreib einen Brief an die Bank, dass ich das Konto kündige“ | setzt den Brief in Word auf, du änderst ihn per Sprache |
| „Neue Mails?“ | liest Absender und Betreff der ungelesenen vor |
| *(Live)* „Was siehst du auf meinem Bildschirm?“ | antwortet mit Stimme, während du weitersprichst |
| „Wie viele Tage bis Weihnachten?“ | „Noch 6 Tage bis Weihnachten 2026 (Donnerstag).“ |
| „Wie viel sind 5 Meilen in Kilometer?“ | „5 Meilen sind 8,05 Kilometer.“ |
| „Wechsle zu Outlook“, „Fenster links“ | holt das Programm nach vorne, dockt das Fenster an |
| „Stopp“ | hält sofort an |

## Neu

| Version | Was dazukam |
|---|---|
| **0.10.9** | Andere Programme bekommen ihre Lautstärke auch dann zurück, wenn sie ihren Ton neu gestartet haben, während Windive zuhörte (ein Browser konnte dauerhaft sehr leise bleiben); ein schon leiser gestelltes Programm wird nie noch einmal abgesenkt |
| **0.10.8** | Ein gesprochenes „Ja“ oder „Ja, senden“ zählt bei jeder offenen Rückfrage, auch direkt nach einem Diktat; ohne offene Frage wird es nie mehr in ein anderes Programm getippt; „Sende die Nachricht in WhatsApp an Anna ab“ sendet den Text, der schon dasteht; steht noch etwas im Feld, fragt Windive, ob es das ersetzen soll |
| **0.10.7** | „Darf ich deine Maus und Tastatur benutzen?“ lässt sich mit „Ja“ oder „Nein“ per Stimme beantworten, und ein Ja merkt sich Windive, statt bei jedem Live-Start neu zu fragen (im Menü zurückzunehmen) |
| **0.10.6** | Beim Diktieren in WhatsApp gelten „Die Nachricht senden“, „Sende die Nachricht an Anna ab“, „Die Nachricht löschen“ und „Neue Nachricht“ als Befehl und landen nicht mehr im Text, auch mit Sprechpause oder direkt hinter dem Text; „Hallo, du!“ bleibt im Chat, wie du es sagst |
| **0.10.5** | „Schreibe eine Nachricht an Anna mit dem Text …“ sendet nur noch den Text selbst, ohne „dem Text“ davor; ebenso bei „mit folgenden Worten“, „und schreib ihr“ und „folgendes“; nach „an Anna:“ geht kein erstes Wort mehr verloren |
| **0.10.4** | Genauere Spracherkennung auf der Grafikkarte (Menü, offline, etwa eine halbe Sekunde je Satz); ein schnelles „Ja“ oder „Nein“ zählt schon, während die Frage vorgelesen wird; „Schreibe eine Nachricht an Anna, bin gleich da“ in einem Satz; „Schreibe: …“ und „Fragezeichen“ im Diktat richtig verstanden |
| **0.10.3** | WhatsApp findet Namen auch so, wie sie gesprochen klingen („Sonnen Blumen Kind“ ist „Sonnenblumenkind“); „senden“ beim Diktieren nennt den Chat; ein neuer Auftrag mitten im Diktat wird ausgeführt statt mitgeschrieben |
| **0.10.2** | Startwort und Spracherkennung laufen nach jeder Installation wieder, auch wenn sich das mitgelieferte Python geändert hat |
| **0.10.1** | WhatsApp im echten Einsatz geprüft: Der Text landet zuverlässig im Chat, und gefragt wird erst, wenn er wirklich dort steht; „Lies die letzte WhatsApp von …“ liest die richtige Nachricht mit Absender und Uhrzeit vor |
| **0.10.0** | Diktat neu: fließend, mit Absätzen, Fett/Kursiv/Größe, Aufzählung und Korrektur per Sprache, direkt in Word und Outlook; Outlook-Konten, Ordner, Löschen, Verschieben und Zurückholen ohne Klicks; WhatsApp-Nachrichten; Text überarbeiten lassen; auch aus Live heraus. Tippen im Windows-Editor verliert keine Buchstaben mehr |
| **0.9.21** | gesprochenes Ja/Nein wird zuverlässig verstanden, auch in Live; PC herunterfahren, neu starten, schlafen legen per Sprache |
| **0.9.20** | Ein als „Yeah“ verstandenes „Ja“ zählt; Ordnerfenster lassen sich beim Namen schließen („Schließe den Papierkorb“); „Leere den Papierkorb“ fragt vorher und braucht einen Klick |
| **0.9.19** | „Okay, …“ oder „Ja gut, dann …“ vor einem Auftrag stört nicht mehr; ein schnelles „Ja“ oder „Nein“ wird sofort gehört, mit Headset sogar in die Frage hinein; „Stopp“ ohne laufenden Auftrag ist kein Auftrag |
| **0.9.18** | Unsichtbare Hilfsfenster werden nie mehr zum Zielprogramm („der Bildschirm ist schwarz“); Dateien zum Löschen werden so gefunden, wie man sie spricht („Hallo Welt.Text“, „Hallo Welt-Textdatei“) |
| **0.9.17** | Rückfragen werden gesprochen („Soll ich auf ‚Senden‘ klicken?“) und mit „Ja“ oder „Nein“ beantwortet, ohne Startwort; Kaufen und Bezahlen braucht weiter einen Klick. Scrollen klappt auch über laufenden Videos und Werbung; „Klicke auf X“ ist nach dem Klick fertig; „Schließe den Editor“ mitten im Auftrag wartet auf dessen Ende; mehr Hörfehler werden verstanden |
| **0.9.16** | Webadressen werden in jeder Sprechweise erkannt („… slash … in Chrome“, „… öffnen: …“) und gehen im Browser auf, egal welches Programm vorn ist; dort geht der Auftrag dann weiter |
| **0.9.15** | Das Setup bricht nicht mehr ab, wenn noch ein Teil von Windive läuft: Es beendet vorher alles aus dem eigenen Ordner und versucht es noch einmal |
| **0.9.14** | Öffnet Ordner beim Namen und legt eine genannte Datei nach Rückfrage mit vollem Pfad in den Papierkorb; jede Entf-Frage sagt, was markiert ist. Excel-Spalten kommen vollständig an, mit deutschen Formeln. Stopp-Knopf und Eingabefeld gehen auch während eines Auftrags, Getipptes korrigiert ihn. „Öffne diese Adresse und …“ klappt. |
| **0.9.13** | Live findet Knöpfe unter dem Namen, der auf dem Bildschirm steht, auch im Steuern-Modus; vor dem Senden fragt es mit dem Namen des Knopfes und sendet nur einmal; die Rückfrage bleibt über allen Fenstern; Video anhalten und fortsetzen klappt |
| **0.9.12** | Schnell holt sich das Gründlich-Modell dazu, wenn ein Auftrag hängt; Ordner nennen ihr Mailkonto; aus einem früheren Schritt kopierte Elementnummern werden abgefangen; ein bestätigtes Senden wird nie wegen einer zweifelnden Prüfung wiederholt |
| **0.9.11** | Mail-Antworten: Windive findet den Mailtext im Antwortfenster und klickt hinein, wo Windows das Fokussieren verweigert; nach Klicks wartet es, bis der Bildschirm ruhig ist; Rechtsklick auf Ordner (z. B. Junk leeren) |
| **0.9.10** | Die Sicherheitsprüfung kennt unter Windows jetzt das aktive Feld: Steht der Fokus auf Senden, nennt die Rückfrage den Knopf; vor dem Löschen prüft Windive den Namen der Mail |
| **0.9.9** | Behebt einen Hänger, bei dem Windive nach einer Anfrage nicht mehr reagierte; Live schreibt Mails ins klassische Outlook und fragt vor dem Senden; die Spracherkennung gibt nach 40 s auf; ein aufgebrauchtes Gemini-Kontingent wird klar gesagt; mit Kopfhörern kannst du Live ins Wort fallen |
| **0.9.8** | Nach dem Startwort darfst du nachdenken und bis zu einer Minute reden; „Wie wird das Wetter morgen?“ antwortet mit der Vorhersage statt eine Webseite zu öffnen |
| **0.9.7** | Startwort und lokale Spracherkennung laufen weiter, wenn ein Update ein neueres Python mitbringt: ihre Pakete richten sich selbst neu ein |
| **0.9.6** | Enter in der deutschen Adressleiste von Chrome und Edge fragt nicht mehr nach |
| **0.9.5** | Live öffnet Webseiten und Suchen direkt per Adresse („suche auf YouTube nach …“), im Browser, der vorn ist, ohne Tippen und ohne Rückfrage bei jedem Schritt |
| **0.9.4** | Live: deine gesprochenen Worte erscheinen und „Stopp“ wirkt per Stimme; in Handeln fragt Live einmal nach echter Maus, startet Programme direkt und tippt statt Ziffern zu klicken |
| **0.9.3** | Härtung: 12 Windows-Korrekturen aus der Freefall-Community, PowerShell-Verpackungen schleichen nicht mehr an der Sperrliste vorbei, Tasten und Maustasten werden bei Beenden, Abmelden und Absturz losgelassen |
| **0.9** | Spracherkennung auf diesem PC (Parakeet v3, offline, einmalig 640 MB): etwa 0,2 s pro Satz, ohne Schlüssel, nichts verlässt den PC. Live sucht selbst bei Google und sieht immer den ganzen Bildschirm; „Stopp“ oder „Tschüss“ beendet es |
| **0.8** | Umrechnen, Datum und Kalenderwoche, Fenster andocken und wechseln, Timer anzeigen und löschen, Zwischenablage vorlesen |
| **0.7** | KI-Modus zur Wahl: Schnell, Gründlich, Lokal (Ollama), Live (Gemini Live / OpenAI Realtime) |
| **0.6** | Knöpfe per Name und Nummer drücken, ohne KI in rund 0,1 s |
| **0.5** | Rechnen, Wetter, Listen, Lautstärke, Bildschirmfoto, Sperren; Erinnerungen überstehen Neustarts |
| **0.4** | Erinnerungen, Timer, Medientasten, Diktat, „Nochmal“, Updates aus der App |

Alle Versionen: [Releases](https://github.com/keinemhier1-sys/windive/releases).

## Windive im Vergleich

| | Windive | OpenAI Skydive |
|---|---|---|
| Windows | ✅ | angekündigt (bisher nur macOS) |
| Quelloffen | ✅ MIT | ❌ |
| Eigener Schlüssel, freie Modellwahl | ✅ Claude, Gemini, OpenAI, DeepSeek, OpenRouter | nur OpenAI |
| Komplett lokal möglich | ✅ Ollama | ❌ |
| Live-Gespräch mit Bildschirm | ✅ Gemini Live / OpenAI Realtime | ✅ |
| Bestätigung bei Senden/Kaufen im Code | ✅ | – |

## Aus dem Quellcode bauen

```powershell
# Rust (stable) und eine installierte Freefall-Python-Umgebung vorausgesetzt
cd clients
cargo test -p windive -p freefall-client-core -p freefall-windows
cd windive
.\build-installer.ps1   # erzeugt dist\Windive-Setup.exe
```

Der Windows-Teil liegt in `clients/windive` (Oberfläche, Sprache, Codewort, Live) und `clients/windows` (Eingabe, Bildschirm, UI Automation). Das Gehirn liegt in `src/freefall`.

## Als Nächstes

- Signiertes Setup
- Englische Oberfläche

Fehler und Ideen gerne als [Issue](https://github.com/keinemhier1-sys/windive/issues).

## Danke, Freefall

Windive steht auf den Schultern von **[Freefall](https://github.com/walidboulanouar/freefall)** von Walid Boulanouar und Mitwirkenden. Freefall liefert das Gehirn: Planung, Sicherheitsprüfung, Modellanbindung und den Live-Modus. Die gesamte Freefall-Geschichte ist in diesem Repository erhalten, das ursprüngliche README liegt unter [docs/FREEFALL.md](docs/FREEFALL.md). Beide stehen unter der [MIT-Lizenz](LICENSE).
