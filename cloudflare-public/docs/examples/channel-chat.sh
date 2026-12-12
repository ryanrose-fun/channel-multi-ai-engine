#!/usr/bin/env sh
set -eu
: "${CHANNEL_API_KEY:?Set CHANNEL_API_KEY to a Channel client key}"
curl --fail-with-body --silent --show-error --max-time 90 \
  https://app.example.com/v1/chat/completions \
  -H "Authorization: Bearer $CHANNEL_API_KEY" \
  -H 'Content-Type: application/json' \
  -d '{"model":"gpt-5.4-mini","messages":[{"role":"user","content":"Reply with OK."}],"max_tokens":16}' | jq .

