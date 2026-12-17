"""An upsell panel that opens over a shop page after "Add to cart":
extended warranty, product protection, insurance (Amazon's ERGO panel).

Haiku read the panel in the element list and still pressed the covered
cart button behind it four times, then reached for "Schutz hinzufügen",
a paid contract (Windive, 17.12.2026). A prompt rule did not hold, so the
brain names the way out each turn and refuses to accept an offer the task
did not ask for. The gate's confirmation stays as the second line."""

from __future__ import annotations

import re

from ..commands import element_name, element_names

# What the panel sells. Checked against element names in the table.
OFFER = re.compile(
    r"garantieverlängerung|produktschutz|schutz hinzufügen|versicherung|schutzbrief|"
    r"extended\s+warranty|protection\s+plan|add\s+protection|accident\s+protection|warranty",
    re.IGNORECASE,
)
# Pressing these accepts the offer (buttons, or the plan checkboxes).
ACCEPT = re.compile(
    r"schutz hinzufügen|garantieverlängerung|versicherung abschließen|add\s+protection|"
    r"extended\s+warranty|protection\s+plan|\bwarranty\b",
    re.IGNORECASE,
)
# The way out of the panel.
DECLINE = re.compile(
    r"^\s*(?:nein[,\s]*danke|no[,\s]*thanks?|kein(?:en)?\s+schutz|ohne\s+schutz|"
    r"überspringen|skip|not\s+now|nicht\s+jetzt)\b",
    re.IGNORECASE,
)
# A task that asks for protection itself.
WANTED = re.compile(r"schutz|garantie|versicher|warranty|protection", re.IGNORECASE)


def find(elements: dict[int, dict] | None) -> tuple[int, str] | None:
    """(id, name) of the decline control when an offer panel is open."""
    if not elements:
        return None
    if not any(OFFER.search(n) for el in elements.values() for n in element_names(el)):
        return None
    for i, el in sorted(elements.items()):
        role = str(el.get("role") or "").lower()
        name = element_name(el)
        if ("button" in role or "link" in role) and DECLINE.match(name):
            return i, name
    return None


def wanted(task: str) -> bool:
    return bool(WANTED.search(task or ""))


def accepts(el: dict | None) -> bool:
    """A press on this element takes the offer."""
    return bool(el) and any(ACCEPT.search(n) for n in element_names(el))
