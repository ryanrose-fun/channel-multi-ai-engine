import { readFile, writeFile } from "node:fs/promises";

// Generate a D1 import file from OpenRouter's public all-modalities response.
const [source, destination] = process.argv.slice(2);
if (!source || !destination) throw new Error("Expected catalogue JSON and output SQL paths");
const { data } = JSON.parse(await readFile(source, "utf8"));
if (!Array.isArray(data) || !data.length) throw new Error("Empty catalogue");
const ids = new Set();
const quote = value => "'" + value.replaceAll("'", "''") + "'";
const fetchedAt = quote(new Date().toISOString());
const schema = await readFile(new URL("./migrations/0004_openrouter_models.sql", import.meta.url), "utf8");
const sql = [schema];
for (const model of data) {
  if (!model.id || !model.name || ids.has(model.id)) throw new Error("Invalid or duplicate model");
  ids.add(model.id);
  const context = Number.isSafeInteger(model.context_length) ? model.context_length : "NULL";
  sql.push(`INSERT OR REPLACE INTO openrouter_models (id,name,context_length,metadata,fetched_at)
    VALUES (${quote(model.id)},${quote(model.name)},${context},${quote(JSON.stringify(model))},${fetchedAt});`);
}
sql.push(`DELETE FROM openrouter_models WHERE fetched_at < ${fetchedAt};`);
await writeFile(destination, sql.join("\n"), "utf8");
console.log(`Prepared ${ids.size} models`);
