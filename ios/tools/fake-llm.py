#!/usr/bin/env python3
# Usage: python3 tools/fake-llm.py <port> <log.jsonl>  (listens on 127.0.0.1 only; stop it by its PID)
# Fake OpenAI-compatible chat endpoint for the iOS end-to-end run: takes the transcript between
# <transcript> tags, applies a few fixed fixes, logs each request (with whether a Bearer key came).
# A translation request (work package 4: the voice translation prompt says "翻译器") gets a
# fixed English translation for the test recording, else a generic English sentence.
import json, re, sys
from http.server import BaseHTTPRequestHandler, HTTPServer
FIXES = [("三分", "先锋"), ("威险性", "威胁性")]
# Latin words in the source (terms) are kept as written, as the translation check wants.
TRANSLATIONS = [("上学期", "So I also learned {terms} last semester.")]
LOG = sys.argv[2]
class H(BaseHTTPRequestHandler):
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}")
        user = next((m["content"] for m in body.get("messages", []) if m.get("role") == "user"), "")
        m = re.search(r"<transcript>(.*)</transcript>", user, re.S)
        text = m.group(1) if m else ""
        system = next((m["content"] for m in body.get("messages", []) if m.get("role") == "system"), "")
        if "翻译器" in system:
            terms = " ".join(re.findall(r"[A-Za-z][A-Za-z0-9.+#-]*", text)) or "it"
            text = next((t for k, t in TRANSLATIONS if k in text), "This is the translated sentence about {terms}.").format(terms=terms)
        for a, b in FIXES:
            text = text.replace(a, b)
        with open(LOG, "a") as f:
            f.write(json.dumps({"path": self.path, "model": body.get("model"), "auth": self.headers.get("Authorization"),
                                "user": user, "reply": text}, ensure_ascii=False) + "\n")
        out = json.dumps({"choices": [{"message": {"role": "assistant", "content": text}}]}).encode()
        self.send_response(200); self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(out))); self.end_headers(); self.wfile.write(out)
    def log_message(self, *a): pass
HTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
