"""A run that only answers (say, then done) is done even when the verifier
sees nothing on screen (Windive, 18.12.2026: "Erzähl mir was über Bremen"
repeated done twelve times in 35 s). A run that acted, or a done with no
answer at all, is still verified."""

import asyncio

from freefall.decide.fake import FakeDecider

from test_brain import make

LOW = FakeDecider({"risk": 0, "step_done": 0.03})


def test_an_answer_alone_is_done_at_once():
    brain, provider, _, _ = make(['say "Bremen ist eine Hansestadt."\ndone "Bremen ist eine Hansestadt."\n'], decider=LOW)
    brain.cfg.dry_run = False
    result = asyncio.run(brain.run("Erzähl mir was über Bremen"))
    assert result.status == "done" and result.turns == 1
    assert len(provider.calls) == 1


def test_a_done_without_an_answer_is_still_checked():
    brain, provider, _, _ = make(['done "searched"\n'], decider=LOW)
    result = asyncio.run(brain.run("t"))
    assert result.status == "unverified"


def test_a_run_that_acted_is_still_checked():
    brain, provider, _, _ = make(['click 10 10\nsay "gesendet"\ndone "gesendet"\n'] * 3, decider=LOW, app_response_timeout_s=0.05)
    result = asyncio.run(brain.run("t"))
    assert result.status != "done"
