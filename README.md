<h1 align="center">Windive</h1>

<p align="center"><b>English</b> · <a href="README.de.md">Deutsch</a></p>

<p align="center"><b>Say it. Windive clicks.</b><br>
The voice-and-screen assistant for Windows that operates your apps for you.<br>
Open source, bring your own key, fully local if you like.</p>

<p align="center">
  <a href="https://github.com/keinemhier1-sys/windive/releases/latest/download/Windive-Setup.exe"><img src="https://img.shields.io/badge/Download-Windive%20for%20Windows-0078D4?style=for-the-badge&logo=windows" alt="Download Windive for Windows"></a>
</p>
<p align="center">
  <a href="https://github.com/keinemhier1-sys/windive/releases/latest"><img src="https://img.shields.io/github/v/release/keinemhier1-sys/windive?label=version" alt="Latest version"></a>
  <a href="https://github.com/keinemhier1-sys/windive/actions/workflows/windive.yml"><img src="https://github.com/keinemhier1-sys/windive/actions/workflows/windive.yml/badge.svg" alt="Build"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?logo=windows" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/built%20on-Freefall-black" alt="Built on Freefall">
</p>

<p align="center"><img src="assets/windive-panel.jpg" width="460" alt="The Windive window: input with mic button, mode switch and the answer to a weather question"></p>

---

You say **"Hey Windy, open Outlook and write Anna an email with the subject Groceries"**, and Windive does it: it opens the app, finds the fields, types, and asks before anything is sent, deleted or bought.

## At a glance

| | |
|---|---|
| ⚡ **Fast without AI** | Press buttons by name, calculate, weather, lists, media, timers: in milliseconds, no model |
| 🔴 **Live conversation** | An always-on talk with Gemini Live or OpenAI Realtime that watches the screen and acts mid-sentence |
| 🏠 **Fully local** | With Ollama, screen and planning stay on your PC |
| 🎙 **Your own wake word** | Train "Hey Windy" in a minute, detected on your own machine |
| 🗣 **Interrupt and correct** | "No, the subject should be Weekend" corrects the running task |
| 🔒 **Safe in code** | Send, delete, buy and pay always ask first. Esc twice stops everything |

## As fast as possible

Windive always takes the fastest path and asks a model only when it has to:

```mermaid
flowchart TD
    A["You say something"] --> B{"Quick command?<br/>calculate, weather, timer,<br/>volume, lists"}
    B -- yes --> B1["done at once<br/>(milliseconds)"]
    B -- no --> C{"Button by name?<br/>'Click Save'"}
    C -- yes --> C1["pressed through Windows<br/>(~0.1 s, no screenshot)"]
    C -- no --> D["model plans<br/>looking at the screen"]
    D --> E{"Send, delete,<br/>buy, pay?"}
    E -- yes --> F["asks you first"]
    E -- no --> G["acts"]
```

Measured: "click Seven" in the Windows Calculator took **72 ms**; the same through a model takes seconds.

## Four AI modes

In the tray menu under **"KI-Modus"** you choose how Windive thinks:

| Mode | For | What it does |
|---|---|---|
| **Fast** | everyday use | Claude Haiku, or the first model a key reaches. Default, cheap |
| **Thorough** | tricky apps | Claude Sonnet: fewer wrong clicks, costs more |
| **Local** | privacy, no costs | a vision model in [Ollama](https://ollama.com) on this PC, e.g. `ollama pull qwen2.5vl:7b`. The brain gets no key, so it cannot send anything online. Add *Speech recognition on this PC* from the menu and your voice stays on the PC too |
| **Live** | conversation instead of tasks | Gemini Live or OpenAI Realtime watches the screen, answers by voice and acts while you talk. The talk key or the mic button starts and ends it, so does Esc twice. Typing works too |

## Everything it does

<details open>
<summary><b>🎙 Talk instead of click</b></summary>

- **Your own wake word.** Besides "Hey Jarvis", train your own in a minute: say it five times, then one normal sentence. Only numbers are kept; the recordings are deleted. Detection runs on your PC.
- **Conversation mode.** After waking, Windive keeps listening, so the next request needs no wake word. "Thanks" ends it.
- **Interrupt and correct** mid-task; "Stop" halts at once.
- **Ducks other apps** while it listens.
- **Finds the end of your sentence in noise** by measuring the room's background level.
- **Hold right Ctrl and talk** always works.
- **Reads answers aloud** with the Windows voices (can be turned off).
- **Dictation** into the app in front; "new paragraph" and "new line" become line breaks.
</details>

<details open>
<summary><b>⚡ Instant, no model</b></summary>

- **Buttons by name:** "Click Save", "press OK", "point to Search" (only highlights it).
- **Numbers:** "show numbers" labels every control, "click 12" picks one.
- **Calculate:** "what is 15 percent of 80", "square root of 144", "12 times 7".
- **Weather** for any place through wttr.in.
- **Lists:** shopping, to-do and notes lists: add, read out, clear.
- **Reminders and timers** that survive a restart.
- **Media and system:** pause, next track, louder, mute, "volume to 30", screenshot, lock the screen, shut down, restart or sleep (asks first, with a countdown).
- **Read aloud** the selected text.
- **Again** repeats the last task.
- **Convert units:** "5 miles in kilometers", "100 Fahrenheit in Celsius", kg and pounds, liters and gallons, km/h and mph.
- **Dates:** "how many days until Christmas", "what weekday is 24.12.2027", "which calendar week".
- **Windows:** "window left", "window right", "switch to Outlook".
- **Timers at a glance:** "which timers are running", "clear all timers".
- **Clipboard read aloud:** "what did I copy".
- **Browser shortcuts:** new tab, zoom in, undo, search for …, go to …, what time is it.

These quick commands understand German phrasing for now; everything else goes to the model, which understands English too.
</details>

<details open>
<summary><b>🖥 Works inside your apps</b></summary>

- **Four ways to help:** *Probe* (shows only), *Show* (explains with markers), *Act* (in the background, your mouse stays free), *Drive* (real mouse and keyboard).
- **UI Automation first:** subject, recipient and search fields are filled directly instead of clicked blindly.
- **Dictation with formatting and corrections** (German commands): "Neuer Brief an …" or "Schreib mit", then "neuer Absatz", "fett an … fett aus", "mach Rechnung fett", "ersetze Montag durch Dienstag", "streich das", "rückgängig", "korrigiere den Text", "als PDF speichern". Word and Outlook mails are written through their object model, other apps with the keyboard.
- **Classic Outlook directly:** the right account and folder, write, reply, move, delete (into "Deleted Items") and bring back, attach files. The question before sending names account, recipients, subject and attachments.
- **WhatsApp:** finds the chat, checks the name and asks before sending.
- **Mail:** "any new mail?" reads sender and subject, "read the mail", "reply …" writes the answer and stops before Send.
- **"Windi", a small companion,** flies to where Windive is clicking.
- **Memory:** "remember: …" and preferences like "call me Alex" (optional, stored locally).
- **Task window** with status, mic button, mode switch and a card per task with every step and its time.
- **Updates:** checks GitHub at start, installs with one click.
</details>

<details open>
<summary><b>🔒 Safe by design</b></summary>

- **Send, delete, buy and pay always ask first.** Enforced in code, not only in the model's instructions, in every AI mode.
- Password fields are never read or filled.
- API keys live in the Windows Credential Manager, not in files.
- Press Esc twice to stop everything.
- GitHub Actions builds the installer from exactly this source.
</details>

## Install

1. **[Download Windive-Setup.exe](https://github.com/keinemhier1-sys/windive/releases/latest/download/Windive-Setup.exe)** and run it. The installer is not signed yet: Windows SmartScreen will ask, click "More info" → "Run anyway".
2. On first start the **setup window** opens. Enter an API key, for example from [Anthropic](https://console.anthropic.com), [OpenRouter](https://openrouter.ai), [Google Gemini](https://aistudio.google.com) (also for Live) or [DeepSeek](https://platform.deepseek.com) (cheap, also does speech recognition). You pay your provider; Windive itself is free. The *Local* mode needs no key, and neither does speech recognition on this PC.
3. Right-click the Windive icon in the tray → **"Auf Startwort hören"** (listen for the wake word) and optionally **"Eigenes Codewort einlernen …"** (train your own).

The brain (Python) ships inside the installer. For the wake word, Windive downloads about 115 MB of detection models once, checked against pinned hashes. The interface is in German for now.

## Try these

| You say | Windive |
|---|---|
| "Hey Windy, what time is it?" | tells the time, instantly |
| "Open Opera and go to wikipedia.org" | opens the browser and the page |
| "Write Anna an email, subject Groceries, text Hi, new paragraph, see you" | fills in Outlook and asks before sending |
| "No, the subject should be Weekend" (while it works) | corrects mid-task |
| "Click Save", "point to Search" | finds the button through Windows and presses it in under 0.1 s |
| "Show numbers" → "click 12" | numbers every control; pick one by number |
| "What is 15 percent of 80?" | calculates instantly |
| "What's the weather in Bremen?" | asks wttr.in and reads it out |
| "Put milk and eggs on the shopping list" | keeps lists you can have read out |
| "Remind me in 20 minutes about the laundry" | chimes on time, even after a restart |
| "Pause", "next track", "volume to 30" | media and volume, no model |
| "Schreib mit" … "Diktat Ende" | writes what you say, with paragraphs, bold and corrections |
| "Any new mail?" | reads out sender and subject of the unread mails |
| *(Live)* "What do you see on my screen?" | answers by voice while you keep talking |
| "How many days until Christmas?" | "6 days until Christmas 2026 (Thursday)." |
| "5 miles in kilometers" | "5 miles are 8.05 kilometers." |
| "Switch to Outlook", "window left" | brings the app forward, snaps the window |
| "Stop" | halts at once |

## What's new

| Version | Added |
|---|---|
| **0.10.9** | Other apps get their full volume back even if they restarted their sound while Windive was listening (a browser could stay very quiet for good); an app that is already lowered is never lowered again |
| **0.10.8** | A spoken "Ja" or "Ja, senden" counts for every open question, also right after a dictation; without an open question it is never typed into another program; "Sende die Nachricht in WhatsApp an Anna ab" sends the text already there; if something still stands in the field, Windive asks whether to replace it |
| **0.10.7** | "May I use your mouse and keyboard?" can be answered by voice, and Windive keeps a yes instead of asking again at every start of Live (the menu takes it back) |
| **0.10.6** | While dictating into WhatsApp, "Die Nachricht senden", "Sende die Nachricht an Anna ab", "Die Nachricht löschen" and "Neue Nachricht" are orders and no longer end up in the text, also with a pause in between or right behind the text; "Hallo, du!" stays as said in a chat |
| **0.10.5** | "Schreibe eine Nachricht an Anna mit dem Text …" sends only the text itself, without "dem Text" in front; likewise for "mit folgenden Worten", "und schreib ihr" and "folgendes"; no first word is lost after "an Anna:" |
| **0.10.4** | More exact speech recognition on the graphics card (menu, offline, about half a second a sentence); a quick "Ja" or "Nein" counts while the question is still being read; "Schreibe eine Nachricht an Anna, bin gleich da" in one sentence; "Schreibe: …" and "Fragezeichen" understood in dictation |
| **0.10.3** | WhatsApp finds names the way they sound when spoken ("Sonnen Blumen Kind" is "Sonnenblumenkind"); "senden" while dictating names the chat; a new request in the middle of a dictation is carried out, not typed |
| **0.10.2** | Wake word and local speech recognition keep working after every install, even when the bundled Python has changed |
| **0.10.1** | WhatsApp tried out for real: text now lands in the chat every time, and Windive only asks about sending once it is really there; "Lies die letzte WhatsApp von …" reads the right message, with sender and time |
| **0.10.0** | New dictation: flowing, with paragraphs, bold/italic/size, lists and spoken corrections, straight into Word and Outlook; Outlook accounts, folders, delete, move and bring back without clicks; WhatsApp messages; have text rewritten; from Live too. Typing into Windows Notepad no longer loses letters |
| **0.9.21** | spoken yes/no is understood reliably, in Live too; shut down, restart, sleep by voice |
| **0.9.20** | A "Ja" written down as "Yeah" counts; folder windows are closed by name ("Schließe den Papierkorb"); "Leere den Papierkorb" asks first and wants a click |
| **0.9.19** | "Okay, …", "Ja gut, dann …" before a request no longer matter; a quick "Ja" or "Nein" is heard at once, with a headset even into the question; "Stopp" with nothing running is no task |
| **0.9.18** | Invisible helper windows are never taken as the app to work in ("the screen is black"); files to delete are found the way they are spoken ("Hallo Welt.Text", "Hallo Welt-Textdatei") |
| **0.9.17** | Confirmations are spoken ("Soll ich auf „Senden“ klicken?") and answered with "Ja" or "Nein", no wake word needed; buying and paying still want a click. Scrolling works over running videos and ads; "click X" ends once X is clicked; "close the editor" during a task waits for its end; more misheard commands are understood |
| **0.9.16** | Web addresses are recognized however they are said ("… slash … in Chrome", "… öffnen: …") and open in your browser whatever app is in front; the task then goes on there |
| **0.9.15** | The setup no longer fails when a part of Windive is still running: it ends everything from its own folder first and tries again |
| **0.9.14** | Opens folders by name and puts a named file into the recycle bin after asking with its full path; every Delete question says what is selected. Excel columns arrive complete, with German formulas. The Stop button and the input line work while a task runs, and typed words correct it. "Open this address and then …" works. |
| **0.9.13** | Live finds buttons by the names on the screen, also in full-screen Drive mode; it asks with the button's name before sending and sends only once; the question stays above every window; pausing and resuming a video works |
| **0.9.12** | Schnell steps up to Gründlich's model when a task stalls; folders name the mail account they belong to; element numbers copied from an earlier turn are caught; a send the user confirmed is never repeated on a doubtful check |
| **0.9.11** | Mail replies: the body of a reply window is found and named, clicked into where UI Automation refuses focus; a pause after clicks until the screen settles; right click on folders (e.g. empty Junk) |
| **0.9.10** | The safety check now knows which field has focus on Windows, so a space or Enter on a focused Send button asks by name; a named mail is checked before it is deleted |
| **0.9.9** | Fixes a hang where Windive stopped responding after a typed or spoken request; Live writes mail into classic Outlook and asks before sending; the speech service gives up after 40 s; a used-up Gemini quota is said plainly; with headphones you can talk over Live |
| **0.9.8** | After the wake word you can pause to think and talk for up to a minute; "Wie wird das Wetter morgen?" answers with the forecast instead of opening a website |
| **0.9.7** | Wake word and local speech recognition keep working when an update brings a newer Python: their packages are set up again on their own |
| **0.9.6** | Enter in the German Chrome and Edge address bar no longer asks for confirmation |
| **0.9.5** | Live opens websites and searches directly by address ("search YouTube for …"), in the browser in front, with no typing and no confirmation at every step |
| **0.9.4** | Live: your spoken words show up and "Stop" works by voice; in Handeln, Live asks once to use the real mouse, starts apps directly and types instead of clicking digits |
| **0.9.3** | Hardening: 12 Windows fixes from the Freefall community, PowerShell wrappers can no longer sneak past the deny list, keys and buttons are released on quit, logoff and crash |
| **0.9** | Speech recognition on this PC (Parakeet v3, offline, one-time 640 MB download): about 0.2 s per sentence, no key, nothing leaves the PC. Live searches Google itself and always sees the whole screen; "Stop" or "bye" ends it |
| **0.8** | Unit conversion, dates and calendar weeks, snap and switch windows, list and clear timers, clipboard read aloud |
| **0.7** | Pick the AI mode: Fast, Thorough, Local (Ollama), Live (Gemini Live / OpenAI Realtime) |
| **0.6** | Press buttons by name or number without a model, in about 0.1 s |
| **0.5** | Calculate, weather, lists, volume, screenshot, lock; reminders survive restarts |
| **0.4** | Reminders, timers, media keys, dictation, "again", updates from the app |

All versions: [Releases](https://github.com/keinemhier1-sys/windive/releases).

## How it compares

| | Windive | OpenAI Skydive |
|---|---|---|
| Windows | ✅ | announced (macOS only so far) |
| Open source | ✅ MIT | ❌ |
| Bring your own key, any model | ✅ Claude, Gemini, OpenAI, DeepSeek, OpenRouter | OpenAI only |
| Fully local option | ✅ Ollama | ❌ |
| Live conversation with the screen | ✅ Gemini Live / OpenAI Realtime | ✅ |
| Confirmation for send/buy enforced in code | ✅ | – |

## Build from source

```powershell
# Needs Rust (stable) and a Freefall brain Python (installed Freefall, or see clients/windows/packaging/build-msi.ps1)
cd clients
cargo test -p windive -p freefall-client-core -p freefall-windows
cd windive
.\build-installer.ps1   # writes dist\Windive-Setup.exe
```

The Windows app lives in `clients/windive` (UI, voice, wake word, Live) and `clients/windows` (input, screen capture, UI Automation). The brain is in `src/freefall`.

## Next up

- A signed installer
- An English interface

Bugs and ideas are welcome as [issues](https://github.com/keinemhier1-sys/windive/issues).

## Thanks, Freefall

Windive stands on the shoulders of **[Freefall](https://github.com/walidboulanouar/freefall)** by Walid Boulanouar and contributors. Freefall provides the brain: planning, the safety gate, model access and Live mode. The full Freefall history is kept in this repository; the original README is at [docs/FREEFALL.md](docs/FREEFALL.md). Both are [MIT licensed](LICENSE).
