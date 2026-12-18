<h1 align="center">Windive</h1>

<p align="center"><b>English</b> · <a href="README.de.md">Deutsch</a></p>

<p align="center"><b>Say it. Windive clicks.</b><br>
A voice-and-screen assistant for Windows that operates your apps for you.</p>

<p align="center">
  <a href="https://github.com/keinemhier1-sys/windive/releases/latest/download/Windive-Setup.exe"><img src="https://img.shields.io/badge/Download-Windive%20for%20Windows-0078D4?style=for-the-badge&logo=windows" alt="Download Windive for Windows"></a>
</p>
<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?logo=windows" alt="Windows 10 and 11">
  <a href="https://github.com/keinemhier1-sys/windive/actions/workflows/windive.yml"><img src="https://github.com/keinemhier1-sys/windive/actions/workflows/windive.yml/badge.svg" alt="Build"></a>
  <img src="https://img.shields.io/badge/built%20on-Freefall-black" alt="Built on Freefall">
</p>

---

You say **"Hey Windy, open Outlook and write Anna an email with the subject Groceries"**, and Windive does it: it opens the app, finds the fields, types, and asks before anything is sent, deleted or bought.

Windive is a Windows app built on [Freefall](https://github.com/walidboulanouar/freefall), the open-source voice-and-screen agent. Freefall provides the brain (planning, safety gate, model access). Windive adds what it takes to use it by voice all day on Windows.

## What it does

### Talk instead of click
- **Your own wake word.** Besides "Hey Jarvis", train your own in a minute: say it five times, then one normal sentence. Only numbers are kept; the recordings are deleted. Wake-word detection runs locally.
- **Conversation mode.** After waking, Windive keeps listening, so the next request needs no wake word. "Thanks" ends it.
- **Interrupt and correct.** While it works, say "no, the subject should be Weekend" and it corrects course mid-task. "Stop" halts at once.
- **Ducks other apps** while it listens, so a video in the background does not drown you out.
- **Finds the end of your sentence in noise** by measuring the room's background level instead of waiting for silence.
- **Hold right Ctrl and talk** always works, wake word or not.
- **Reads answers aloud** with the Windows voices (can be turned off).

### Works inside your apps
- **"Act" mode** drives the target app in the background while you keep working.
- **UI Automation first:** subject, recipient and search fields are filled directly instead of clicked blindly. One-line fields are replaced, message bodies appended.
- **Fast:** three short frames right after each action, and clicks on links and tabs skip the long check.
- **Instant shortcuts** ("new tab", "zoom in", "undo", "what time is it", "search for …", "go to …") run without a model call. These are German phrases for now; everything else goes to the model, which understands English too.
- **Dictation with paragraphs:** "new paragraph" and "new line" become line breaks.
- **"Windi", a small companion,** flies to where Windive is clicking so you can see what happens.
- **Memory:** "remember: …" and preferences like "call me Alex" (optional, stored locally).
- **A clean task window:** status, input with mic button, mode switch, and a card with each step, its time, corrections and errors, plus a Stop button.

### Safe by design
- **Send, delete, buy and pay always ask first.** This is enforced in code, not only in the model's instructions.
- Password fields are never read or filled.
- API keys live in the Windows Credential Manager, not in files.
- Press Esc twice to stop everything.

## Install

1. **[Download Windive-Setup.exe](https://github.com/keinemhier1-sys/windive/releases/latest/download/Windive-Setup.exe)** and run it. The installer is not signed yet: Windows SmartScreen will ask, click "More info" → "Run anyway". GitHub Actions builds the installer from this source on every push ([Windive workflow](https://github.com/keinemhier1-sys/windive/actions/workflows/windive.yml)); from the next release on, the download is that build. Or build it yourself (below).
2. On first start the **setup window** opens. Enter an API key, for example from [DeepSeek](https://platform.deepseek.com) (cheap, also does speech recognition) or [OpenRouter](https://openrouter.ai) (many models). You pay your provider; Windive itself is free.
3. Right-click the Windive icon in the tray → **"Auf Startwort hören"** (listen for the wake word) and optionally **"Eigenes Codewort einlernen …"** (train your own).

The brain (Python) ships inside the installer. For the wake word, Windive downloads about 115 MB of detection models once, checked against pinned hashes.

The interface is in German for now. English labels are welcome as a contribution.

## Try these

| You say | Windive |
|---|---|
| "Hey Windy, what time is it?" | tells the time, instantly |
| "Open Opera and go to wikipedia.org" | opens the browser and the page |
| "Scroll down" | scrolls in the app it is working in |
| "Write Anna an email, subject Groceries, text Hi, new paragraph, see you" | fills in Outlook and asks before sending |
| "No, the subject should be Weekend" (while it works) | corrects mid-task |
| "Stop" | halts at once |
| "Remind me in 20 minutes about the laundry" / "Timer 10 minutes" | chimes and says it when due (German phrasing for now) |
| "Pause", "next track", "louder", "mute" | media and volume keys, no model needed |
| "Read that to me" | reads the selected text aloud |
| "Take dictation" … "end dictation" | types what you say into the app in front, with paragraphs |
| "Again" | repeats the last task |
| "What is 15 percent of 80?" | calculates instantly, no model (German phrasing) |
| "What's the weather in Bremen?" | asks wttr.in and reads it out |
| "Put milk and eggs on the shopping list" | keeps lists you can have read out |
| "Volume to 30", "take a screenshot", "lock the screen" | done directly |
| "Click Save", "point to Search" | finds the button through Windows UI Automation and presses it in under 0.1 s, no screenshot, no model |
| "Show numbers" → "click 12" | numbers every control on screen; pick one by number |
| "Any new mail?" | reads out sender and subject of the unread mails |

## AI mode: pick one of four

In the tray menu under "KI-Modus":

| Mode | What it does |
|---|---|
| Fast | Claude Haiku (or the first model a key reaches). Default, cheap |
| Thorough | Claude Sonnet: fewer wrong clicks, costs more |
| Local | a vision model in [Ollama](https://ollama.com) on this PC, e.g. `ollama pull qwen2.5vl:7b`. Screen and planning never leave the PC, no costs |
| Live | an always-on conversation with Gemini Live or OpenAI Realtime that watches the screen and answers while you talk. The talk key or the mic button starts and ends it, so does Esc twice |

## Build from source

```powershell
# Needs Rust (stable) and a Freefall brain Python (installed Freefall, or see clients/windows/packaging/build-msi.ps1)
cd clients
cargo test -p windive -p freefall-client-core -p freefall-windows
cd windive
.\build-installer.ps1   # writes dist\Windive-Setup.exe
```

The Windows app lives in `clients/windive` (UI, voice, wake word) and `clients/windows` (input, screen capture, UI Automation). The brain is in `src/freefall`.

## Status

Windive is young and used daily. Next up: checking, reading and answering mail as ready-made flows, an English interface, and a signed installer. Bugs and ideas are welcome as [issues](https://github.com/keinemhier1-sys/windive/issues).

## Thanks, Freefall

Windive stands on the shoulders of **[Freefall](https://github.com/walidboulanouar/freefall)** by Walid Boulanouar and contributors. The full Freefall history is kept in this repository; the original Freefall README is at [docs/FREEFALL.md](docs/FREEFALL.md). Both are [MIT licensed](LICENSE).
