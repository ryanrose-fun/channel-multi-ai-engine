"""Read a Channel Responses JSON envelope from stdin and print its JSON answer."""
import json
import sys


def read_answer(response):
    if response.get("status") != "completed":
        detail = response.get("incomplete_details") or {}
        raise ValueError("Incomplete response: " + str(detail.get("reason", "unknown")))
    parts = []
    for item in response["output"]:
        if item.get("type") != "message" or item.get("status") != "completed":
            raise ValueError("Expected a completed message containing JSON")
        for part in item["content"]:
            if part.get("type") != "output_text":
                raise ValueError("Expected JSON text")
            parts.append(part["text"])
    return json.loads("".join(parts))


if __name__ == "__main__":
    try:
        print(json.dumps(read_answer(json.load(sys.stdin)), ensure_ascii=False))
    except (KeyError, ValueError) as error:
        sys.exit(str(error))
