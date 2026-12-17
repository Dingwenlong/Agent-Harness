"""离线验证桌面端模型流、路由与审计投影，不打开网络连接。"""

from __future__ import annotations

import json
from itertools import product
from pathlib import Path
from typing import Any


FIXTURES = Path(__file__).with_name("gateway-fixtures.json")
SAFE_MAX = 2**53 - 1
SYNC, LOCAL = "sync_to_platform", "local_only"
CHANNEL = ("mode", "backend", "provider", "auth_method", "billing_source")
ALLOWED = {
    ("personal", "direct_api", "openai", "chatgpt_oauth", "chatgpt_plan"),
    ("personal", "direct_api", "openai", "api_key", "api_project"),
    ("personal", "direct_api", "google", "api_key", "api_project"),
    ("personal", "direct_api", "openai_compatible", "api_key", "api_project"),
    ("personal", "local_model", "local", "none", "local_compute"),
    ("enterprise", "local_model", "local", "none", "local_compute"),
    ("enterprise", "enterprise_gateway", "enterprise_managed", "enterprise_sso", "enterprise"),
}
BINDING_FIELDS = {*CHANNEL, "owner_id", "session_epoch", "config_revision", "endpoint_id"}
GRANT_TARGET = ("endpoint_id", "backend", "provider", "auth_method", "billing_source", "config_revision")
PLAN_ERRORS = {
    "ERR_PLAN_CONSENT_REQUIRED", "ERR_PLAN_REAUTH_REQUIRED",
    "ERR_PLAN_UNAVAILABLE", "ERR_PLAN_LIMIT",
}
ERRORS = {
    *PLAN_ERRORS, "ERR_MODEL_CAPABILITY",
    "ERR_MODEL_NOT_CONFIGURED", "ERR_CREDENTIAL_REQUIRED",
    "ERR_SCOPE_INVALID", "ERR_POLICY_DENIED", "ERR_POLICY_CHANGED",
    "ERR_LOCAL_MODEL_REQUIRED", "ERR_MODEL_CONFIG", "ERR_AUTH_REQUIRED",
    "ERR_MODEL_LIMIT", "ERR_MODEL_TIMEOUT", "ERR_MODEL_UNAVAILABLE",
    "ERR_MODEL_PROTOCOL", "ERR_MODEL_INTERRUPTED", "ERR_CANCELLED",
}
NO_TOOLS = {
    "compression", "summary", "dialectic", "skill_draft", "correction_analysis",
    "task_review", "critical_decision",
}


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


def valid_binding(binding: dict) -> bool:
    return (
        set(binding) == BINDING_FIELDS
        and all(string(binding[k]) for k in (*CHANNEL, "owner_id", "endpoint_id"))
        and uint(binding["session_epoch"], 1)
        and uint(binding["config_revision"], 1)
    )


def channel(binding: dict) -> tuple:
    return tuple(binding[k] for k in CHANNEL)


def allowed(binding: dict) -> bool:
    return valid_binding(binding) and channel(binding) in ALLOWED


def check_matrix(profiles: dict) -> None:
    """使用夹具列出的完整目标作为预期集合，枚举全部独立维度。"""
    expected = {channel(p["route"]) for p in profiles.values()}
    require(len(profiles) == len(expected) == 7, "缺少通道或重复配置")
    domains = [set(values) for values in zip(*expected)]
    require([len(values) for values in domains] == [2, 3, 5, 4, 4])
    base = profiles["personal_direct"]["route"]
    count = 0
    for selection in product(*domains):
        test = base | dict(zip(CHANNEL, selection))
        require(allowed(test) == (selection in expected), "通道矩阵不匹配")
        count += 1
    print(f"channel_matrix  {count} checked, {len(expected)} allowed")


def validate_sample(req: dict) -> None:
    """只验证本组样本所用的请求与 Schema 子集。"""
    require(all(string(req[k]) for k in (
        "request_id", "task_id", "session_id", "turn_id", "model_alias"
    )))
    require(uint(req["step"], 1, 2**32 - 1))
    require(uint(req["max_output_tokens"], 1, 2**32 - 1))
    require(uint(req["deadline_ms"], 1))
    require(req["purpose"] in NO_TOOLS | {
        "chief_plan", "space_reasoning", "sub_execution", "task_testing", "task_repair",
    })
    scope = req["scope"]
    binding = req["route"]
    require(allowed(binding))
    require(binding["owner_id"] == scope["owner_id"])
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


def select_backend(data: dict, req: dict, profile: dict) -> str:
    """使用受信配置独立检查候选绑定。所有覆盖字段只用于模拟状态变化。"""
    frozen = profile["route"]
    active = frozen | data.get("active", {})
    candidate = frozen | data.get("binding", {})
    mode = active["mode"]
    owner = active["owner_id"]
    sources = data.get("sources", {"w1": SYNC})
    privacy = data.get("privacy_mode", req["scope"]["privacy_mode"])
    purpose = data.get("purpose", req["purpose"])
    if not valid_binding(candidate) or not valid_binding(active):
        return "ERR_SCOPE_INVALID"
    if (not data.get("scope_valid", True) or not sources or not all(map(string, sources))
            or privacy not in {SYNC, LOCAL} or set(sources.values()) - {SYNC, LOCAL}
            or data.get("scope_owner", frozen["owner_id"]) != owner
            or candidate["owner_id"] != owner or candidate["mode"] != mode):
        return "ERR_SCOPE_INVALID"
    if mode == "enterprise" and not data.get("login_valid", profile["login_valid"]):
        return "ERR_AUTH_REQUIRED"
    if (not data.get("revision_matches", True)
            or candidate["session_epoch"] != active["session_epoch"]
            or candidate["config_revision"] != active["config_revision"]):
        return "ERR_POLICY_CHANGED"
    if not data.get("authorized", True):
        return "ERR_POLICY_DENIED"
    local_only = privacy == LOCAL or LOCAL in sources.values()
    if not data.get("configured", True):
        return "ERR_LOCAL_MODEL_REQUIRED" if local_only else "ERR_MODEL_NOT_CONFIGURED"
    confirmed = profile["target"]
    if (confirmed | data.get("resolved", {})) != confirmed:
        return "ERR_POLICY_CHANGED"
    backend = candidate["backend"]
    if candidate != frozen or not allowed(candidate):
        return "ERR_POLICY_DENIED"
    if active != frozen or not allowed(active):
        return "ERR_POLICY_CHANGED"
    if local_only and backend != "local_model":
        return "ERR_LOCAL_MODEL_REQUIRED"
    if backend == "local_model" and not data.get("trusted_local", profile["trusted_local"]):
        return "ERR_LOCAL_MODEL_REQUIRED"
    if not data.get("mapping_valid", True):
        return "ERR_MODEL_CONFIG"
    if not data.get("endpoint_authorized", True):
        return "ERR_POLICY_DENIED"
    if backend == "direct_api":
        spaces = data.get("confirmed_spaces", profile["confirmed_spaces"])
        if spaces != sorted(sources):
            return "ERR_POLICY_DENIED"
    # 完整来源确认与每个空间对本端点、认证、计费及配置修订的授权分别验证。
    grants = data.get("grants", profile["grants"])
    grant_target = [candidate[k] for k in GRANT_TARGET]
    for space in sources:
        if [owner, space, purpose, *grant_target] not in grants:
            return "ERR_POLICY_DENIED"
    if not data.get("capability_supported", True):
        return "ERR_MODEL_CAPABILITY"
    if candidate["auth_method"] == "chatgpt_oauth":
        if data.get("requires_remote_token_cap", False):
            return "ERR_MODEL_CAPABILITY"
        auth = data.get("auth_state", profile["auth_state"])
        quota = data.get("quota_state", profile["quota_state"])
        if auth == "reauth_required":
            return "ERR_PLAN_REAUTH_REQUIRED"
        if auth != "authorized":
            return "ERR_PLAN_CONSENT_REQUIRED"
        if quota == "limit_reached":
            return "ERR_PLAN_LIMIT"
        if quota not in {"available", "unknown"}:
            return "ERR_PLAN_UNAVAILABLE"
    elif candidate["auth_method"] == "api_key":
        if not data.get("key_present", profile["key_present"]):
            return "ERR_CREDENTIAL_REQUIRED"
    return backend


def route(data: dict, req: dict, profiles: dict) -> dict:
    profile = profiles[data["profile"]]
    result = select_backend(data, req, profile)
    error = result if result in ERRORS else None
    return {
        "route": "blocked" if error else result,
        "code": error,
        "billing_source": None if error else profile["route"]["billing_source"],
        "gateway_sends": int(result == "enterprise_gateway"),
        "direct_sends": int(result == "direct_api"),
    }


def reuse(data: dict, req: dict, profiles: dict) -> dict:
    """允许复用还须满足业务输入一致性，夹具固定输入，只变更路由维度。"""
    profile = profiles[data["profile"]]
    original = profile["route"]
    previous = original | data["previous"]
    unchanged = allowed(previous) and previous == original
    approved = unchanged and select_backend(data, req, profile) == original["backend"]
    return {"cache_hit": approved, "retry_allowed": approved and data["nothing_sent"]}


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
            require(code not in PLAN_ERRORS or req["route"]["billing_source"] == "chatgpt_plan")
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


def stream(case: dict, req: dict, profiles: dict) -> dict:
    profile = profiles[case.get("profile", "personal_direct")]
    request = req | {"route": profile["route"]}
    try:
        result = consume(case["events"], request)
        if not result["code"]:
            backend = select_backend(case.get("terminal_check", {}), request, profile)
            if backend in ERRORS:
                return {"code": backend, "tool_call_ids": []}
        return result
    except (ValueError, KeyError, TypeError):
        return {"code": "ERR_MODEL_PROTOCOL", "tool_call_ids": []}


def audit(data: dict, profiles: dict) -> dict:
    original = profiles[data["profile"]]
    active = profiles[data.get("send_profile", data["profile"])]
    owner = original["route"]["owner_id"]
    enqueue = (
        original["route"]["mode"] == "enterprise"
        and data.get("event_owner", owner) == owner
        and data["privacy_at_enqueue"] == SYNC
        and data["audit_allowed"]
    )
    send = (
        enqueue and data["privacy_at_send"] == SYNC
        and active["route"]["mode"] == "enterprise"
        and data.get("send_owner", active["route"]["owner_id"]) == owner
        and data.get("login_valid", active["login_valid"])
        and data.get("audit_still_allowed", True)
        and data.get("destination_valid", True)
    )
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
        if record.get("error_code") in ERRORS - PLAN_ERRORS:
            payload["error_code"] = record["error_code"]
    return {"enqueue": enqueue, "send": send, "payload": payload}


def main() -> None:
    suite = parse_object(FIXTURES.read_text(encoding="utf-8"))
    require(suite["version"] == 3, "未支持的向量版本")
    profiles = suite["route_profiles"]
    check_matrix(profiles)
    for profile in profiles.values():
        require(allowed(profile["route"]))
        require(profile["target"]["provider"] == profile["route"]["provider"])
        require(set(profile["target"]) == {"provider", "service", "model"})
        require(all(map(string, profile["target"].values())))
    require(suite["request"]["route"] == profiles["personal_direct"]["route"])
    req = suite["request"]
    validate_sample(req)
    for purpose in ("task_review", "critical_decision"):
        validate_sample(req | {"purpose": purpose, "tools": []})
        try:
            validate_sample(req | {"purpose": purpose})
        except ValueError:
            pass
        else:
            raise AssertionError(f"{purpose} must reject tools")
    for purpose in ("task_testing", "task_repair"):
        validate_sample(req | {"purpose": purpose})
    seen = set()
    for group, evaluate in (
        ("route_cases", lambda case: route(case["input"], req, profiles)),
        ("reuse_cases", lambda case: reuse(case["input"], req, profiles)),
        ("stream_cases", lambda case: stream(case, req, profiles)),
        ("audit_cases", lambda case: audit(case["input"], profiles)),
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
