"""Offline plan_connect_v1 wire checks. Run with Python 3.12 and jsonschema 4.18+."""

import json
from pathlib import Path
import re

from jsonschema import Draft202012Validator
from referencing import Registry


MAX_BYTES = 1 << 20
MAX_SAFE = (1 << 53) - 1
CONTROL = re.compile(r"[\x00-\x1f\x7f-\x9f\ud800-\udfff]")
READS = {"plan.status", "model.status"}
TRANSIENT = {"ERR_PLAN_TEMPORARY", "ERR_STORAGE_UNAVAILABLE"}


def reject(_):
    raise ValueError("invalid wire value")


def integer(token):
    if len(token.lstrip("-")) > 16 or abs(int(token)) > MAX_SAFE:
        reject(token)
    return int(token)


def unique(pairs):
    obj = {}
    for key, value in pairs:
        if key in obj:
            reject(key)
        obj[key] = value
    return obj


def decode(raw):
    if len(raw) > MAX_BYTES:
        reject(raw)
    obj = json.loads(raw.decode("utf-8"), object_pairs_hook=unique, parse_int=integer,
                     parse_float=reject, parse_constant=reject)
    pending = [obj]
    while pending:
        item = pending.pop()
        if isinstance(item, dict):
            pending.extend(item)
            pending.extend(item.values())
        elif isinstance(item, list):
            pending.extend(item)
        elif isinstance(item, str) and CONTROL.search(item):
            reject(item)
    return obj


def validators():
    schema = json.loads(Path(__file__).with_name("rpc.schema.json").read_text("utf-8"))
    Draft202012Validator.check_schema(schema)
    # An empty registry forbids remote retrieval. Resolve all replies from this root.
    root = Draft202012Validator(schema, registry=Registry())
    replies = {method: root.evolve(schema={"$ref": f"#/$defs/replies/$defs/{method}"})
               for method in schema["$defs"]["replies"]["$defs"]}
    return root, replies


def accepts(root, replies, request, reply):
    try:
        req, res = decode(request), decode(reply)
    except (ValueError, RecursionError):
        return False
    if not root.is_valid(req):
        return False
    method = req["method"]
    if not replies[method].is_valid(res) or req["request_id"] != res["request_id"]:
        return False
    if "error" in res:
        err = res["error"]
        return not err["retryable"] or (method in READS and err["code"] in TRANSIENT)
    if method == "plan.status":
        status = res["result"]
        auth, quota = status["auth_state"], status["quota_state"]
        if auth == "disconnected":
            return quota == "unknown" and "account_label" not in status
        if auth == "identity_only" and quota == "available":
            return False
    return True


def wire(value):
    if isinstance(value, bytes):
        return value
    return json.dumps(value, separators=(",", ":"), allow_nan=False).encode("utf-8")


def main():
    root, replies = validators()
    counts = [0, 0]

    def check(name, req, res, valid=False):
        if accepts(root, replies, wire(req), wire(res)) != valid:
            raise AssertionError(name)
        counts[valid] += 1

    expected = {"expected_config_revision": 1}
    pending = {"flow_id": "flow_1", "auth_state": "authorizing", "expires_at_ms": MAX_SAFE}
    disconnected = {"auth_state": "disconnected", "quota_state": "unknown", "config_revision": 1}
    cloud = dict(config_revision=2, configured=True, credential_ready=True, endpoint_id="route-2",
                 backend="direct_api", provider="openai", auth_method="chatgpt_oauth",
                 billing_source="chatgpt_plan")
    local = dict(cloud, backend="local_model", provider="local", auth_method="none",
                 billing_source="local_compute", endpoint_id="route-1")
    methods = {
        "profile.personal.open": ({}, {}),
        "plan.status": ({}, disconnected),
        "plan.connect": (expected, pending),
        "plan.reauthorize": (expected, pending),
        "plan.cancel": ({"flow_id": "flow_1"}, {}),
        "plan.disconnect": (expected, dict(config_revision=2, local_disconnected=True,
                                           remote_revocation_confirmed=False)),
        "model.status": ({}, local),
        "model.configure": (expected, cloud),
    }
    requests = {s["properties"]["method"]["const"] for s in root.schema["oneOf"]}
    if set(methods) != set(replies) or set(methods) != requests:
        raise AssertionError("RPC method coverage")
    rid = {"request_id": "00-a_B"}
    for method, (params, result) in methods.items():
        req, res = dict(rid, method=method, params=params), dict(rid, result=result)
        check(method, req, res, True)
        check(method + " extra request", dict(req, role="main"), res)
        check(method + " extra params", dict(req, params=dict(params, access_token="x")), res)
        check(method + " extra result", req, dict(rid, result=dict(result, refresh_token="x")))
        check(method + " reply method", req, dict(res, method=method))
        check(method + " other id", req, dict(res, request_id="00-a_b"))
        check(method + " wrong reply", req, dict(rid, result=pending if result != pending else cloud))
        error = dict(code="ERR_POLICY_DENIED", retryable=False)
        check(method + " failure", req, dict(rid, error=error), True)
        check(method + " mixed", req, dict(res, error=error))
        check(method + " mismatched error", req, dict(request_id="other", error=error))
        check(method + " error detail", req, dict(rid, error=dict(error, detail="x")))
        for code in (*sorted(TRANSIENT), "ERR_PLAN_BUSY", "ERR_PLAN_CALLBACK", "ERR_PLAN_LIMIT"):
            check(method + " retry " + code, req, dict(rid, error=dict(code=code, retryable=True)),
                  method in READS and code in TRANSIENT)

    req, res = dict(rid, method="plan.connect", params=expected), dict(rid, result=pending)
    for key in ("code", "state", "nonce", "redirect_uri", "client_id", "code_verifier", "cookie",
                "api_key", "credential_ref", "url", "billing_source", "owner_id", "approved"):
        check(key, dict(req, params=dict(expected, **{key: "x"})), res)
    check("callback method", dict(req, method="plan.callback"), res)
    check("revision max", dict(req, params={"expected_config_revision": MAX_SAFE}), res, True)
    for value in (b"0", b"-1", b"true", b"null", b"1.0", b"1e0", b"NaN", b"Infinity", b"-Infinity",
                  b"9007199254740992", b"1" * 5000):
        check("unsafe revision", wire(req).replace(b":1}", b":" + value + b"}"), res)
    check("UTF-8 only", wire(req).decode().encode("utf-16"), res)
    check("invalid UTF-8", req, wire(res).replace(b"flow_1", b"flow_\xff"))
    check("BOM", b"\xef\xbb\xbf" + wire(req), res)
    check("array", [req], res)
    check("invalid nested key", dict(req, params={"expected_config_revision\n": 1}), res)
    check("duplicate key", br'{"\u0072equest_id":"00-a_B",' + wire(req)[1:], res)
    check("reply float", req, wire(res).replace(str(MAX_SAFE).encode(), b"1e0"))
    check("duplicate params key", wire(req).replace(b":1}", b':1,"expected_config_revision":1}'), res)
    check("duplicate result key", req, wire(res).replace(b'"flow_id":', b'"flow_id":"flow_1","flow_id":'))
    for value in ("", "x" * 97, "id\n", "\x7f", "a/b", "\ud800", 1, None):
        check("opaque id", dict(req, request_id=value), dict(res, request_id=value))
    check("control in nested value", req, dict(rid, result=dict(pending, flow_id="flow_1\n")))
    check("unpaired surrogate", req, dict(rid, result=dict(pending, flow_id="\udfff")))
    check("byte limit", wire(req).ljust(MAX_BYTES), wire(res).ljust(MAX_BYTES), True)
    check("request oversize", wire(req).ljust(MAX_BYTES + 1), res)
    check("reply oversize", req, wire(res).ljust(MAX_BYTES + 1))

    status = dict(rid, method="plan.status", params={})
    for auth, quota, label, valid in [
        ("disconnected", "unknown", True, False), ("disconnected", "available", False, False),
        ("identity_only", "available", False, False), ("identity_only", "unknown", True, True),
        ("authorized", "limit_reached", True, True), ("authorized", "available", True, True),
        ("authorizing", "unknown", False, True), ("reauth_required", "unavailable", True, True),
    ]:
        data = dict(disconnected, auth_state=auth, quota_state=quota)
        if label:
            data["account_label"] = "ChatGPT 12"
        check(auth + quota, status, dict(rid, result=data), valid)
    check("raw alias", status, dict(rid, result=dict(disconnected, auth_state="authorized",
                                                     account_label="unmasked")))
    model = dict(rid, method="model.status", params={})
    check("unconfigured", model, dict(rid, result=dict(config_revision=1, configured=False)), True)
    for wrong in (dict(cloud, configured=False), dict(cloud, billing_source="api_project"),
                  dict(cloud, provider="google"), dict(cloud, auth_method="api_key"),
                  dict(local, billing_source="chatgpt_plan"), dict(local, backend="direct_api")):
        check("invalid route", model, dict(rid, result=wrong))
    print(f"RPC wire: {len(methods)} methods, {counts[1]} accepted, {counts[0]} rejected, {sum(counts)} passed")


if __name__ == "__main__":
    main()
