const url='https://app.example.com/v1/chat/completions';
const samples={
Rust:{setup:'cargo new channel-demo\ncd channel-demo\ncargo add reqwest@0.12 --features blocking,json\ncargo add serde_json',file:'src/main.rs',code:`use reqwest::blocking::Client;
use serde_json::{json, Value};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let key = std::env::var("CHANNEL_API_KEY")?;
    let response = Client::new()
        .post("${url}")
        .bearer_auth(key)
        .json(&json!({
            "model": "gpt-5.4-mini",
            "messages": [{"role": "user", "content": "What measures wind speed?"}]
        }))
        .send()?;
    let status = response.status();
    if !status.is_success() {
        let headers = response.headers();
        if headers.get("x-should-retry").and_then(|v| v.to_str().ok()) == Some("false") {
            eprintln!("Check the client statement before submitting another request.");
        } else if status.as_u16() == 429 {
            if let Some(wait) = headers.get("retry-after").and_then(|v| v.to_str().ok()) {
                eprintln!("Retry-After: {wait}");
            }
        }
        let body = response.text()?;
        return Err(format!("Channel HTTP {status}: {body}").into());
    }
    let data: Value = response.json()?;
    println!("{}", data["choices"][0]["message"]["content"].as_str().unwrap_or(""));
    println!("Receipt: {}", data["channel"]);
    Ok(())
}`,run:'cargo run'},
Python:{setup:'Python 3 · standard library',file:'channel_demo.py',code:`import json
import os
from http.client import IncompleteRead, RemoteDisconnected
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen

payload = {"model": "gpt-5.4-mini", "messages": [
    {"role": "user", "content": "What measures wind speed?"}
]}
request = Request("${url}", data=json.dumps(payload).encode(),
                  headers={"User-Agent": "Channel-Quickstart/1.0", "Content-Type": "application/json",
                           "Authorization": "Bearer " + os.environ["CHANNEL_API_KEY"]})
try:
    with urlopen(request, timeout=90) as response:
        data = json.load(response)
except HTTPError as error:
    if error.headers.get("x-should-retry") == "false":
        print("Check the client statement before submitting another request.")
    elif error.code == 429 and error.headers.get("Retry-After"):
        print("Retry-After:", error.headers["Retry-After"], "seconds")
    raise SystemExit(f"{error.code}: {error.read().decode()}")
except (URLError, TimeoutError, IncompleteRead, RemoteDisconnected, ConnectionResetError):
    raise SystemExit("Connection interrupted. Check the client statement before resubmitting.")
print(data["choices"][0]["message"]["content"])
print("Receipt:", json.dumps(data["channel"]))`,run:'python channel_demo.py'},
'C++':{setup:'Install CMake, a C++17 compiler, and the cpr and nlohmann-json packages (for example via vcpkg). Configure CMake with your package manager’s toolchain.',file:'main.cpp',code:`#include <cpr/cpr.h>
#include <nlohmann/json.hpp>
#include <cstdlib>
#include <iostream>
#include <string>

int main() {
    using json = nlohmann::json;
    const char* key = std::getenv("CHANNEL_API_KEY");
    if (!key) { std::cerr << "Set CHANNEL_API_KEY"; return 1; }
    json question = {{"role", "user"}, {"content", "What measures wind speed?"}};
    json payload = {{"model", "gpt-5.4-mini"}, {"messages", json::array({question})}};
    auto response = cpr::Post(cpr::Url{"${url}"},
        cpr::Header{{"User-Agent", "Channel-Quickstart/1.0"}, {"Authorization", std::string("Bearer ") + key},
                    {"Content-Type", "application/json"}},
        cpr::Body{payload.dump()}, cpr::Timeout{90000});
    if (response.status_code != 200) {
        std::cerr << response.status_code << " " << response.text;
        return 1;
    }
    auto data = json::parse(response.text);
    std::cout << data.at("choices").at(0).at("message").at("content").get<std::string>()
              << "\\nReceipt: " << data.at("channel").dump() << "\\n";
}`,build:`cmake_minimum_required(VERSION 3.20)
project(channel_demo LANGUAGES CXX)
find_package(cpr CONFIG REQUIRED)
find_package(nlohmann_json CONFIG REQUIRED)
add_executable(channel_demo main.cpp)
target_compile_features(channel_demo PRIVATE cxx_std_17)
target_link_libraries(channel_demo PRIVATE cpr::cpr nlohmann_json::nlohmann_json)`,run:'cmake -S . -B build\ncmake --build build --config Release\n# Windows PowerShell (multi-configuration generator):\n.\\build\\Release\\channel_demo.exe\n# Linux or macOS (single-configuration generator):\n./build/channel_demo'}
};
const payload = JSON.stringify({model:"gpt-5.4-mini", messages:[{role:"user",content:"What measures wind speed?"}]}, null, 2);
const tsSetup = 'With Node.js 22+ installed, run:\nnpm install -D tsx typescript @types/node';
samples['TypeScript SDK'] = {
 setup: tsSetup + '\nnpm install openai', file:'demo.ts', run:'npx tsx demo.ts',
 code:`import OpenAI from "openai";

async function main() {
  const key = process.env.CHANNEL_API_KEY;
  if (!key) throw new Error("Set CHANNEL_API_KEY");
  const client = new OpenAI({ apiKey: key, baseURL: "https://app.example.com/v1", maxRetries: 0 });
  const reply = await client.chat.completions.create(${payload});
  console.log(reply.choices[0].message.content);
  console.log("Receipt:", (reply as typeof reply & {channel: unknown}).channel);
}
main().catch(error => { console.error(error); process.exitCode = 1; });`
};
samples['TypeScript (fetch)'] = {
 setup:tsSetup,file:'demo.ts',run:'npx tsx demo.ts',
 code:`async function main() {
  const key = process.env.CHANNEL_API_KEY;
  if (!key) throw new Error("Set CHANNEL_API_KEY");
  const response = await fetch("${url}", {
    method: "POST",
    headers: { Authorization: "Bearer " + key, "Content-Type": "application/json" },
    body: JSON.stringify(${payload})
  });
  if (!response.ok) {
    const detail = await response.text();
    if (response.headers.get("x-should-retry") === "false") {
      console.error("Check the client statement before submitting another request.");
    } else if (response.status === 429 && response.headers.has("retry-after")) {
      console.error("Retry-After:", response.headers.get("retry-after"));
    }
    throw new Error("Channel HTTP " + response.status + ": " + detail);
  }
  const reply = await response.json();
  console.log(reply.choices[0].message.content, reply.channel);
}
main().catch(error => { console.error(error); process.exitCode = 1; });`
};
samples.cURL = {setup:'Use Bash or another POSIX shell with curl 7.76+.',file:'demo.sh',run:'sh demo.sh',
 code:`curl --fail-with-body --silent --show-error --connect-timeout 10 --max-time 90 '${url}' \\
  -H "Authorization: Bearer \${CHANNEL_API_KEY:?Set CHANNEL_API_KEY}" \\
  -H 'Content-Type: application/json' \\
  --data '${payload}'`
};
samples.Go = {setup:'Install Go. This example uses the standard library.', file:'main.go',run:'go run main.go',
 code:`package main

import (
    "encoding/json"
    "fmt"
    "io"
    "log"
    "net/http"
    "os"
    "strings"
    "time"
)

func main() {
    key := os.Getenv("CHANNEL_API_KEY")
    if key == "" { log.Fatal("Set CHANNEL_API_KEY") }
    req, err := http.NewRequest("POST", "${url}", strings.NewReader(\`${payload}\`))
    if err != nil { log.Fatal(err) }
    req.Header.Set("Authorization", "Bearer " + key)
    req.Header.Set("Content-Type", "application/json")
    client := &http.Client{
        Timeout: 90 * time.Second,
        CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
    }
    res, err := client.Do(req)
    if err != nil { log.Fatal(err) }
    defer res.Body.Close()
    body, err := io.ReadAll(res.Body)
    if err != nil { log.Fatal(err) }
    if res.StatusCode != http.StatusOK { log.Fatalf("%s: %s", res.Status, body) }
    var reply struct {
        Choices []struct { Message struct { Content string } }
        Channel struct {
            Request string
            MicroGBP *int64 ` + "`json:\"micro_gbp\"`" + `
        }
    }
    if err := json.Unmarshal(body, &reply); err != nil { log.Fatal(err) }
    if len(reply.Choices) == 0 || reply.Channel.Request == "" || reply.Channel.MicroGBP == nil {
        log.Fatal("Incomplete Channel response. Check the client statement before resubmitting.")
    }
    fmt.Println(reply.Choices[0].Message.Content)
    fmt.Printf("Request %s, charge %d micro-GBP\\n", reply.Channel.Request, *reply.Channel.MicroGBP)
}`
};
const tabs=document.querySelector('#langs'),panel=document.querySelector('#sample');
function show(lang){
 const s=samples[lang];panel.replaceChildren();
 for(const tab of tabs.children)tab.setAttribute('aria-pressed',String(tab.textContent===lang));
 for(const [label,value] of [['Setup',s.setup],[s.file,s.code],['CMakeLists.txt',s.build],['Run',s.run]]){
  if(!value)continue;
  const title=document.createElement('h3'),pre=document.createElement('pre'),copy=document.createElement('button');
  title.textContent=label;pre.textContent=value;copy.textContent='Copy '+label;
  copy.onclick=async()=>{try{await navigator.clipboard.writeText(value);copy.textContent='Copied';}catch{copy.textContent='Select the text to copy';}};
  panel.append(title,pre,copy);
 }
}
for(const lang of ['TypeScript SDK','TypeScript (fetch)','Python','cURL','Go','Rust','C++']){const b=document.createElement('button');b.textContent=lang;b.onclick=()=>show(lang);tabs.append(b);}
const requested=new URLSearchParams(location.search).get('lang');
show(Object.hasOwn(samples,requested)?requested:'TypeScript SDK');



