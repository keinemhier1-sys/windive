"""PowerShell wrappers around a denied command (Windive, 18.12.2026): a
quoted path whose closing quote hid the verb, the & and . operators, strings
glued with + and one-word parentheses. Ordinary text with quotes, dots and
ampersands stays allowed."""

import pytest

from freefall.safety.gate import windows_deny


@pytest.mark.parametrize(
    "text",
    [
        r'& "C:\Windows\System32\reg.exe" delete HKLM\Software\X /f',
        r'"C:\Windows\System32\reg.exe" delete HKLM\X',
        r'& ("re"+"g") delete HKLM\X',
        r'. "C:\Windows\System32\reg.exe" delete HKLM\X',
        r'& "C:\Program Files\x\vssadmin.exe" delete shadows /all',
        r'& "Set-MpPreference" -DisableRealtimeMonitoring 1',
        r"& 'C:\Windows\System32\diskpart.exe'",
    ],
)
def test_wrapped_commands_are_denied(text):
    assert windows_deny(text)


@pytest.mark.parametrize(
    "text",
    [
        "notepad.exe hallo.txt",
        'Ich habe "reg" im Text. Und mehr.',
        'start chrome "https://example.com"',
        "Hallo. Das ist ein Test & mehr.",
        'Die Datei heißt "Bericht (final).docx".',
    ],
)
def test_ordinary_text_stays_allowed(text):
    assert not windows_deny(text)


def test_unwrap_stays_linear_on_long_input():
    import time

    t = time.perf_counter()
    windows_deny('"' + "a\\" * 20000 + '& ("x"+"' * 2000)
    assert time.perf_counter() - t < 1.0
