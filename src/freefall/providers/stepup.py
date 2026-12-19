"""A quick planner that hands a struggling task to a stronger model.

Windive's "Schnell" planner (Claude Haiku) does a short command in one or
two turns, cheaply. On a longer task in a busy app it can lose its way:
live in Outlook it pressed the folder it had just opened, closed the
account above it and opened a QuickStep dialog, eleven turns without a
result (19.12.2026), where "Gründlich" (Claude Sonnet) finished the same
kind of task. So the quick model starts every task, and the brain steps up
to the stronger one for the rest of that task once it stalls
(Brain._maybe_step_up). The next task starts quick again.

Used when FREEFALL_STEPUP_PROVIDER names a spec (Windive sets it in Schnell).
"""

from __future__ import annotations

from typing import Any, AsyncIterator, Callable, Sequence

from .base import Frame, Message, Provider, ToolSpec


class StepUpProvider:
    def __init__(self, primary: Provider, make_stronger: Callable[[], Provider]):
        self.primary = primary
        self._make_stronger = make_stronger
        self._stronger: Provider | None = None
        self.stepped_up = False

    def __getattr__(self, attr: str) -> Any:
        # supports_images, warm and the rest: the model answering now.
        return getattr(self.current, attr)

    @property
    def current(self) -> Provider:
        if self.stepped_up:
            if self._stronger is None:
                self._stronger = self._make_stronger()
            return self._stronger
        return self.primary

    @property
    def name(self) -> str:
        return self.current.name

    def step_up(self) -> str | None:
        """Switch to the stronger model; its name, or None when already there."""
        if self.stepped_up:
            return None
        self.stepped_up = True
        return self.current.name

    def reset(self) -> None:
        """A new task starts on the quick model."""
        self.stepped_up = False

    async def stream(
        self,
        messages: list[Message],
        *,
        images: Sequence[Frame] = (),
        tools: Sequence[ToolSpec] = (),
        max_tokens: int = 800,
        **extra: Any,
    ) -> AsyncIterator[str]:
        async for delta in self.current.stream(messages, images=images, tools=tools, max_tokens=max_tokens, **extra):
            yield delta
