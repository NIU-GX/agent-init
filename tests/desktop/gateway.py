"""仅在回环地址响应桌面回归的 HTTPS 请求，不转发流量。"""
import json
import re
import ssl
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from uuid import uuid4

from agents import AGENTS, PI_MODEL, catalog, install_command, skill_markdown


HOST = "token-matrix.com"


class Gateway(ThreadingHTTPServer):
    def __init__(self, directory, agent, port=443):
        import trustme

        ca = trustme.CA()
        self.cert = directory / "ca.pem"
        ca.cert_pem.write_to_path(self.cert)
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ca.issue_cert(HOST).configure_cert(tls)
        self.key = "desktop-ci-" + uuid4().hex
        self.agent = agent
        self.bin_dir = directory / "bin"
        self.entry = None
        self.answers = set()
        super().__init__(("127.0.0.1", port), Handler)
        self.socket = tls.wrap_socket(self.socket, server_side=True)

    def start(self):
        threading.Thread(target=self.serve_forever, daemon=True).start()


class Handler(BaseHTTPRequestHandler):
    def reply(self, data, mime="application/json", status=200):
        body = data.encode() if isinstance(data, str) else json.dumps(data).encode()
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def authorized(self):
        if self.path.startswith("/v1beta/models/"):
            return self.headers.get("x-goog-api-key") == self.server.key
        if self.path.startswith("/v1/messages") and self.headers.get("x-api-key") == self.server.key:
            return True
        return self.headers.get("Authorization") == "Bearer " + self.server.key

    def do_GET(self):
        if not self.authorized():
            self.reply({}, status=401)
        elif self.path == "/v1/models":
            self.reply(catalog(self.server.agent))
        elif self.path in ("/v1/setup/chatgpt", "/v1/setup/claude", "/v1/setup/gemini"):
            route = self.path.rsplit("/", 1)[1]
            data = skill_markdown("codex" if route == "chatgpt" else route)
            self.reply({"object": "sub2api.setup_skill", "platform": route, "data": data})
        else:
            self.reply({}, status=404)

    def do_POST(self):
        if not self.authorized():
            self.reply({}, status=401)
            return
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/v1/chat/completions" and body["model"] == PI_MODEL:
            self.pi(body)
        elif self.server.agent == "claude" and self.path.split("?")[0] == "/v1/messages" and body["model"] == AGENTS["claude"][2]:
            self.claude(body)
        elif self.server.agent == "codex" and self.path == "/v1/responses" and body.get("model") == PI_MODEL:
            self.codex(body)
        elif self.server.agent == "antigravity" and self.path.split("?")[0] == (
                "/v1beta/models/" + AGENTS[self.server.agent][2] + ":streamGenerateContent"):
            answer = self.challenge(body)
            data = {"candidates": [{"content": {"role": "model", "parts": [{"text": answer}]},
                                    "finishReason": "STOP", "index": 0}]}
            self.reply("data: " + json.dumps(data) + "\n\n", "text/event-stream")
        else:
            self.reply({}, status=404)

    def pi(self, body):
        delta = {"role": "assistant"}
        stop = "stop"
        if not body.get("tools"):
            delta["content"] = '{"candidate":1}'
        else:
            # 根据本次会话里实际完成的工具调用返回下一步，失败直接暴露给测试。
            calls = [call for msg in body["messages"] for call in msg.get("tool_calls", [])]
            previous = calls[-1]["function"]["name"] if calls else None
            result = body["messages"][-1]["content"]
            if previous is None and self.server.agent == "codex":
                name, args = "run_command", {"command": install_command("codex")}
            elif previous is None:
                name, args = "fetch_artifact", {}
            elif previous == "fetch_artifact":
                artifact = json.loads(result)
                source = Path(artifact["file"])
                assert source.is_absolute() and re.fullmatch("[a-f0-9]{64}|[a-f0-9]{128}", source.name)
                name = "run_command"
                args = {"command": install_command(self.server.agent, str(source), artifact["install"], self.server.bin_dir)}
            elif previous == "run_command":
                result = json.loads(result)
                if result["code"] == 0:
                    self.server.entry = json.loads(result["stdout"])
                    name, args = "connection_files", {}
                else:
                    print("安装命令失败", result["stderr"], flush=True)
                    name, args = "setup_failure", {"cause": "updateUnavailable"}
            elif previous == "connection_files":
                info = json.loads(result)
                assert info["drafts"]
                name, args = "verify_client", self.server.entry
            else:
                print("客户端验收失败", result, flush=True)
                name, args = "setup_failure", {"cause": "probeResponse"}
            print("Pi", name, flush=True)
            delta["tool_calls"] = [{"index": 0, "id": "call_" + uuid4().hex, "type": "function",
                                    "function": {"name": name, "arguments": json.dumps(args)}}]
            stop = "tool_calls"
        def chunk(value, finish):
            return json.dumps({"id": "ci", "object": "chat.completion.chunk", "created": 1,
                               "model": PI_MODEL, "choices": [{"index": 0, "delta": value, "finish_reason": finish}]})
        self.reply(f"data: {chunk(delta, None)}\n\ndata: {chunk({}, stop)}\n\ndata: [DONE]\n\n", "text/event-stream")

    def challenge(self, body):
        match = re.search(r"Reply with only ((?:OK|terminal)-[0-9a-f]+)", json.dumps(body))
        if not match:
            raise ValueError("请求缺少本次验收口令")
        self.server.answers.add(match[1])
        return match[1]

    def codex(self, body):
        answer = self.challenge(body["input"])
        part = {"type": "output_text", "text": answer, "annotations": []}
        item = {"id": "msg_ci", "type": "message", "role": "assistant", "content": [part], "status": "completed"}
        response = {"id": "resp_ci", "object": "response", "model": PI_MODEL, "created_at": 1,
                    "status": "completed", "output": [item], "usage": {"input_tokens": 10, "output_tokens": 8, "total_tokens": 18}}
        events = [
            ("response.created", {"response": {**response, "output": [], "status": "in_progress"}}),
            ("response.output_item.added", {"output_index": 0, "item": {**item, "content": [], "status": "in_progress"}}),
            ("response.content_part.added", {"output_index": 0, "content_index": 0, "item_id": item["id"], "part": {**part, "text": ""}}),
            ("response.output_text.delta", {"output_index": 0, "content_index": 0, "item_id": item["id"], "delta": answer}),
            ("response.output_item.done", {"output_index": 0, "item": item}),
            ("response.completed", {"response": response}),
        ]
        self.events(events)

    def claude(self, body):
        answer = self.challenge(body["messages"])
        usage = {"input_tokens": 10, "output_tokens": 8}
        msg = {"id": "msg_ci", "type": "message", "role": "assistant", "model": AGENTS[self.server.agent][2],
               "content": [], "stop_reason": None, "stop_sequence": None, "usage": usage}
        if not body.get("stream"):
            self.reply({**msg, "content": [{"type": "text", "text": answer}], "stop_reason": "end_turn"})
            return
        events = [
            ("message_start", {"message": msg}),
            ("content_block_start", {"index": 0, "content_block": {"type": "text", "text": ""}}),
            ("content_block_delta", {"index": 0, "delta": {"type": "text_delta", "text": answer}}),
            ("content_block_stop", {"index": 0}),
            ("message_delta", {"delta": {"stop_reason": "end_turn", "stop_sequence": None}, "usage": usage}),
            ("message_stop", {}),
        ]
        self.events(events)

    def events(self, events):
        self.reply("".join(f"event: {name}\ndata: {json.dumps(dict(type=name, **value))}\n\n"
                           for name, value in events), "text/event-stream")
