"""Offline workspace transitions. Simulated profile index, no secrets or network I/O."""
import json
import unittest
from uuid import uuid4

from check_gateway import FIXTURES, GRANT_TARGET, LOCAL, SYNC, parse_object, select_backend


SUITE = parse_object(FIXTURES.read_text(encoding="utf-8"))


class Workspaces:
    """State-machine example, not the daemon's identity or credential implementation."""

    def __init__(self, index=None):
        self.index = index if index is not None else {"epoch": 0, "profiles": []}
        self.active = None
        self.authenticated = set()
        self.index["epoch"] += 1

    def open(self, enterprise=None, *, verified=False):
        mode = "personal" if enterprise is None else "enterprise"
        if mode == "enterprise" and (
            not verified or len(enterprise) != 3 or not all(enterprise)
        ):
            raise PermissionError("ERR_AUTH_REQUIRED")
        binding = None if enterprise is None else list(enterprise)
        entries = self.index["profiles"]
        matches = [p for p in entries if p["mode"] == mode and p["binding"] == binding]
        if len(matches) > 1:
            raise PermissionError("ERR_SCOPE_INVALID")
        if not matches:
            entries.append(dict(owner_id=uuid4().hex, mode=mode, binding=binding,
                                config_revision=1, assets=[], model=None, key_ready=False))
        profile = matches[0] if matches else entries[-1]
        if mode == "enterprise":
            self.authenticated.add(profile["owner_id"])
        self.index["epoch"] += 1
        self.active = profile
        return profile["owner_id"]

    def expire(self, owner):
        self.authenticated.discard(owner)
        if self.active and self.active["mode"] == "enterprise" and self.active["owner_id"] == owner:
            self.index["epoch"] += 1
            self.active = None

    def snapshot(self):
        if not self.active:
            raise PermissionError("ERR_AUTH_REQUIRED")
        return {k: self.active[k] for k in ("mode", "owner_id", "config_revision")} | {
            "session_epoch": self.index["epoch"]
        }

    def configure(self, expected, model, *, key_ready=False):
        if expected != self.snapshot():
            raise PermissionError("ERR_POLICY_CHANGED")
        template = SUITE["route_profiles"][model]
        if template["route"]["mode"] != expected["mode"]:
            raise PermissionError("ERR_POLICY_DENIED")
        if key_ready and template["route"]["auth_method"] != "api_key":
            raise PermissionError("ERR_POLICY_DENIED")
        # A confirmed configuration grants the selected route at the new revision.
        selected = template["route"] | expected | {"config_revision": expected["config_revision"] + 1}
        grants = [[selected["owner_id"], g[1], g[2], *(selected[k] for k in GRANT_TARGET)]
                  for g in template["grants"]]
        self.active.update(model=model, key_ready=key_ready,
                           config_revision=selected["config_revision"], grants=grants)

    def infer(self, *, frozen=None, privacy=SYNC):
        current = self.snapshot()
        model = self.active["model"]
        if model is None:
            return "ERR_LOCAL_MODEL_REQUIRED" if privacy == LOCAL else "ERR_MODEL_NOT_CONFIGURED"
        template = SUITE["route_profiles"][model]
        owner = current["owner_id"]
        profile = dict(template, route=template["route"] | current,
                       login_valid=owner in self.authenticated,
                       key_present=self.active["key_ready"],
                       auth_state="disconnected", grants=self.active["grants"])
        return select_backend({"binding": frozen or {}, "privacy_mode": privacy},
                              SUITE["request"], profile)


class IdentityTests(unittest.TestCase):
    def setUp(self):
        self.ws = Workspaces()
        self.org = ("issuer-a", "tenant-a", "subject-a")

    def test_personal_without_key_and_reopen(self):
        owner = self.ws.open()
        self.ws.active["assets"].append("library-item")
        self.assertEqual(self.ws.infer(), "ERR_MODEL_NOT_CONFIGURED")
        self.assertEqual(self.ws.infer(privacy=LOCAL), "ERR_LOCAL_MODEL_REQUIRED")
        restart = Workspaces(json.loads(json.dumps(self.ws.index)))
        self.assertEqual(restart.open(), owner)
        self.assertEqual(restart.active["assets"], ["library-item"])
        self.assertEqual(restart.authenticated, set())

    def test_key_rotation_revokes_old_attempt_not_identity(self):
        owner = self.ws.open()
        self.ws.configure(self.ws.snapshot(), "personal_direct")
        self.assertEqual(self.ws.infer(), "ERR_CREDENTIAL_REQUIRED")
        self.ws.configure(self.ws.snapshot(), "personal_direct", key_ready=True)
        frozen = self.ws.snapshot()
        self.assertEqual(self.ws.infer(), "direct_api")
        self.assertEqual(self.ws.infer(privacy=LOCAL), "ERR_LOCAL_MODEL_REQUIRED")
        self.ws.configure(frozen, "personal_direct", key_ready=True)
        self.assertEqual(self.ws.infer(frozen=frozen), "ERR_POLICY_CHANGED")
        with self.assertRaisesRegex(PermissionError, "ERR_POLICY_CHANGED"):
            self.ws.configure(frozen, "personal_direct")
        self.ws.configure(self.ws.snapshot(), "personal_direct")
        self.assertEqual(self.ws.infer(), "ERR_CREDENTIAL_REQUIRED")
        self.assertEqual(self.ws.snapshot()["owner_id"], owner)

    def test_configuring_a_plan_does_not_confer_permission_or_move_assets(self):
        owner = self.ws.open()
        self.ws.active["assets"].append("report")
        self.ws.configure(self.ws.snapshot(), "openai_key", key_ready=True)
        prior = self.ws.snapshot()
        self.assertEqual(self.ws.infer(), "direct_api")
        with self.assertRaisesRegex(PermissionError, "ERR_POLICY_DENIED"):
            self.ws.configure(prior, "chatgpt_plan", key_ready=True)
        self.ws.configure(prior, "chatgpt_plan")
        self.assertEqual(self.ws.infer(), "ERR_PLAN_CONSENT_REQUIRED")
        self.assertEqual(self.ws.infer(frozen=prior), "ERR_POLICY_CHANGED")
        self.ws.configure(self.ws.snapshot(), "google_key")
        self.assertEqual(self.ws.infer(), "ERR_CREDENTIAL_REQUIRED")
        self.ws.configure(self.ws.snapshot(), "google_key", key_ready=True)
        self.assertEqual(self.ws.infer(), "direct_api")
        self.assertEqual(self.ws.snapshot()["owner_id"], owner)
        self.assertEqual(self.ws.active["assets"], ["report"])

    def test_local_without_enterprise_identity(self):
        self.ws.open()
        self.ws.configure(self.ws.snapshot(), "personal_local")
        self.assertEqual(self.ws.infer(privacy=LOCAL), "local_model")
        self.assertEqual(self.ws.infer(), "local_model")
        with self.assertRaisesRegex(PermissionError, "ERR_POLICY_DENIED"):
            self.ws.configure(self.ws.snapshot(), "enterprise_gateway")

    def test_unverified_login_preserves_current_workspace(self):
        self.ws.open()
        frozen = self.ws.snapshot()
        with self.assertRaisesRegex(PermissionError, "ERR_AUTH_REQUIRED"):
            self.ws.open(self.org)
        self.assertEqual(self.ws.snapshot(), frozen)
        self.assertEqual(len(self.ws.index["profiles"]), 1)

    def test_enterprise_expiry_never_borrows_personal_key(self):
        personal = self.ws.open()
        self.ws.configure(self.ws.snapshot(), "personal_direct", key_ready=True)
        self.ws.active["assets"].append("personal-item")
        before = self.ws.snapshot()
        enterprise = self.ws.open(self.org, verified=True)
        self.assertNotEqual(personal, enterprise)
        self.assertEqual(self.ws.active["assets"], [])
        self.ws.active["assets"].append("enterprise-item")
        with self.assertRaisesRegex(PermissionError, "ERR_POLICY_DENIED"):
            self.ws.configure(self.ws.snapshot(), "personal_direct", key_ready=True)
        self.ws.configure(self.ws.snapshot(), "enterprise_gateway")
        self.assertEqual(self.ws.infer(), "enterprise_gateway")
        self.assertEqual(self.ws.infer(frozen=before), "ERR_SCOPE_INVALID")
        self.ws.expire(enterprise)
        with self.assertRaisesRegex(PermissionError, "ERR_AUTH_REQUIRED"):
            self.ws.infer()
        self.assertEqual(self.ws.open(), personal)
        self.assertEqual(self.ws.active["assets"], ["personal-item"])
        self.assertEqual(self.ws.infer(frozen=before), "ERR_POLICY_CHANGED")
        self.assertEqual(self.ws.infer(), "direct_api")
        self.assertEqual(self.ws.open(self.org, verified=True), enterprise)
        self.assertEqual(self.ws.active["assets"], ["enterprise-item"])

    def test_issuer_tenant_and_subject_all_matter(self):
        original = self.ws.open(self.org, verified=True)
        owners = {original}
        for i in range(3):
            alternate = list(self.org)
            alternate[i] += "-changed"
            owners.add(self.ws.open(alternate, verified=True))
        self.assertEqual(len(owners), 4)
        self.assertEqual(self.ws.open(self.org, verified=True), original)
        self.ws.open()
        personal = self.ws.snapshot()
        self.ws.expire(original)
        self.assertEqual(self.ws.snapshot(), personal)


if __name__ == "__main__":
    unittest.main(verbosity=2)
