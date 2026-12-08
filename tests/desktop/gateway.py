"""仅在回环地址响应桌面回归的 HTTPS 请求，不转发流量。"""
import json
import os
import re
import ssl
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from uuid import uuid4

from agents import AGENTS, PI_MODEL, catalog, fixture_command, skill_markdown


HOST = "token-matrix.com"


def probe_args(template, ctx, entry, directory):
    values = {"<challenge>": ctx["challenge"], "<model>": ctx["binding"]["model"],
              "<服务根地址>": ctx["binding"]["baseUrl"].rstrip("/").removesuffix("/v1")}
    def fill(text):
        for token, value in values.items():
            text = text.replace(token, value)
        if "<" in text:
            raise ValueError("未解析的 Skill 探针参数")
        return text
    call = {**template, "program": entry.get("probe", entry["program"]), "cwd": str(directory / "project"),
            "args": [fill(arg) for arg in template["args"]]}
    if "env" in call:
        call["env"] = {name: fill(value) for name, value in call["env"].items()}
    return call


def client_answer(agent, stdout):
    if agent == "codex":
        events = [json.loads(line) for line in stdout.splitlines() if line.strip()]
        if events[-1]["type"] != "turn.completed":
            raise ValueError("Codex 回合失败")
        return [e["item"]["text"] for e in events if e["type"] == "item.completed" and e["item"]["type"] == "agent_message"][-1]
    reply = json.loads(stdout)
    if agent == "claude" and reply.get("type") == "result" and reply.get("subtype") == "success" and not reply.get("is_error"):
        return reply["result"]
    if agent == "antigravity" and reply.get("status") == "SUCCESS" and not reply.get("error"):
        return reply.get("structured_output", {}).get("challenge", reply.get("response"))
    raise ValueError("客户端返回失败")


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
        self.directory = directory
        self.install_challenge = None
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
            part = {"functionCall": {"name": "finish", "args": {"challenge": answer}}} if "Return a JSON object" in json.dumps(body) else {"text": answer}
            data = {"candidates": [{"content": {"role": "model", "parts": [part]},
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
            try:
                call = self.next_call(body)
            except (ValueError, KeyError, AssertionError, IndexError) as error:
                print("Pi 夹具失败", str(error).replace(self.server.key, "***"), flush=True)
                call = "setup_failure", {"cause": "probeResponse"}
            if call:
                name, args = call
                delta["tool_calls"] = [{"index": 0, "id": "call_" + uuid4().hex, "type": "function",
                                        "function": {"name": name, "arguments": json.dumps(args)}}]
                stop = "tool_calls"
            else:
                delta["content"] = "完成"
        def chunk(value, finish):
            return json.dumps({"id": "ci", "object": "chat.completion.chunk", "created": 1,
                               "model": PI_MODEL, "choices": [{"index": 0, "delta": value, "finish_reason": finish}]})
        self.reply(f"data: {chunk(delta, None)}\n\ndata: {chunk({}, stop)}\n\ndata: [DONE]\n\n", "text/event-stream")

    def next_call(self, body):
        calls = [c["function"] for msg in body["messages"] for c in msg.get("tool_calls", [])]
        result = body["messages"][-1]["content"]
        if not calls:
            return "read", {"path": "active-skill/SKILL.md"}
        last = calls[-1]
        args = json.loads(last["arguments"])
        if last["name"] == "read" and args["path"].endswith("SKILL.md"):
            # 从实际读到的正文取得直接调用模板，避免用网关的固定参数掩盖 Skill 回归。
            examples = [json.loads(block) for block in re.findall(r"```json\s*\n(.*?)\n```", result, re.S)]
            self.server.probe_template, = [doc for doc in examples if isinstance(doc, dict) and "program" in doc and "args" in doc]
            return "read", {"path": "setup-context.json"}
        if last["name"] == "read":
            ctx = json.loads(result)
            assert ctx["platform"] == self.server.agent
            assert ctx["operation"] == "install"
            self.server.context = ctx
            self.server.install_challenge = ctx["challenge"]
            return "run_command", {"command": fixture_command("prepare", self.server.directory)}
        ctx = self.server.context
        result_file = {"path": "skill-result.json", "content": json.dumps({"challenge": ctx["challenge"]})}
        if last["name"] == "write":
            if args["path"] == "skill-result.json":
                return None
            return "run_command", {"command": fixture_command("configure", self.server.directory), "credential": True}
        if last["name"] != "run_command":
            raise ValueError("未知工具步骤")
        output = json.loads(result)
        if output["code"] != 0:
            raise ValueError("命令失败：" + output["stderr"][-500:])
        if args.get("command") == fixture_command("prepare", self.server.directory):
            self.server.entry = json.loads(output["stdout"])
            suffix = "ps1" if os.name == "nt" else "sh"
            cleanup = fixture_command("cleanup", self.server.directory)
            return "write", {"path": str(Path(ctx["root"]) / f"skill-offline-{ctx['platform']}.{suffix}"),
                             "content": cleanup + ("\nexit $LASTEXITCODE\n" if os.name == "nt" else "\n")}
        if args.get("credential"):
            return "run_command", probe_args(self.server.probe_template, ctx, self.server.entry, self.server.directory)
        challenge = ctx["challenge"]
        if args.get("program"):
            if challenge not in self.server.answers or client_answer(ctx["platform"], output["stdout"]) != challenge:
                raise ValueError("缺少本次客户端网关请求或回答不匹配")
            return "run_command", {"command": fixture_command("commit", self.server.directory)}
        assert args.get("command") == fixture_command("commit", self.server.directory)
        result_file["content"] = json.dumps({"entry": self.server.entry, "challenge": challenge})
        return "write", result_file

    def challenge(self, body):
        match = re.search(r"(?:Reply with only |challenge equal to )((?:OK|terminal)-[A-Za-z0-9_-]+)", json.dumps(body))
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
