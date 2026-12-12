#include <cstdlib>
#include <iostream>
#include <string>
#include <curl/curl.h>
#include <nlohmann/json.hpp>

static size_t append_body(char* data, size_t size, size_t count, void* target) {
  static_cast<std::string*>(target)->append(data, size * count);
  return size * count;
}

int main() {
  const char* key = std::getenv("CHANNEL_API_KEY");
  if (!key || !*key) { std::cerr << "Set CHANNEL_API_KEY to a Channel client key\n"; return 1; }
  const auto payload = nlohmann::json{{"model","gpt-5.4-mini"},{"messages",nlohmann::json::array({{{"role","user"},{"content","Reply with OK."}}})},{"max_tokens",16}}.dump();
  std::string body; CURL* curl = curl_easy_init(); if (!curl) return 1;
  struct curl_slist* headers = nullptr;
  headers = curl_slist_append(headers, (std::string("Authorization: Bearer ") + key).c_str());
  headers = curl_slist_append(headers, "Content-Type: application/json");
  curl_easy_setopt(curl, CURLOPT_URL, "https://app.example.com/v1/chat/completions");
  curl_easy_setopt(curl, CURLOPT_POSTFIELDS, payload.c_str()); curl_easy_setopt(curl, CURLOPT_HTTPHEADER, headers);
  curl_easy_setopt(curl, CURLOPT_WRITEFUNCTION, append_body); curl_easy_setopt(curl, CURLOPT_WRITEDATA, &body); curl_easy_setopt(curl, CURLOPT_TIMEOUT, 90L);
  const CURLcode result = curl_easy_perform(curl); long status = 0; curl_easy_getinfo(curl, CURLINFO_RESPONSE_CODE, &status);
  curl_slist_free_all(headers); curl_easy_cleanup(curl);
  if (result != CURLE_OK) { std::cerr << "Check the statement before retrying an uncertain request: " << curl_easy_strerror(result) << '\n'; return 1; }
  const auto response = nlohmann::json::parse(body);
  if (status < 200 || status >= 300) { std::cerr << response.dump(2) << '\n'; return 1; }
  std::cout << response["choices"][0]["message"]["content"] << '\n' << response["channel"].dump(2) << '\n';
  return 0;
}
