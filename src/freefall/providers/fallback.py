"""A planner that steps aside when its model is overloaded.

Free tiers answer "503 high demand" or "429 resource exhausted" in bursts
(Gemini's free tier, live on 16.12.2026: three of four models in a row). A
single such reply used to end the task. Here the primary model gets a
second try after a short pause, and when it is still busy, the fallback
model writes this one reply. Only a refusal before any output switches:
half a reply from one model is never continued by another.

Used when FREEFALL_FALLBACK_PROVIDER names a spec (Windive sets it).
"""

from __future__ import annotations

import asyncio
import re
from typing import Any, AsyncIterator, Callable, Sequence

from .base import Frame, Message, Provider, ProviderError, ToolSpec

RETRY_AFTER_S = 2.0
BUSY = re.compile(r"\b(?:503|429)\b|high demand|overloaded|RESOURCE_EXHAUSTED|UNAVAILABLE|rate.?limit", re.I)


def busy(exc: BaseException) -> bool:
    """A model that is busy right now, not one that refused the request."""
    return isinstance(exc, ProviderError) and bool(BUSY.search(str(exc)))


class FallbackProvider:
    def __init__(self, primary: Provider, make_fallback: Callable[[], Provider], note: Callable[[str], None] = print):
        self.primary = primary
        self._make_fallback = make_fallback
        self._fallback: Provider | None = None
        self._note = note
        self.name = primary.name

    def __getattr__(self, attr: str) -> Any:
        # supports_images, warm and the rest: the primary's.
        return getattr(self.primary, attr)

    @property
    def fallback(self) -> Provider:
        if self._fallback is None:
            self._fallback = self._make_fallback()
        return self._fallback

    async def stream(
        self,
        messages: list[Message],
        *,
        images: Sequence[Frame] = (),
        tools: Sequence[ToolSpec] = (),
        max_tokens: int = 800,
        **extra: Any,
    ) -> AsyncIterator[str]:
        kw = dict(images=images, tools=tools, max_tokens=max_tokens, **extra)
        for attempt in range(2):
            yielded = False
            try:
                async for delta in self.primary.stream(messages, **kw):
                    yielded = True
                    yield delta
                return
            except ProviderError as exc:
                if yielded or not busy(exc):
                    raise
                if attempt == 0:
                    await asyncio.sleep(RETRY_AFTER_S)
        self._note(f"{self.primary.name} is busy; {self.fallback.name} answers this turn")
        async for delta in self.fallback.stream(messages, **kw):
            yield delta
