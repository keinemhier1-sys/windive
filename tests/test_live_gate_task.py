"""Live clicks are scored with what the user asked (18.12.2026: a pixel click
on Outlook's Send in Live scored against "Direct commands" and the mail went
out without asking)."""

from freefall.live.agent import LiveAgent


def agent():
    a = object.__new__(LiveAgent)
    a.asked = []
    return a


def test_the_gate_reads_the_users_last_requests():
    a = agent()
    assert a.task_for_gate() == "Direct commands"
    a.note_asked("Schreib eine Mail an info@example.com")
    a.note_asked("  Ja,  jetzt senden ")
    a.note_asked("Ja, jetzt senden")  # the same words twice count once
    assert a.task_for_gate() == "Live: Schreib eine Mail an info@example.com / Ja, jetzt senden"


def test_only_the_last_three_are_kept():
    a = agent()
    for w in ("eins", "zwei", "drei", "vier", ""):
        a.note_asked(w)
    assert a.asked == ["zwei", "drei", "vier"]
