"""Run the published example with the real SDK and an in-memory HTTP transport."""
import contextlib
import html
import io
import json
import os
import re
from pathlib import Path
from unittest.mock import patch

import openai
if int(openai.__version__.split(".")[0]) >= 3:
    import httpx2 as httpx
else:
    import httpx

page = Path(__file__).parent / "cloudflare-public/docs/client-sdks.html"
section = page.read_text(encoding="utf8").split('id="python-claude-stream"', 1)[1]
example = html.unescape(re.search(r"<pre>(.*?)</pre>", section, re.S)[1])


def stream(request):
    assert json.loads(request.content)["stop"] == ["END"]
    assert request.headers["authorization"] == "Bearer synthetic"
    chunks = [
        {"choices": [{"index": 0, "delta": {"content": "Mars"}, "finish_reason": None}]},
        {"choices": [{"index": 0, "delta": {}, "finish_reason": "stop",
                      "native_finish_reason": "stop_sequence", "native_stop_sequence": "END"}]},
        {"choices": [], "channel": {"request": "synthetic-receipt", "micro_gbp": 10}},
    ]
    frames = [json.dumps(dict(id="test", model="fixture", created=1,
                              object="chat.completion.chunk", **chunk)) for chunk in chunks]
    return httpx.Response(200, headers={"Content-Type": "text/event-stream", "X-Channel-Request-Id": "synthetic-receipt"},
                          text="".join(f"data: {frame}\n\n" for frame in frames + ["[DONE]"]))


sdk = openai.OpenAI
with httpx.Client(transport=httpx.MockTransport(stream)) as client:
    with patch.dict(os.environ, CHANNEL_API_KEY="synthetic", CHANNEL_MODEL="fixture"), \
            patch.object(openai, "OpenAI", side_effect=lambda **kw: sdk(http_client=client, **kw)), \
            contextlib.redirect_stdout(io.StringIO()) as output:
        exec(example, {})
result = output.getvalue()
assert "Mars" in result and "stop_sequence END" in result, result
assert "synthetic-receipt GBP 0.00001" in result, result
assert result.startswith("Statement request: synthetic-receipt"), result
print(result)


def interrupted(request):
    return httpx.Response(200, headers={"Content-Type": "text/event-stream",
                                       "X-Channel-Request-Id": "interrupted-test"},
                          text='data: {"error":{"message":"Provider stream interrupted"}}\n\n')


with httpx.Client(transport=httpx.MockTransport(interrupted)) as client:
    with patch.dict(os.environ, CHANNEL_API_KEY="synthetic", CHANNEL_MODEL="fixture"), \
            patch.object(openai, "OpenAI", side_effect=lambda **kw: sdk(http_client=client, **kw)), \
            contextlib.redirect_stdout(io.StringIO()) as output:
        try:
            exec(example, {})
        except openai.APIError:
            assert output.getvalue().strip() == "Statement request: interrupted-test"
        else:
            raise AssertionError("SDK did not surface the stream error")

# Simulate loss of the response headers after the request body was sent.
attempts = []


def drop_headers(request):
    attempts.append(request.url.path)
    raise httpx.ReadError("Connection closed before response headers", request=request)


with httpx.Client(transport=httpx.MockTransport(drop_headers)) as client:
    with patch.dict(os.environ, CHANNEL_API_KEY="synthetic", CHANNEL_MODEL="fixture"), \
            patch.object(openai, "OpenAI", side_effect=lambda **kw: sdk(http_client=client, **kw)):
        try:
            exec(example, {})
        except openai.APIConnectionError:
            assert attempts == ["/v1/chat/completions"], attempts
        else:
            raise AssertionError("SDK did not surface the connection failure")


def embedding_batch(request):
    payload = json.loads(request.content)
    assert payload["encoding_format"] == "base64"
    assert payload["input"] == ["Invoice payment terms", "Hardware installation guide"]
    return httpx.Response(200, json={
        "object": "list", "model": payload["model"],
        "data": [{"object": "embedding", "index": i, "embedding": vector}
                 for i, vector in enumerate(["AACAPwAAAAA=", "AAAAAAAAgD8="])],
        "usage": {"prompt_tokens": 8, "total_tokens": 8},
        "channel": {"request": "batch-receipt", "micro_gbp": 2},
    })


section = page.read_text(encoding="utf8").split('id="python-embedding-batch"', 1)[1]
example = html.unescape(re.search(r"<pre>(.*?)</pre>", section, re.S)[1])
with httpx.Client(transport=httpx.MockTransport(embedding_batch)) as client:
    with patch.dict(os.environ, CHANNEL_API_KEY="synthetic"), \
            patch.object(openai, "OpenAI", side_effect=lambda **kw: sdk(http_client=client, **kw)), \
            contextlib.redirect_stdout(io.StringIO()) as output:
        exec(example, {})
assert output.getvalue().splitlines() == [
    "Invoice payment terms [1.0, 0.0]", "Hardware installation guide [0.0, 1.0]",
    "batch-receipt GBP 0.000002",
]
