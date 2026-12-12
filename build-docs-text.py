from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import urljoin
import json
import re
import subprocess

docs = Path("cloudflare-public/docs")
base = "https://example.com/docs/"

def code_block(text, language=""):
    longest = max((len(run) for run in re.findall(r"`+", text)), default=0)
    fence = "`" * max(3, longest + 1)
    return fence + language + "\n" + text + ("" if text.endswith("\n") else "\n") + fence

class Guide(HTMLParser):
    def __init__(self):
        super().__init__()
        self.active = False
        self.skip_depth = 0
        self.output = []
        self.link = ""
        self.pre = None

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "main":
            self.active = True
        if tag in ("aside", "script", "style", "nav"):
            self.skip_depth += 1
        if not self.active or self.skip_depth:
            return
        if tag == "pre":
            self.pre = []
        elif self.pre is not None:
            if tag == "br":
                self.pre.append("\n")
        elif tag in ("h1","h2","h3","h4"):
            self.output.append("\n\n" + "#" * int(tag[1]) + " ")
        elif tag in ("p","dd","dt","tr","li","br"):
            self.output.append("\n")
        elif tag in ("th","td"):
            self.output.append(" | ")
        elif tag == "a":
            self.link = urljoin(self.page, attrs.get("href",""))

    def handle_endtag(self, tag):
        if tag in ("aside","script","style","nav"):
            self.skip_depth = max(0, self.skip_depth - 1)
            return
        if self.skip_depth:
            return
        if tag == "pre" and self.pre is not None:
            self.output.append("\n\n" + code_block("".join(self.pre)) + "\n")
            self.pre = None
        if tag == "main":
            self.active = False
        if self.active and tag == "a" and self.link:
            self.output.append(" (" + self.link + ")")
            self.link = ""

    def handle_data(self, data):
        if self.active and not self.skip_depth:
            (self.output if self.pre is None else self.pre).append(data)

sections = []
preferred = ("quickstart","overview","routing","api-reference","client-sdks","agents","cookbook")
pages = list(preferred) + sorted({file.stem for file in docs.glob("*.html")} - set(preferred))
for page in pages:
    parser = Guide()
    parser.page = base + page
    parser.feed((docs / (page+".html")).read_text(encoding="utf-8"))
    sections.append(parser.page + "\n" + "".join(parser.output).strip())
    if page == "agents":
        example = docs / "stock-lookup.mjs"
        sections.append("## Runnable stock lookup\n" + example.name + "\n" +
                        code_block(example.read_text(encoding="utf-8"), "javascript"))
    if page == "quickstart":
        script = (docs/"samples.js").read_text(encoding="utf-8").split("const tabs=document.querySelector",1)[0]
        samples = json.loads(subprocess.check_output(["node","-"],input=(script+"\nconsole.log(JSON.stringify(samples));").encode()))
        assert len(samples) == 7
        languages = {".rs":"rust", ".py":"python", ".cpp":"cpp", ".ts":"typescript", ".sh":"bash", ".go":"go"}
        for name, sample in samples.items():
            formats = {"code": languages[Path(sample["file"]).suffix], "build":"cmake"}
            sections.append("## " + name + "\n" + "\n\n".join(label+"\n"+code_block(sample[key], formats.get(key, "")) for key,label in
                (("setup","Setup"),("code",sample["file"]),("build","CMakeLists.txt"),("run","Run")) if sample.get(key)))
text = "\n\n".join(sections) + "\n"
(docs/"llms-full.txt").write_text(text,encoding="utf-8")
print(len(text), "characters from", len(pages), "guides and", len(samples), "language examples")
subprocess.run(["node", "build-docs-index.mjs"], check=True)

