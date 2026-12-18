"""German Chrome and Edge address bars as the Windows client reports them
(Windive, 18.12.2026): their exact names load on Return like the English
ones. A field only named "Suchen" still asks: a label is no proof
(test_gate_round4, test_planner_chat_return)."""

import pytest

from freefall.safety.gate import return_may_send, search_or_address_field


@pytest.mark.parametrize(
    "el",
    [
        {"role": "field", "title": "Adress- und Suchleiste"},
        {"role": "field", "title": "Adressleiste und Suchleiste"},
        {"role": "combobox", "title": "Adress- und Suchleiste"},
    ],
)
def test_german_address_bars_do_not_send(el):
    assert search_or_address_field(el)
    assert not return_may_send(el)


@pytest.mark.parametrize(
    "el",
    [
        {"role": "combobox", "title": "Suchen"},
        {"role": "field", "title": "Suchen"},
        {"role": "field", "title": "Adress- und Suchleiste, dann Senden"},
        {"role": "field", "title": "Nachricht"},
        {"role": "document", "title": "Adress- und Suchleiste"},
    ],
)
def test_other_fields_still_ask(el):
    assert not search_or_address_field(el)
    assert return_may_send(el)


@pytest.mark.parametrize(
    ("field", "action"),
    [
        ({"n": 1, "role": "field", "title": "Adress- und Suchleiste", "x": 0, "y": 0, "w": 80, "h": 16}, "allow"),
        ({"n": 1, "role": "combobox", "title": "Suchen", "x": 0, "y": 0, "w": 80, "h": 16}, "confirm"),
        ({"n": 1, "role": "field", "title": "Nachricht", "x": 0, "y": 0, "w": 80, "h": 16}, "confirm"),
    ],
    ids=["chrome-de-omnibox", "youtube-search", "message"],
)
def test_return_through_the_whole_gate(monkeypatch, field, action):
    from test_planner_chat_return import verdict

    assert verdict(monkeypatch, "press return", field, platform="windows").action == action
