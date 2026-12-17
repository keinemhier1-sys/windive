"""The upsell panel after "Add to cart" (brain/offers.py)."""

from freefall.brain import offers

PANEL = {
    41: {"role": "button", "title": "In den Einkaufswagen"},
    83: {"role": "checkbox", "title": "ERGO 2 Jahre Garantieverlängerung 35,67 €"},
    94: {"role": "button", "title": "Nein, danke"},
    95: {"role": "button", "title": "Schutz hinzufügen"},
}


def test_the_panel_is_found_with_its_way_out():
    assert offers.find(PANEL) == (94, "Nein, danke")


def test_a_lone_no_thanks_is_no_offer_panel():
    assert offers.find({1: {"role": "button", "title": "Nein, danke"}}) is None


def test_taking_the_offer_is_recognised_and_declining_is_not():
    assert offers.accepts(PANEL[95]) and offers.accepts(PANEL[83])
    assert not offers.accepts(PANEL[94]) and not offers.accepts(PANEL[41])


def test_a_task_that_asks_for_protection_may_take_it():
    assert offers.wanted("in den Warenkorb mit 2 Jahre Garantie")
    assert not offers.wanted("in den Warenkorb")
