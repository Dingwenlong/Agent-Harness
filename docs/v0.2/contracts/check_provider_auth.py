"""Offline contract examples. No real sign-in, token parsing, credentials or network calls."""
import json
import unittest
from copy import deepcopy
from dataclasses import dataclass, replace

from check_gateway import FIXTURES, LOCAL, parse_object, select_backend, validate_sample

SUITE = parse_object(FIXTURES.read_text(encoding="utf-8"))
PROFILES = SUITE["route_profiles"]
PLAN_SCOPE = "chatgpt.tokens.use.direct"
INITIAL = "dynamic_agent_client"
ISSUER = "https://auth.openai.com"


@dataclass(frozen=True)
class Flow:
    # Synthetic labels stand in for per-attempt random parameters and trusted context.
    flow_id: str = "flow-a"
    instance: str = "instance-a"
    state: str = "state-1"
    nonce: str = "nonce-1"
    owner: str = "personal-a"
    epoch: int = 1
    revision: int = 1
    deadline: int = 60
    registration: str = ""
    subject: str = ""


@dataclass(frozen=True)
class Validation:
    # Assertions supplied by a separate, trusted ID-token verifier in production.
    signature_verified: bool = True
    issuer: str = ISSUER
    audience: str = "issued-1"
    subject: str = "account-a"
    valid_until: int = 300
    nonce: str = "nonce-1"
    scopes: tuple = ("openid", "profile", "email", "offline_access", "resource.invoke", PLAN_SCOPE)


class Attempt:
    """One pending authorization, with the network exchange replaced by claims."""
    def __init__(self, flow):
        self.flow = flow
        self.closed = False
        self.exchanges = 0

    def finish(self, query, verified, current, now=10, *, at_commit=None, confirmed=True):
        if self.closed:
            raise ValueError("stale attempt")
        self.closed = True
        flow = self.flow
        if current != (flow.owner, flow.epoch, flow.revision) or now >= flow.deadline:
            raise ValueError("stale binding")
        params = dict(query)
        if len(params) != len(query) or params.get("state") != flow.state:
            raise ValueError("invalid callback")
        if "error" in params or not params.get("code"):
            raise ValueError("no authorization")
        issued = params.get("client_id", flow.registration)
        if not issued or issued == INITIAL or (flow.registration and issued != flow.registration):
            raise ValueError("registration mismatch")
        self.exchanges += 1
        if (not verified.signature_verified or verified.issuer != ISSUER
                or verified.audience != issued or verified.nonce != flow.nonce
                or verified.valid_until <= now or not verified.subject
                or (flow.subject and verified.subject != flow.subject)):
            raise ValueError("invalid identity")
        # The one-use callback alone does not entitle a late exchange to replace a registration.
        latest, commit_time = at_commit if at_commit is not None else (flow, now)
        if latest != flow or commit_time >= flow.deadline or not confirmed:
            raise ValueError("superseded or unconfirmed")
        # Only scopes returned by the exchange count, never callback or requested scopes.
        return "authorized" if PLAN_SCOPE in verified.scopes else "identity_only"


class Grant:
    """Opaque session markers only. No client or token secrets are materialized."""
    def __init__(self):
        self.identity = ("personal-a", "account-a", "issued-1")
        self.state = "authorized"
        self.revision = 3
        self.generation = 1
        self.quota = "unknown"

    def snapshot(self):
        return (self.identity, self.revision, self.generation)

    def refresh(self, expected, *, result="ok"):
        if expected != self.snapshot() or self.state != "authorized":
            return False
        if result == "temporary":
            return False
        if result not in ("ok", "revoked", "scope_lost"):
            raise ValueError("unrecognized refresh outcome")
        self.generation += 1
        if result != "ok":
            self.state = "identity_only" if result == "scope_lost" else "reauth_required"
            self.revision += 1
            return False
        return True

    def disconnect(self, confirmed):
        self.revision += 1
        self.generation += 1
        self.state = "disconnected"
        return {"config_revision": self.revision, "local_disconnected": True,
                "remote_revocation_confirmed": confirmed}


def project(name, *, privacy=None, binding=None, hard_remote_cap=False, **signals):
    """Only first-turn text + function-schema projection. No credential values."""
    profile = PROFILES[name]
    route = profile["route"]
    req = deepcopy(SUITE["request"])
    req["route"] = route
    if privacy:
        req["scope"]["privacy_mode"] = privacy
    data = dict(signals, binding=binding or {}, scope_owner=req["scope"]["owner_id"],
                requires_remote_token_cap=hard_remote_cap)
    decision = select_backend(data, req, profile)
    if decision != "direct_api":
        raise ValueError(decision)
    validate_sample(req)
    model = profile["target"]["model"]
    declarations = [{"name": tool["name"], "description": tool["description"],
                     "parameters": parse_object(tool["input_schema_json"])}
                    for tool in req["tools"]]
    messages = req["messages"]
    if any(m["role"] != "user" or m["tool_calls"] for m in messages):
        raise ValueError("outside fixture subset")
    if name == "chatgpt_plan":
        return ("POST", "https://api.openai.com/v1/responses", "Authorization",
                {"model": model, "store": False, "stream": True,
                 "input": [{"role": "user", "content": m["content"]} for m in messages],
                 "tools": [{"type": "namespace", "name": "harness",
                            "description": "Local tools",
                            "tools": [dict(d, type="function") for d in declarations]}]})
    if name == "google_key":
        return ("POST", "https://generativelanguage.googleapis.com/v1beta/models/"
                + model + ":streamGenerateContent?alt=sse", "x-goog-api-key",
                {"contents": [{"role": "user", "parts": [{"text": m["content"]}]}
                              for m in messages],
                 "generationConfig": {"maxOutputTokens": req["max_output_tokens"]},
                 "tools": [{"functionDeclarations": declarations}]})
    raise ValueError("outside fixture subset")


class RecoveryBook:
    """One explicitly authorized attempt. A real client records consumption in its local transaction."""
    def __init__(self):
        self.used = set()

    def attempt(self, original, current, *, reason, confirmed, background=False, unresolved=False):
        if (not confirmed or background or unresolved or original != current
                or reason not in ("limit_reached", "usage_unavailable")):
            raise ValueError("blocked")
        op = (current["route"]["owner_id"], current["space_id"], current["task_id"],
              current["operation_id"])
        if op in self.used:
            raise ValueError("duplicate")
        profile = PROFILES["chatgpt_plan"]
        # Rerun all non-quota gates for this one attempt, without mutating shared quota state.
        result = select_backend({
            "binding": current["route"], "sources": {current["space_id"]: current["privacy"]},
            "purpose": current["purpose"], "auth_state": current["auth_state"],
        }, SUITE["request"], profile)
        if result != "direct_api":
            raise ValueError(result)
        self.used.add(op)
        return current["request_id"]


class PlanAuthorization(unittest.TestCase):
    def setUp(self):
        self.flow = Flow()
        self.claims = Validation()
        self.active = (self.flow.owner, self.flow.epoch, self.flow.revision)
        self.callback = [("state", self.flow.state), ("code", "fixture"),
                         ("client_id", self.claims.audience)]

    def test_callback_and_exchange_are_single_use(self):
        attempt = Attempt(self.flow)
        self.assertEqual(attempt.finish(self.callback, self.claims, self.active), "authorized")
        with self.assertRaises(ValueError):
            attempt.finish(self.callback, self.claims, self.active)
        self.assertEqual(attempt.exchanges, 1)

    def test_bad_or_cancelled_callback_never_exchanges(self):
        pairs = self.callback
        for bad in (pairs[:-1], pairs[1:], pairs + [("state", "other")],
                    [("state", "other"), *pairs[1:]], pairs + [("error", "access_denied")],
                    pairs[:-1] + [("client_id", INITIAL)], [pairs[0], ("error", "access_denied")]):
            attempt = Attempt(self.flow)
            with self.assertRaises(ValueError):
                attempt.finish(bad, self.claims, self.active)
            self.assertEqual(attempt.exchanges, 0)

    def test_switch_rotation_timeout_and_late_result(self):
        for active, now in [(("other", 1, 1), 10), (("personal-a", 2, 1), 10),
                            (("personal-a", 1, 2), 10), (self.active, 60)]:
            attempt = Attempt(self.flow)
            with self.assertRaises(ValueError):
                attempt.finish(self.callback, self.claims, active, now)
            self.assertEqual(attempt.exchanges, 0)
        cancelled = Attempt(self.flow)
        cancelled.closed = True
        with self.assertRaises(ValueError):
            cancelled.finish(self.callback, self.claims, self.active)

    def test_identity_only_cannot_infer(self):
        result = Attempt(self.flow).finish(self.callback + [("scope", PLAN_SCOPE)],
                                           replace(self.claims, scopes=("openid",)), self.active)
        self.assertEqual(result, "identity_only")
        with self.assertRaisesRegex(ValueError, "ERR_PLAN_CONSENT_REQUIRED"):
            project("chatgpt_plan", auth_state=result, key_present=True)

    def test_callback_superseded_during_exchange(self):
        for active in (None, replace(self.flow, flow_id="flow-b"),
                       replace(self.flow, instance="restarted"), replace(self.flow, revision=2)):
            attempt = Attempt(self.flow)
            with self.assertRaisesRegex(ValueError, "superseded"):
                attempt.finish(self.callback, self.claims, self.active, at_commit=(active, 20))
            self.assertEqual(attempt.exchanges, 1)
        for args in (dict(confirmed=False), dict(at_commit=(self.flow, 60))):
            with self.assertRaisesRegex(ValueError, "unconfirmed"):
                Attempt(self.flow).finish(self.callback, self.claims, self.active, **args)

    def test_user_confirmed_plan_retry_is_scoped_and_single_use(self):
        book = RecoveryBook()
        intent = dict(route=PROFILES["chatgpt_plan"]["route"], task_id="task-a",
                      task_revision=4, operation_id="resume-1", request_id="new-request",
                      registration="issued-1", purpose="space_reasoning", space_id="w1",
                      privacy="sync_to_platform", auth_state="authorized")
        kwargs = dict(reason="limit_reached", confirmed=True)
        for override in (dict(confirmed=False), dict(background=True), dict(unresolved=True),
                         dict(reason="user_not_eligible")):
            with self.assertRaises(ValueError):
                book.attempt(intent, intent, **(kwargs | override))
        for change in (dict(registration="other"), dict(task_revision=5), dict(task_id="other"),
                       dict(route=PROFILES["openai_key"]["route"])):
            with self.assertRaises(ValueError):
                book.attempt(intent, intent | change, **kwargs)
        for override in (dict(privacy=LOCAL), dict(auth_state="reauth_required")):
            invalid = intent | override
            with self.assertRaises(ValueError):
                book.attempt(invalid, invalid, **kwargs)
        self.assertEqual(book.attempt(intent, intent, **kwargs), "new-request")
        with self.assertRaisesRegex(ValueError, "duplicate"):
            book.attempt(intent, intent, **kwargs)
        with self.assertRaisesRegex(ValueError, "ERR_PLAN_LIMIT"):
            project("chatgpt_plan", quota_state="limit_reached", key_present=True)

    def test_verification_failures_and_returning_registration(self):
        returning = replace(self.flow, registration="issued-1", subject="account-a")
        self.assertEqual(Attempt(returning).finish(self.callback[:-1], self.claims, self.active),
                         "authorized")
        for override in (dict(issuer="other"), dict(nonce="other"), dict(audience="other"),
                         dict(signature_verified=False), dict(valid_until=10), dict(subject="other")):
            with self.assertRaises(ValueError):
                Attempt(returning).finish(self.callback, replace(self.claims, **override), self.active)
        with self.assertRaises(ValueError):
            Attempt(returning).finish(self.callback[:-1] + [("client_id", "other")],
                                      self.claims, self.active)

    def test_refresh_serialization_and_limit_persistence(self):
        grant = Grant()
        grant.quota = "limit_reached"
        before = grant.snapshot()
        self.assertFalse(grant.refresh(before, result="temporary"))
        self.assertEqual(grant.snapshot(), before)
        self.assertTrue(grant.refresh(before))
        self.assertFalse(grant.refresh(before))
        self.assertEqual(grant.revision, before[1])
        self.assertEqual(grant.generation, before[2] + 1)
        with self.assertRaisesRegex(ValueError, "ERR_PLAN_LIMIT"):
            project("chatgpt_plan", auth_state=grant.state, quota_state=grant.quota, key_present=True)

    def test_revoked_or_scope_lost(self):
        for outcome, code in [("revoked", "ERR_PLAN_REAUTH_REQUIRED"),
                              ("scope_lost", "ERR_PLAN_CONSENT_REQUIRED")]:
            grant = Grant()
            previous = grant.snapshot()
            self.assertFalse(grant.refresh(previous, result=outcome))
            self.assertGreater(grant.revision, previous[1])
            with self.assertRaisesRegex(ValueError, code):
                project("chatgpt_plan", auth_state=grant.state)

    def test_local_disconnect_wins_against_late_refresh(self):
        for confirmed in (True, False):
            grant = Grant()
            previous = grant.snapshot()
            receipt = grant.disconnect(confirmed)
            self.assertTrue(receipt["local_disconnected"])
            self.assertEqual(receipt["remote_revocation_confirmed"], confirmed)
            self.assertFalse(grant.refresh(previous))
            self.assertEqual(grant.state, "disconnected")


class ProviderProjection(unittest.TestCase):
    def test_plan_whitelist(self):
        method, url, header, body = project("chatgpt_plan")
        self.assertEqual((method, url, header), ("POST", "https://api.openai.com/v1/responses",
                                                "Authorization"))
        self.assertEqual(set(body), {"model", "store", "stream", "input", "tools"})
        self.assertTrue(body["stream"])
        self.assertFalse(body["store"])
        self.assertIsInstance(body["input"], list)
        self.assertEqual(body["tools"][0]["type"], "namespace")
        self.assertTrue(all(t["type"] == "function" for t in body["tools"][0]["tools"]))
        with self.assertRaisesRegex(ValueError, "ERR_MODEL_CAPABILITY"):
            project("chatgpt_plan", hard_remote_cap=True)

    def test_google_api_project_only(self):
        _, url, header, body = project("google_key")
        self.assertEqual(header, "x-goog-api-key")
        self.assertTrue(url.endswith(":streamGenerateContent?alt=sse"))
        self.assertNotIn("key=", url)
        self.assertEqual(set(body), {"contents", "generationConfig", "tools"})
        with self.assertRaisesRegex(ValueError, "ERR_CREDENTIAL_REQUIRED"):
            project("google_key", key_present=False, auth_state="authorized")
        with self.assertRaisesRegex(ValueError, "ERR_POLICY_DENIED"):
            project("google_key", binding={"auth_method": "chatgpt_oauth",
                                           "billing_source": "chatgpt_plan"})

    def test_no_private_data_or_control_fields_on_the_wire(self):
        for name in ("google_key", "chatgpt_plan"):
            with self.assertRaisesRegex(ValueError, "ERR_LOCAL_MODEL_REQUIRED"):
                project(name, privacy=LOCAL)
            serialized = json.dumps(project(name)[3])
            for field in ("owner_id", "credential_generation", "source_refs", "session_epoch",
                          "billing_source", "access_token", "refresh_token", "endpoint_id",
                          "auth_method", "local_only", "request_id", "model_alias"):
                self.assertNotIn(field, serialized)


if __name__ == "__main__":
    unittest.main(verbosity=2)
