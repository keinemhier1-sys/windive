"""Anthropic models over OpenRouter cache the system prompt only behind a marker."""

from freefall.providers.base import Message
from freefall.providers.openrouter import OpenRouterProvider


def _payload(model: str) -> dict:
    p = OpenRouterProvider(model, "k", "https://openrouter.ai/api/v1")
    return p.payload([Message("system", "rules " * 400), Message("user", "context")], [], 100)


def test_an_anthropic_model_gets_the_marker_on_the_system_prompt_only():
    msgs = _payload("anthropic/claude-haiku-5.5")["messages"]
    assert msgs[0]["content"][0]["cache_control"] == {"type": "ephemeral"}
    assert msgs[0]["content"][0]["text"].startswith("rules")
    assert msgs[1]["content"] == "context"


def test_other_models_stay_plain_text():
    msgs = _payload("google/gemini-3.1-flash-lite")["messages"]
    assert msgs[0]["content"].startswith("rules")
