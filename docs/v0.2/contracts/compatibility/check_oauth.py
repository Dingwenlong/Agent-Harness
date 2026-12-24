"""Offline OAuth adapter fixtures. No sockets, real account, token file or browser.
The local signing fixture checks contract semantics, not a production OIDC library.
"""
import base64
import hashlib
import json
import re
import secrets
import unittest
from urllib.parse import parse_qsl, urlencode
from uuid import uuid4

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import padding, rsa

ISSUER = "https://auth.openai.com"
RESOURCE = "https://api.openai.com/v1"
DYNAMIC = "dynamic_agent_client"
DIRECT = "chatgpt.tokens.use.direct"
SCOPES = f"openid profile email offline_access resource.invoke {DIRECT}"
ISSUED = "fixture-issued"
NOW = 2_000_000_000
FIXED = {
    "authorization_endpoint": ISSUER + "/api/accounts/authorize",
    "token_endpoint": ISSUER + "/api/accounts/oauth/token",
    "revocation_endpoint": ISSUER + "/api/accounts/oauth/revoke",
    "jwks_uri": ISSUER + "/.well-known/jwks.json",
}


def require(ok):
    if not ok:
        raise ValueError("rejected fixture")


def unique(pairs):
    obj = {}
    for k, v in pairs:
        require(k not in obj)
        obj[k] = v
    return obj


def b64(raw):
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode("ascii")


def reject_number(_):
    raise ValueError("nonfinite JSON number")


def unpack(part):
    require(re.fullmatch("[A-Za-z0-9_-]+", part))
    raw = base64.urlsafe_b64decode(part + "=" * (-len(part) % 4))
    require(b64(raw) == part)
    value = json.loads(raw.decode("utf-8"), object_pairs_hook=unique, parse_constant=reject_number)
    require(isinstance(value, dict))
    return value


def field(value, bound=256):
    return isinstance(value, str) and 0 < len(value.encode()) <= bound and all(
        c.isprintable() and not c.isspace() for c in value)


def discovery(doc):
    require(doc.get("issuer") == ISSUER)
    require(all(doc.get(k) == v for k, v in FIXED.items()))
    algs = doc.get("id_token_signing_alg_values_supported")
    require(isinstance(algs, list) and "RS256" in algs)


class Pending:
    def __init__(self, port, host, prior=None):
        self.host = f"127.0.0.1:{port}"
        self.redirect = "http://" + self.host + "/auth/callback"
        self.prior = prior  # verified subject and issued client, never email
        self.nonce, self.state, self.verifier = (secrets.token_urlsafe(32) for _ in range(3))
        self.consumed = False
        self.auth = dict(client_id=prior[1] if prior else DYNAMIC,
                         ext_agent_host_id=host, response_type="code", scope=SCOPES,
                         state=self.state, nonce=self.nonce, resource=RESOURCE,
                         redirect_uri=self.redirect, code_challenge_method="S256",
                         code_challenge=b64(hashlib.sha256(self.verifier.encode()).digest()))
        if not prior:
            self.auth["agent_name_hint"] = "Centaurus"

    def receive(self, query, *, host, method="GET", path="/auth/callback", peer="127.0.0.1"):
        require(not self.consumed and peer == "127.0.0.1" and host == self.host)
        require(method == "GET" and path == "/auth/callback")
        require(query.isascii() and query.isprintable() and " " not in query and "#" not in query)
        require(len(query) <= 8192 and not re.search(r"%(?![0-9A-Fa-f]{2})", query))
        params = unique(parse_qsl(query, keep_blank_values=True, strict_parsing=True,
                                  errors="strict", max_num_fields=8))
        require(all(not value or value.isprintable() for value in params.values()))
        require(params.keys() <= {"iss", "state", "scope", "client_id", "code",
                                   "error", "error_description", "error_uri"})
        require(params.get("iss", ISSUER) == ISSUER)
        state = params.get("state", "")
        require(state.isascii() and secrets.compare_digest(state, self.state))
        require(("code" in params) != ("error" in params))
        if "error" in params:
            require(field(params["error"]))
            self.consumed = True
            return None
        require("error_uri" not in params and "error_description" not in params)
        client = params.get("client_id", self.prior[1] if self.prior else None)
        require(field(client) and client != DYNAMIC and field(params["code"], 4096))
        require(not self.prior or client == self.prior[1])
        self.consumed = True
        return dict(client_id=client, grant_type="authorization_code", code=params["code"],
                    code_verifier=self.verifier, resource=RESOURCE, redirect_uri=self.redirect)


def verify(compact, jwks, flow, client, granted):
    require(len(compact) <= 32768)
    header, body, signature = compact.split(".")
    h = unpack(header)
    require(h.keys() <= {"alg", "kid", "typ"} and h["alg"] == "RS256" and field(h["kid"]))
    keys = [k for kid, k in jwks if kid == h["kid"]]
    require(len(keys) == 1 and keys[0].key_size >= 2048)
    require(re.fullmatch("[A-Za-z0-9_-]+", signature))
    sig = base64.urlsafe_b64decode(signature + "=" * (-len(signature) % 4))
    require(b64(sig) == signature)
    keys[0].verify(sig, (header + "." + body).encode(), padding.PKCS1v15(), hashes.SHA256())
    claims = unpack(body)
    require(claims["iss"] == ISSUER and claims["aud"] in (client, [client]))
    require(claims.get("azp", client) == client and claims["nonce"] == flow.nonce)
    require(all(type(claims[n]) is int for n in ("iat", "exp")))
    require(claims["iat"] <= NOW + 60 and claims["iat"] < claims["exp"] and NOW < claims["exp"])
    if "nbf" in claims:
        require(type(claims["nbf"]) is int and claims["nbf"] <= NOW + 60)
    require(field(claims["sub"]))
    require(not flow.prior or (claims["sub"], client) == flow.prior)
    require(isinstance(granted, str))
    return "authorized" if DIRECT in granted.split(" ") else "identity_only"


class Transport:
    """One opaque, single-use lease. Only synthetic fields reach the counting sink."""
    def __init__(self, operation, registration=ISSUED, generation=1):
        self.pending = (operation, registration, generation)
        self.seen = []

    def send(self, operation, registration, generation, method, url, form):
        expected, self.pending = self.pending, None
        require(expected == (operation, registration, generation))
        require(registration == ISSUED and generation == 1)
        if operation == "catalog.read":
            require((method, url, form) == ("GET", RESOURCE + "/models", None))
        elif operation == "refresh":
            require((method, url) == ("POST", FIXED["token_endpoint"]))
            require(form == dict(grant_type="refresh_token", client_id=ISSUED,
                                 refresh_token="synthetic", resource=RESOURCE))
        elif operation == "revoke":
            require((method, url) == ("POST", FIXED["revocation_endpoint"]))
            require(form == dict(token="synthetic", token_type_hint="refresh_token", client_id=ISSUED))
        else:
            raise ValueError("operation unavailable")
        self.seen.append(operation)


def catalog(doc):
    rows = doc["models"]
    require(isinstance(rows, list) and 0 < len(rows) <= 256)
    visible = []
    for row in rows:
        require(isinstance(row, dict))
        if row.get("visibility") != "list":
            continue
        slug, name = row["slug"], row["display_name"]
        require(field(slug, 128) and slug.isascii() and re.fullmatch(r"[A-Za-z0-9._:-]+", slug))
        require(isinstance(name, str) and name.isprintable() and name.strip() and len(name.encode()) <= 256)
        require(all(slug != s for s, _ in visible))
        visible.append((slug, name))
    require(visible)
    return visible


class Adapter(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.private = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        cls.keys = [("test-key", cls.private.public_key())]

    def setUp(self):
        self.host = "urn:uuid:" + str(uuid4())
        self.flow = Pending(52001, self.host)
        self.params = dict(code="synthetic", state=self.flow.state, client_id=ISSUED)
        self.claims = dict(iss=ISSUER, sub="account-A", aud=ISSUED, nonce=self.flow.nonce,
                           iat=NOW - 30, exp=NOW + 3600)

    def sign(self, claims, **fields):
        def part(v):
            return b64(json.dumps(v, separators=(",", ":")).encode())
        data = part(dict({"alg": "RS256", "kid": "test-key"}, **fields)) + "." + part(claims)
        sig = self.private.sign(data.encode(), padding.PKCS1v15(), hashes.SHA256())
        return data + "." + b64(sig)

    def test_discovery_pins_every_destination(self):
        doc = dict(FIXED, issuer=ISSUER, id_token_signing_alg_values_supported=["RS256"])
        discovery(doc)
        with self.assertRaises(ValueError):
            discovery(dict(doc, id_token_signing_alg_values_supported="RS256"))
        for key in doc:
            with self.assertRaises(ValueError):
                discovery(dict(doc, **{key: "https://invalid.example"}))

    def test_first_exchange_no_secret_and_single_use(self):
        f = self.flow
        self.assertEqual((f.auth["client_id"], f.auth["agent_name_hint"]), (DYNAMIC, "Centaurus"))
        self.assertEqual(len(f.auth["code_challenge"]), 43)
        request = f.receive(urlencode(self.params), host=f.host)
        self.assertEqual(request["client_id"], ISSUED)
        self.assertEqual(request["redirect_uri"], f.auth["redirect_uri"])
        self.assertNotIn("client_secret", request)
        self.assertEqual(f.auth["code_challenge"], b64(hashlib.sha256(request["code_verifier"].encode()).digest()))
        with self.assertRaises(ValueError):
            f.receive(urlencode(self.params), host=f.host)

    def test_foreign_and_ambiguous_callbacks(self):
        f = self.flow
        for patch in [dict(host="localhost:52001"), dict(path="/callback"), dict(peer="192.0.2.1"),
                      dict(method="POST"), dict(host="127.0.0.1:52002")]:
            with self.assertRaises(ValueError):
                f.receive(urlencode(self.params), **dict({"host": f.host}, **patch))
        good = urlencode(self.params)
        for q in [good + "&state=x", good + "&%63ode=y", good + "#x", good + "&scope=%00", good + "&error=access_denied",
                  good + "&iss=other", good + "&extra=%xy", urlencode(dict(self.params, state="other")),
                  urlencode(dict(self.params, client_id=DYNAMIC)), urlencode(dict(self.params, code="")),
                  urlencode({k:v for k,v in self.params.items() if k != "client_id"})]:
            with self.assertRaises(ValueError):
                f.receive(q, host=f.host)
        self.assertFalse(f.consumed)

    def test_denied_never_exchanges(self):
        f = self.flow
        with self.assertRaises(ValueError):
            f.receive(urlencode(dict(state=f.state, error="")), host=f.host)
        self.assertIsNone(f.receive(urlencode(dict(state=f.state, error="access_denied")), host=f.host))
        self.assertTrue(f.consumed)

    def test_reauth_is_bound_to_existing_client(self):
        f = Pending(52002, self.host, ("account-A", ISSUED))
        self.assertNotIn("agent_name_hint", f.auth)
        self.assertEqual(f.auth["ext_agent_host_id"], self.flow.auth["ext_agent_host_id"])
        self.assertNotEqual(f.state, self.flow.state)
        self.assertNotEqual(f.nonce, self.flow.nonce)
        self.assertNotEqual(f.auth["code_challenge"], self.flow.auth["code_challenge"])
        with self.assertRaises(ValueError):
            f.receive(urlencode(dict(self.params, state=f.state, client_id="other")), host=f.host)
        req = f.receive(urlencode(dict(code="new", state=f.state)), host=f.host)
        self.assertEqual(req["client_id"], ISSUED)
        with self.assertRaises(ValueError):
            verify(self.sign(dict(self.claims, nonce=f.nonce, sub="other")), self.keys, f, ISSUED, SCOPES)

    def test_signed_grant_uses_only_exchange_scope(self):
        token = self.sign(self.claims)
        for scope in ("openid", DIRECT + ".other", ""):
            self.assertEqual(verify(token, self.keys, self.flow, ISSUED, scope), "identity_only")
        self.assertEqual(verify(token, self.keys, self.flow, ISSUED, SCOPES), "authorized")

    def test_only_connect_then_independent_catalog_choice(self):
        for granted, expected in [("openid", "identity_only"), (SCOPES, "authorized")]:
            flow = Pending(52003, self.host)
            request = flow.receive(urlencode(dict(self.params, state=flow.state, scope=SCOPES)),
                                   host=flow.host)
            self.assertTrue(flow.consumed)
            self.assertEqual(request["client_id"], ISSUED)
            tx = Transport("catalog.read")
            identity = self.sign(dict(self.claims, nonce=flow.nonce))
            status = verify(identity, self.keys, flow, request["client_id"], granted)
            self.assertEqual(status, expected)
            self.assertEqual(tx.seen, [])
            if status == "authorized":
                tx.send("catalog.read", request["client_id"], 1, "GET", RESOURCE + "/models", None)
                self.assertEqual(tx.seen, ["catalog.read"])
            else:
                self.assertEqual(tx.seen, [])

    def test_wrong_identity_and_time(self):
        for patch in [dict(iss="other"), dict(aud="other"), dict(aud=[ISSUED,"other"]),
                      dict(azp="other"), dict(nonce="other"), dict(sub=""), dict(exp=NOW),
                      dict(iat=NOW+61), dict(nbf=NOW+61), dict(exp="tomorrow")]:
            with self.assertRaises(ValueError):
                verify(self.sign(dict(self.claims, **patch)), self.keys, self.flow, ISSUED, SCOPES)

    def test_untrusted_signature_key_or_header(self):
        for patch in [dict(kid="other"), dict(alg="none"),dict(jku="https://invalid.example")]:
            with self.assertRaises(ValueError):
                verify(self.sign(self.claims, **patch), self.keys, self.flow, ISSUED, SCOPES)
        broken = self.sign(self.claims).split(".")
        broken[1] = b64(json.dumps(dict(self.claims, sub="other")).encode())
        with self.assertRaises(InvalidSignature):
            verify(".".join(broken), self.keys, self.flow, ISSUED, SCOPES)
        with self.assertRaises(ValueError):
            verify(self.sign(self.claims), self.keys * 2, self.flow, ISSUED, SCOPES)

    def test_counted_leases_have_no_inference_or_redirect(self):
        request = dict(operation="catalog.read", registration=ISSUED, generation=1,
                       method="GET", url=RESOURCE + "/models", form=None)
        for patch in [dict(operation="inference.send"), dict(registration="other"), dict(generation=2),
                      dict(method="POST"), dict(form=dict(input="synthetic")),
                      dict(url=RESOURCE + "/responses"), dict(url="https://invalid.example/models")]:
            tx = Transport("catalog.read")
            with self.assertRaises(ValueError):
                tx.send(**dict(request, **patch))
            self.assertEqual(tx.seen, [])
        tx = Transport("catalog.read")
        tx.send(**request)
        with self.assertRaises(ValueError):
            tx.send(**request)
        self.assertEqual(tx.seen, ["catalog.read"])

    def test_refresh_and_revoke_forms_are_not_interchangeable(self):
        refresh = dict(grant_type="refresh_token", client_id=ISSUED,
                       refresh_token="synthetic", resource=RESOURCE)
        revoke = dict(token="synthetic", token_type_hint="refresh_token", client_id=ISSUED)
        for op, target, form, wrong in [("refresh", "token_endpoint", refresh, revoke),
                                        ("revoke", "revocation_endpoint", revoke, refresh)]:
            for obj in [wrong, dict(form, scope=SCOPES), dict(form, client_id=DYNAMIC)]:
                tx = Transport(op)
                with self.assertRaises(ValueError):
                    tx.send(op, ISSUED, 1, "POST", FIXED[target], obj)
                self.assertFalse(tx.seen)
            tx = Transport(op)
            tx.send(op, ISSUED, 1, "POST", FIXED[target], form)
            self.assertEqual(tx.seen, [op])

    def test_catalog_order_visibility_duplicates(self):
        row = dict(visibility="list",slug="first",display_name="Shown")
        other = dict(row,slug="next")
        self.assertEqual(catalog(dict(models=[row,dict(row, visibility="hidden"),other])),
                         [("first","Shown"), ("next","Shown")])
        for rows in [[row,row],[],[dict(row,visibility="hidden")],[row]*257,
                     [dict(row,slug="bad name")],[dict(row,display_name="x\nx")]]:
            with self.assertRaises(ValueError):
                catalog(dict(models=rows))


if __name__ == "__main__":
    unittest.main()
