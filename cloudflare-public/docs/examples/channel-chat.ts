const key = process.env.CHANNEL_API_KEY;
if (!key) throw new Error("Set CHANNEL_API_KEY to a Channel client key");

const response = await fetch("https://app.example.com/v1/chat/completions", {
  method: "POST",
  headers: { Authorization: `Bearer ${key}`, "Content-Type": "application/json" },
  body: JSON.stringify({
    model: "gpt-5.4-mini",
    messages: [{ role: "user", content: "Reply with OK." }],
    max_tokens: 16,
  }),
  signal: AbortSignal.timeout(90_000),
});
const result = await response.json();
if (!response.ok) throw new Error(JSON.stringify(result));
console.log(result.choices[0].message.content);
console.log(JSON.stringify(result.channel, null, 2));

