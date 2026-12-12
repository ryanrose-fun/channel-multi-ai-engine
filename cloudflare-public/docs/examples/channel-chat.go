package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"os"
	"time"
)

func main() {
	key := os.Getenv("CHANNEL_API_KEY")
	if key == "" { panic("Set CHANNEL_API_KEY to a Channel client key") }
	payload := map[string]any{"model":"gpt-5.4-mini", "messages":[]any{map[string]string{"role":"user", "content":"Reply with OK."}}, "max_tokens":16}
	body, err := json.Marshal(payload); if err != nil { panic(err) }
	req, err := http.NewRequest("POST", "https://app.example.com/v1/chat/completions", bytes.NewReader(body)); if err != nil { panic(err) }
	req.Header.Set("Authorization", "Bearer "+key); req.Header.Set("Content-Type", "application/json")
	client := &http.Client{Timeout:90*time.Second}
	resp, err := client.Do(req); if err != nil { panic("Check the statement before retrying an uncertain request: "+err.Error()) }; defer resp.Body.Close()
	data, err := io.ReadAll(resp.Body); if err != nil { panic(err) }
	if resp.StatusCode < 200 || resp.StatusCode >= 300 { fmt.Fprintln(os.Stderr, string(data)); os.Exit(1) }
	var result map[string]any; if err := json.Unmarshal(data, &result); err != nil { panic(err) }
	choices := result["choices"].([]any); message := choices[0].(map[string]any)["message"].(map[string]any)
	fmt.Println(message["content"])
	pretty, _ := json.MarshalIndent(result["channel"], "", "  "); fmt.Println(string(pretty))
}
