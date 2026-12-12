import json
import os
import sys
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen

key = os.environ.get("CHANNEL_API_KEY")
if not key:
    raise SystemExit("Set CHANNEL_API_KEY to a Channel client key")

payload = {
    "model": "gpt-5.4-mini",
    "messages": [{"role": "user", "content": "Reply with OK."}],
    "max_tokens": 16,
}
request = Request(
    "https://app.example.com/v1/chat/completions",
    data=json.dumps(payload).encode(),
    headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json", "User-Agent": "channel-python-example/1.0"},
)
try:
    with urlopen(request, timeout=90) as response:
        result = json.load(response)
except HTTPError as error:
    print(error.read().decode(), file=sys.stderr)
    raise SystemExit(error.code)
except (TimeoutError, URLError) as error:
    raise SystemExit(f"Request outcome may be uncertain; check the statement before retrying: {error}")

print(result["choices"][0]["message"]["content"])
print(json.dumps(result.get("channel", {}), indent=2))

