"""input.text.steer: the user's words while a task runs correct that task
(Windive: "Hey Jarvis, nein, die andere Mail" mid-run) instead of being
refused as busy or starting a new task."""

import asyncio
import json
from types import SimpleNamespace

import pytest

from freefall.brain.loop import Brain
from freefall.providers.fake import FakeProvider

from brain_host import as_brain_host
from test_draw import client
from test_server import send, until


def test_steer_goes_into_the_task_and_the_next_turn():
    b = SimpleNamespace(task="schreib Anna eine Mail", feedback=[], _log=lambda *a, **k: None)
    Brain.steer(b, "nein, an Petra")
    assert "nein, an Petra" in b.task and b.task.startswith("schreib Anna eine Mail")
    assert len(b.feedback) == 1 and "nein, an Petra" in b.feedback[0]


def test_a_correction_reaches_the_running_planner(monkeypatch):
    as_brain_host(monkeypatch, "macos")
    planner = FakeProvider(script=['box 4 10 80 16 @a keep\ninspect 0 0 10 10\n', 'say "ok"\n'])
    monkeypatch.setattr("freefall.server.session.get_provider", lambda *_: planner)

    async def run():
        async with client(target=None) as (ws, s):
            await send(ws, "input.text.append", text="find the newest invoice in my mails")
            c = (await until(ws, "computer.commands"))["cmds"][0]
            # Said while the first turn's line is in flight: the next turn hears it.
            await send(ws, "input.text.steer", text="no, the second mail")
            await asyncio.sleep(0.05)
            await send(ws, "computer.command.results", results=[dict(cmd_id=c["cmd_id"], at=1, ok=True)])
            while True:  # inspect stays local; the next turns answer
                m = json.loads(await asyncio.wait_for(ws.recv(), 5))
                if m["type"] == "computer.commands":
                    r = [dict(cmd_id=x["cmd_id"], at=1, ok=True) for x in m["data"]["cmds"]]
                    await send(ws, "computer.command.results", results=r)
                elif m["type"] == "task.updated" and m["data"]["state"] == "done":
                    break
            second = planner.calls[1]["messages"][1].content
            assert "no, the second mail" in second
            assert "user just said" in second

    asyncio.run(run())


def test_no_task_running_starts_nothing():
    async def run():
        async with client(target=None) as (ws, s):
            await send(ws, "input.text.steer", text="no, the other one")
            err = await until(ws, "error")
            assert err["code"] == "no_task"
            assert not s.tasks.list()

    asyncio.run(run())


@pytest.mark.parametrize("text", ["", "   ", "x" * 501, 7])
def test_bad_steer_text_is_refused(text):
    async def run():
        async with client(target=None) as (ws, s):
            await ws.send(json.dumps(dict(type="input.text.steer", data=dict(text=text))))
            err = await until(ws, "error")
            assert err["code"] == "bad_event"

    asyncio.run(run())
