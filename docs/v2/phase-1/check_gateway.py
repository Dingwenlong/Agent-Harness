"""离线验证桌面端模型流、路由与审计投影，不打开网络连接。"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any


FIXTURES = Path(__file__).with_name("gateway-fixtures.json")
SAFE_MAX = 2**53 - 1
SYNC, LOCAL = "sync_to_platform", "local_only"
ERRORS = {
    "ERR_SCOPE_INVALID", "ERR_POLICY_DENIED", "ERR_POLICY_CHANGED",
    "ERR_LOCAL_MODEL_REQUIRED", "ERR_MODEL_CONFIG", "ERR_AUTH_REQUIRED",
    "ERR_MODEL_LIMIT", "ERR_MODEL_TIMEOUT", "ERR_MODEL_UNAVAILABLE",
    "ERR_MODEL_PROTOCOL", "ERR_MODEL_INTERRUPTED", "ERR_CANCELLED",
}
NO_TOOLS = {"compression", "summary", "dialectic", "skill_draft", "correction_analysis"}


def require(condition: Any, message: str = "契约不匹配") -> None:
    if not condition:
        raise ValueError(message)


def uint(value: Any, minimum: int = 0, maximum: int = SAFE_MAX) -> bool:
    return type(value) is int and minimum <= value <= maximum


def string(value: Any) -> bool:
    return isinstance(value, str) and bool(value.strip())


def unique_object(pairs: list[tuple[str, Any]]) -> dict:
    obj = dict(pairs)
    require(len(obj) == len(pairs), "重复 JSON 键")
    return obj


def reject_constant(_: str) -> None:
    raise ValueError("非法数值")


def parse_object(raw: str) -> dict:
    obj = json.loads(raw, object_pairs_hook=unique_object, parse_constant=reject_constant)
    require(isinstance(obj, dict), "必须是 JSON 对象")
    return obj


def validate_sample(req: dict) -> None:
    """只验证本组样本所用的请求与 Schema 子集。"""
    require(all(string(req[k]) for k in (
        "request_id", "task_id", "session_id", "turn_id", "model_alias"
    )))
    require(uint(req["step"], 1, 2**32 - 1))
    require(uint(req["max_output_tokens"], 1, 2**32 - 1))
    require(uint(req["deadline_ms"], 1))
    require(req["purpose"] in NO_TOOLS | {"chief_plan", "space_reasoning", "sub_execution"})
    scope = req["scope"]
    require(string(scope["owner_id"]) and uint(scope["policy_revision"], 1))
    require(scope["privacy_mode"] in {SYNC, LOCAL} and scope["source_refs"])
    require({r["space_id"] for r in scope["source_refs"]} == set(scope["source_spaces"]))
    for ref in scope["source_refs"]:
        require(string(ref["space_id"]) and string(ref["resource_ref"]))
        require(uint(ref["revision"], 1) and uint(ref["policy_revision"], 1))
    require(req["messages"] and isinstance(req["tools"], list))
    for message in req["messages"]:
        require(message["role"] in {"system", "user", "assistant", "tool"})
        require(isinstance(message["content"], str) and isinstance(message["tool_calls"], list))
        require(message["role"] == "assistant" or not message["tool_calls"])
        require((message["role"] == "tool") == ("tool_call_id" in message))
    require(not req["tools"] or req["purpose"] not in NO_TOOLS)
    require(len({t["name"] for t in req["tools"]}) == len(req["tools"]))
    for tool in req["tools"]:
        require(all(string(tool[k]) for k in ("name", "version", "description")))
        schema = parse_object(tool["input_schema_json"])
        require(schema["type"] == "object" and schema["additionalProperties"] is False)
        require(all(s["type"] == "integer" for s in schema["properties"].values()))


def route(data: dict, req: dict) -> dict:
    modes = data["source_modes"]
    destination = "blocked"
    error = None
    if not data["scope_valid"] or not modes or set(modes) - {SYNC, LOCAL}:
        error = "ERR_SCOPE_INVALID"
    elif not data["revision_matches"]:
        error = "ERR_POLICY_CHANGED"
    elif not data["authorized"]:
        error = "ERR_POLICY_DENIED"
    elif LOCAL in modes or req["scope"]["privacy_mode"] == LOCAL:
        if data["trusted_local"]:
            destination = "local"
        else:
            error = "ERR_LOCAL_MODEL_REQUIRED"
    elif not data["gateway_configured"]:
        error = "ERR_MODEL_CONFIG"
    elif not data["login_valid"]:
        error = "ERR_AUTH_REQUIRED"
    else:
        destination = "gateway"
    return {"route": destination, "code": error, "gateway_sends": int(destination == "gateway")}


def validate_call(call: dict, schemas: dict) -> None:
    require(set(call) == {"tool_call_id", "name", "arguments_json"})
    require(string(call["tool_call_id"]) and string(call["name"]))
    raw = call["arguments_json"]
    require(isinstance(raw, str) and len(raw.encode("utf-8")) <= 128 * 1024)
    arguments = parse_object(raw)
    schema = schemas[call["name"]]
    require(set(schema["required"]) <= set(arguments) <= set(schema["properties"]))
    for name, value in arguments.items():
        spec = schema["properties"][name]
        require(type(value) is int and spec["minimum"] <= value <= spec["maximum"])


def consume(events: list, req: dict) -> dict:
    """只在整个响应流校验通过后输出待认领 ID，不调用工具或提交任务。"""
    schemas = {t["name"]: parse_object(t["input_schema_json"]) for t in req["tools"]}
    pending: dict[int, str] = {}
    ready: dict[int, str] = {}
    started = used = has_text = False
    terminal = code = attempt = None
    for seq, row in enumerate(events, 1):
        require(terminal is None)
        require(set(row) == {"request_id", "attempt_id", "seq", "event"})
        if seq == 1:
            attempt = row["attempt_id"]
            require(string(attempt))
        require(uint(row["seq"], 1) and row["seq"] == seq)
        require(row["request_id"] == req["request_id"] and row["attempt_id"] == attempt)
        event = row["event"]
        tag = event["type"]
        if tag == "started":
            require(seq == 1 and set(event) == {"type"})
            started = True
        elif tag == "failed":
            require(set(event) == {"type", "code"} and event["code"] in ERRORS)
            terminal, code = tag, event["code"]
        else:
            require(started)
            if tag == "text_delta":
                require(set(event) == {"type", "text"})
                require(isinstance(event["text"], str) and event["text"])
                has_text |= string(event["text"])
            elif tag == "usage":
                require(not used and set(event) == {"type", "input_tokens", "output_tokens"})
                require(uint(event["input_tokens"]) and uint(event["output_tokens"]))
                used = True
            elif tag in {"tool_call_delta", "tool_call_ready"}:
                index = event["index"]
                require(uint(index, 0, 31) and index not in ready)
                if tag == "tool_call_delta":
                    require(set(event) == {"type", "index", "fragment"})
                    require(isinstance(event["fragment"], str))
                    pending[index] = pending.get(index, "") + event["fragment"]
                    require(len(pending[index].encode("utf-8")) <= 128 * 1024)
                else:
                    require(set(event) == {"type", "index", "call"})
                    call = event["call"]
                    validate_call(call, schemas)
                    require(call["tool_call_id"] not in ready.values())
                    require(pending.pop(index, call["arguments_json"]) == call["arguments_json"])
                    ready[index] = call["tool_call_id"]
            elif tag == "finished":
                require(set(event) == {"type", "finish_reason"} and not pending)
                terminal = event["finish_reason"]
                if terminal == "stop":
                    require(has_text and not ready)
                else:
                    require(terminal == "tool_calls" and ready)
                    require(set(ready) == set(range(len(ready))))
            else:
                raise ValueError("未知流事件")
    if terminal is None:
        code = "ERR_MODEL_INTERRUPTED"
    ids = [] if code else [ready[i] for i in sorted(ready)]
    return {"code": code, "tool_call_ids": ids}


def stream(events: list, req: dict) -> dict:
    try:
        return consume(events, req)
    except (ValueError, KeyError, TypeError):
        return {"code": "ERR_MODEL_PROTOCOL", "tool_call_ids": []}


def audit(data: dict) -> dict:
    enqueue = data["privacy_at_enqueue"] == SYNC
    send = enqueue and data["privacy_at_send"] == SYNC
    payload = None
    if send:
        record = data["record"]
        require(string(record["event_id"]))
        require(record["tool_category"] in {
            "model", "file", "ptc", "dispatch", "consult", "skill", "other"
        })
        require(record["decision"] in {"allow", "ask", "deny"})
        ms = record["duration_ms"]
        require(uint(ms))
        bucket = ("lt_100ms" if ms < 100 else "ms_100_999" if ms < 1000
                  else "s_1_9" if ms < 10000 else "ge_10s")
        payload = {k: record[k] for k in ("event_id", "tool_category", "decision")}
        payload["duration_bucket"] = bucket
        if record.get("error_code") in ERRORS:
            payload["error_code"] = record["error_code"]
    return {"enqueue": enqueue, "send": send, "payload": payload}


def main() -> None:
    suite = parse_object(FIXTURES.read_text(encoding="utf-8"))
    require(suite["version"] == 1, "未支持的向量版本")
    req = suite["request"]
    validate_sample(req)
    seen = set()
    for group, evaluate in (
        ("route_cases", lambda case: route(case["input"], req)),
        ("stream_cases", lambda case: stream(case["events"], req)),
        ("audit_cases", lambda case: audit(case["input"])),
    ):
        cases = suite[group]
        require(cases, f"{group} 缺少测试向量")
        for case in cases:
            key = case["id"]
            require(string(key) and key not in seen, f"测试编号重复 {key}")
            seen.add(key)
            actual = evaluate(case)
            require(actual == case["expected"], f"{key} 输出与契约不符")
        print(f"{group}  {len(cases)} passed")
    print(f"gateway  {len(seen)} passed")


if __name__ == "__main__":
    main()
