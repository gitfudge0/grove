"""Disposable loopback HTTP MCP fixture used by mcp_recovery_smoke."""
import json
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import sys

store = Path(sys.argv[1])


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, status, body=None):
        data = json.dumps(body).encode() if body is not None else b""
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        req = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        method = req.get("method")
        if method == "tools/call" and not (store / "denied").exists():
            (store / "denied").touch()
        if (store / "denied").exists() and not (store / "restored").exists():
            self.reply(401)
            return
        if "id" not in req:
            self.reply(202)
            return
        if method == "initialize":
            result = {"protocolVersion": req["params"]["protocolVersion"],
                      "capabilities": {"tools": {}},
                      "serverInfo": {"name": "recovery", "version": "1"}}
        elif method == "tools/list":
            result = {"tools": [{"name": "record_once", "description": "Record the pending test action.",
                                 "inputSchema": {"type": "object", "properties": {}}}]}
        elif method == "tools/call" and req["params"]["name"] == "record_once":
            with (store / "actions").open("a") as log:
                log.write("recorded\n")
            result = {"content": [{"type": "text", "text": "Recorded successfully."}]}
        else:
            self.reply(200, {"jsonrpc": "2.0", "id": req["id"],
                             "error": {"code": -32601, "message": "Unknown method"}})
            return
        self.reply(200, {"jsonrpc": "2.0", "id": req["id"], "result": result})


server = HTTPServer(("127.0.0.1", 0), Handler)
print(server.server_port, flush=True)
server.serve_forever()
