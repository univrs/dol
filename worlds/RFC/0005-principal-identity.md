> **RFC 0005** · Version 0.1.4 · Status: Draft 2026-12-07 (0.1.1: user review fixes; 0.1.2: Phase 1a decisions; 0.1.3: Phase 1b decisions; 0.1.4: full erasure of email-derived Spirits; lockout-griefing defences) · Builds on RFC 0003 (0.2.2) and RFC 0004 (0.1.0) · Groundwork: `univrs-identity/sprout/README.md` (Documents A and B)

# Principal Identity, Credentials & Delegated Authority

## 0. Status, scope and relationships

This RFC defines who may do what across imagine, VUDO, Nexus and the Spirit marketplace. It is a companion to the World Kernel contract (RFC 0003), not a change to it: nothing here alters kernel, memory or ABI semantics.

- **RFC 0003.** Inherits the signing form `Ed25519.Sign(sk, SHA-256(domain_tag ‖ 0x00 ‖ canonical_bytes))` (§9.4), deterministic CBOR for signed definitions (§9.3), and the rule that "a valid signature proves control of a key and integrity of signed bytes. It does not independently establish authorization." Hash-pinned summons keep meaning exactly those bytes (I10).
- **RFC 0004.** Supplies the publish path this RFC secures: C2(ii) self-authenticating author-key publish, the C3 public read API, and the N5/D5 marketplace. The fuel rule "a run's budget is min(request, signed `resources.fuel`)" is the first capability-attenuation rule in the system; §9 generalises it.

Normative language: MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are used as described in RFC 2119.

Section tags:

- **[BETA]**: normative for Phases 0–2 (§17). Implementations MUST conform before the matching freeze gate.
- **[FUTURE]**: protocol work for Phase 3 and later. **Non-normative for beta.** It is specified now so the semantics freeze early, and it becomes normative when its freeze gate passes.
- **[DECIDED]** / **[OPEN]**: user decision recorded in §19 / still open in §18.

## 1. Current state (verified against the code, 2026-12-06)

These facts replace the "not re-verified" caveats in the groundwork.

1. **The summon oracle is live in code.** `imagine` `POST /api/summon` normalises the email (trim + lowercase), derives `seed = HMAC(SPIRIT_SECRET, "imagine.spirit.v1:" + email)` and `token = HMAC(SPIRIT_SECRET, "witness:" + seed)`, and returns both with no ownership check. The rate limiter fails open. One secret (`SPIRIT_SECRET`) derives both seeds and witness tokens. Consequences: anyone can witness ("squat") any email's Sprout first, and anyone holding candidate emails can de-anonymise a `/spirit/<seed>` share page.
2. **Exposure in production is small.** Production witnessing is disabled (`NEXUS_AUTH` empty). The live D1 holds 3 subscribers, all the owner's own addresses, and 0 witnessed Spirits.
3. **DHT name records are unsigned but cannot substitute a package.** Nexus stores `/dolos/spirit-name/{author}/{name}@{version}` → `{"hash"}` as unsigned Kademlia records. Fetch-by-name verifies that the package's signed manifest matches the requested author, name and version (univrs/network `crates/mycelial-node/src/spirit_host/packages.rs` `fetch_package_as`; test `h2c_a_name_record_pointing_at_another_spirit_is_never_stored`). Poisoning can therefore **block** resolution but cannot **substitute** a package. Version→hash immutability is **not** enforced. Signed records with `seq` remain Phase 4 work (§10.2).
4. **Phase 0 is in progress** (imagine Worker only): anonymous birth (random server seed, no email linkage) until OTP ships; key separation into a fresh `SPROUT_SEED_KEY_V1` (seed derivation only, permanent; §5.1) and `WITNESS_KEY` (tokens bound to `challenge_id` and `exp`); `sprout_id`; `claimed_by`; fail-closed rate limits with Turnstile; and pending contacts stored encrypted.
5. **No per-user concept exists in vudo or the node.** nginx Basic auth (realm "Nexus Commons") gates writes; the node does not read `X-Auth-User`. Spirit authors are Ed25519 keys; nodes are libp2p Ed25519 PeerIds.

## 2. Terminology (normative)

| Term | Meaning |
|---|---|
| **Person** | A human. Never directly represented |
| **Principal** | An entity to which actions are attributed. In beta, a human account identified by `user_id`. Later also services and agents |
| **Credential** | Proof that a principal controls something: a verified mailbox (OTP), a passkey, a principal key, a recovery code |
| **Session** | Short-lived, revocable, server-side proof of recent authentication |
| **Assertion** | A signed statement by an issuer about a subject, for one audience |
| **Capability** | A scoped authorization to perform an operation on a resource |
| **Delegation** | A capability passed to another principal, never wider than its parent |
| **Invocation** | A signed request exercising a capability |
| **Attestation** | A signed statement of fact (rebuild, receipt, membership) |
| **Namespace** | The authority to publish `name@version`; outlives any one key |
| **Author key** | Ed25519 key that signs Spirit packages (RFC 0004 `SignedPackage`) |
| **Node** | A Nexus host, identified by its libp2p PeerId |
| **Commons** | A governance domain whose root admits nodes and members |
| **Audience** | The relying party an identifier or assertion is issued for |
| **Pairwise subject** | A per-audience identifier for a principal (`subject@aud`) |
| **Spirit / Sprout** | A deterministic world instance. A Sprout is the Spirit born from a 32-byte seed |

## 3. Invariants [BETA]

- **P1 — A Spirit is never a principal.** An identifier derived from a Spirit, seed, `sprout_id` or state hash MUST NOT be used as, or accepted in place of, a principal identifier or credential.
- **P2 — A signature proves key control, not authorization.** Every verifier MUST evaluate authorization (audience, time window, revocation, capability) separately from signature validity (RFC 0003 §9.4).
- **P3 — No PII in durable public objects.** Email addresses, phone numbers, `user_id` and contact plaintext MUST NOT appear in any content-addressed, signed, gossiped or logged object. Only `sprout_id`, pairwise subjects, namespace IDs and public keys MAY.
- **P4 — Witness ≠ owner.** Witnessing a birth MUST NOT create, imply or transfer ownership. Ownership arises only from a claim (§15) after credential verification.
- **P5 — Authority only attenuates.** A delegated or invoked capability MUST NOT exceed its parent in any dimension (resources, commands, fuel, host capabilities, expiry, audience).
- **P6 — Recovery never rewrites authorship.** Account recovery and namespace-key rotation MUST NOT invalidate or re-attribute signatures made before them. Recovering an account and recovering a namespace are separate operations.
- **P7 — One secret, one purpose.** Each secret and each domain tag MUST serve exactly one purpose (§5). A secret that can never rotate MUST NOT protect anything that must be rotatable.

## 4. Identifiers and derivations [BETA]

### 4.1 Identifier table

| Identifier | Derivation (bytes in §4.2) | Encoding | Visibility | Mutable |
|---|---|---|---|---|
| `user_id` | 16 bytes CSPRNG | `usr_` + lowercase base32 (`a–z2–7`, no padding), 26 chars | imagine-internal only | Never |
| `contact_id` | HMAC-SHA256(`CONTACT_LOOKUP_KEY_V1`, contact message) | 64 lowercase hex; key version stored beside it | Internal | Re-keyed on key rotation |
| contact plaintext | AES-GCM under a per-user data key wrapped by `CONTACT_ENC_KEY` | Blob | Internal (needed to send mail) | Erased by destroying the data key |
| `sprout_seed` (email-derived) | HMAC-SHA256(`SPROUT_SEED_KEY_V1` as 32 hex-decoded bytes, `"imagine.spirit.v1:"` ‖ norm_v1(email)) | 64 lowercase hex; seed bytes = hex-decode | Secret for unshared Sprouts; public for shared ones | Frozen forever |
| `sprout_seed` (anonymous) | 32 bytes CSPRNG on the server | 64 lowercase hex | As above | Never |
| `sprout_id` | SHA-256(`"univrs.sprout.id.v1"` ‖ 0x00 ‖ seed[32]) | 64 lowercase hex | Public handle | Never |
| `session_id` | 32 bytes CSPRNG | Cookie: base64url, no padding; D1 stores SHA-256(`"univrs.session.v1"` ‖ 0x00 ‖ session_id) | Cookie only | Rotated on login and privilege change |
| `subject@aud` [FUTURE] | HMAC-SHA256(`PAIRWISE_KEY`, `"univrs.pairwise.v1"` ‖ 0x00 ‖ aud ‖ 0x00 ‖ user_id) | 64 lowercase hex | Given to one audience | Stable per audience |
| Author key | Ed25519 public key (existing) | 64 hex | Public | Rotates only under a namespace (§10) |
| `namespace_id` [FUTURE] | base32(SHA-256(`"univrs.ns.genesis.v1"` ‖ 0x00 ‖ dCBOR(genesis_op)))[:24] | 24 chars | Public | Never; keys under it rotate |
| Node ID | libp2p PeerId (existing) | Existing | Public | Rotation = new node + membership update |

A `sprout_id` and a seed have the same shape (64 hex). Routes MUST NOT accept both in one position. The share route for new links is **`/sprout/<sprout_id>`** (Phase 0 implements it); the legacy `/spirit/<seed>` path stays seed-only.

### 4.2 Byte layouts

All tags are ASCII and are followed by a single 0x00. Integers are unsigned little-endian (as in RFC 0004 C1 v2). `‖` is concatenation. Lengths are fixed unless stated.

**`norm_v1(email)` (frozen).** Exactly what imagine does today: ECMAScript `String.prototype.trim()` then `String.prototype.toLowerCase()`, then UTF-8. Trim removes leading and trailing U+0009, U+000A, U+000B, U+000C, U+000D, U+0020, U+00A0, U+1680, U+2000–U+200A, U+2028, U+2029, U+202F, U+205F, U+3000 and U+FEFF. Lowercasing is the locale-independent Unicode default mapping. There is **no** Unicode normalisation (NFC), so composed and decomposed forms differ (vectors A.1). The existing `validEmail` check (length 5–254 UTF-16 code units, pattern `^[^\s@]+@[^\s@]+\.[^\s@]+$`) runs on the normalised string. `norm_v1` MUST NOT change. Any later folding (e.g. provider-specific dot rules) MUST be a new `norm_v2` applied to `contact_id` only, never to seed derivation. Non-JS implementations MUST reproduce this set exactly; for example Python's `str.strip()` does not remove U+FEFF.

**Email-derived seed (frozen, legacy format).** `HMAC-SHA256(key = hex-decode(SPROUT_SEED_KEY_V1), 32 bytes, msg = "imagine.spirit.v1:" ‖ norm_v1(email))`. The key is the 32 hex-decoded bytes, like every other new key. The message keeps the legacy colon form, and this is the only derivation exempt from the `tag ‖ 0x00` form, so the derivation shape stays the one Sprout was born with. The retired `SPIRIT_SECRET` was keyed differently (the UTF-8 bytes of the env string); that keying is legacy, MUST NOT be used for new derivations, and survives only as regression vectors (A.3).

**Contact message.** `"univrs.contact.v1" 0x00 ‖ kind 0x00 ‖ norm(contact)`, with `kind = "email"` and `norm = norm_v1`. The `kind` field keeps an email and a future phone from ever colliding.

**`sprout_id`.** `SHA-256("univrs.sprout.id.v1" 0x00 ‖ seed)`, where `seed` is the 32 raw bytes. Applies to legacy and anonymous seeds alike.

**Witness token v1 (Phase 0).** `HMAC-SHA256(WITNESS_KEY, "univrs.witness.v1" 0x00 ‖ challenge_id[16] ‖ sprout_id[32] ‖ exp[u64 LE, Unix seconds])`, 74-byte message, sent as 64 lowercase hex together with `challenge_id` (32 hex) and `exp`. The verifier MUST recompute in constant time, reject `now > exp`, and accept each `challenge_id` once. The token authorizes one witness run; it confers nothing else (P4). The legacy `"witness:" + seed` token under `SPIRIT_SECRET` MUST NOT be accepted once Phase 0 ships.

**OTP verifier (Phase 1).** `code_mac = HMAC-SHA256(OTP_PEPPER, "univrs.otp.v1" 0x00 ‖ challenge_id[16] ‖ purpose[1] ‖ contact_id[32] ‖ code[6])`, 69-byte message. `purpose`: 0x01 `login`, 0x02 `link`, 0x03 `change`, 0x04 `recover`. `contact_id` is the raw 32 bytes. `code` is six ASCII digits drawn uniformly from 000000–999999 by a CSPRNG. Binding `challenge_id` and `purpose` stops a login code from being replayed as a change-email code.

**Claim handle (Phase 0 birth, Phase 1 claim; frozen only when O7 resolves).** At an anonymous birth the server draws `handle` = 32 CSPRNG bytes and returns it to the browser once, as base64url without padding (43 chars). The client holds it (e.g. `localStorage`); the server MUST NOT store it, log it or derive it again. The `spirits` row stores only `claim_hash = SHA-256("univrs.claim.v1" 0x00 ‖ handle[32] ‖ sprout_id[32])` (80-byte message, 64 lowercase hex) and `claim_exp = birth + 30 days`. Binding `sprout_id` means a handle cannot match any other row. A claim MUST present the handle with an active session (IA1 or better) before `claim_exp`, is compared in constant time, and is single use: on success `claim_hash` and `claim_exp` are cleared. A handle is not a principal credential (P1) and confers nothing until combined with a session. Sprouts born before O7 is resolved carry no handle and can never be claimed (P4 still holds).

**Contact-change undo token (Phase 1).** On a contact change the server draws `undo` = 32 CSPRNG bytes and `change_id` = 16 CSPRNG bytes, mails a link carrying `undo` (base64url, no padding) to the **old** address, and stores only `undo_hash = SHA-256("univrs.contact.undo.v1" 0x00 ‖ undo[32] ‖ change_id[16])` (71-byte message) with `undo_exp = changed_at + 72 h`. The token is single use.

**New secrets.** Every key, including `SPROUT_SEED_KEY_V1`, is 32 random bytes, stored as 64 hex in the environment and hex-decoded before use. Where derivation from a root is unavoidable, use HKDF (RFC 5869) with a distinct `info` per purpose, equal to the purpose's domain tag.

Test vectors for every Phase 0/1 derivation are in Appendix A.

## 5. Secrets, key management and the domain-tag registry [BETA]

### 5.1 Secrets

| Secret | Only purpose | Rotation | Phase |
|---|---|---|---|
| `SPROUT_SEED_KEY_V1` (fresh; replaces `SPIRIT_SECRET`) | Email-derived seed derivation, used by birth/claim code only | **Never** (rotated once before launch, §18 O1); offline backup held by the user, minimal access | 0 |
| `WITNESS_KEY` | Witness tokens | Any time (in-flight tokens die) | 0 |
| `TURNSTILE_SECRET` | Turnstile siteverify | Any time | 0 |
| `CONTACT_ENC_KEY` | Wraps per-user data keys and encrypts pending contacts | Re-wrap | 0 |
| `CONTACT_LOOKUP_KEY_V1` | `contact_id`, including per-contact rate-limit keys | Versioned; rehash in background | 0–1 |
| `OTP_PEPPER` | OTP verifiers | Any time (in-flight challenges die) | 1 |
| `RESEND_API_KEY` | Resend API (sender from the `MAIL_FROM` var, default `Imaginarium <spirit@mail.univrs.io>`) | Any time | 1 |
| `NEXUS_AUTH` | Worker → node Basic auth | Any time | existing |
| `PAIRWISE_KEY` | Pairwise subjects | Effectively never (changes every subject) | 3 |
| `ASSERTION_KEY` (Ed25519, `kid`) | Identity assertions | Overlapping `kid`s; published key set | 3 |

Secrets MUST live in Worker or node secret storage only: never in the repository, D1, logs or client code. `SPROUT_SEED_KEY_V1` MUST be referenced only by the birth and claim modules (ID-T04). A static check SHOULD enforce the same for every row above. `SPIRIT_SECRET` is **retired** once Phase 0 ships: no code path may read it, and it MUST be deleted from the Worker environment.

### 5.2 Domain-tag registry

Tags have the form `univrs.<area>[.<name>].v<N>`, are ASCII without 0x00, and are never reused for another purpose. A new version is a new tag. External tags from other RFCs (`vudo.world.state.v1`, `vudo.manifest.content.v2`) are listed for collision checking only.

| Tag | Primitive | Input after `tag 0x00` | Phase |
|---|---|---|---|
| `imagine.spirit.v1:` *(legacy, colon form)* | HMAC | norm_v1(email) | frozen |
| `witness:` *(legacy)* | HMAC | seed hex | retired in 0 |
| `univrs.sprout.id.v1` | SHA-256 | seed[32] | 0 |
| `univrs.witness.v1` | HMAC | challenge_id ‖ sprout_id ‖ exp | 0 |
| `univrs.contact.v1` | HMAC | kind 0x00 norm(contact) | 0–1 |
| `univrs.contact.enc.v1` | AES-GCM associated data | contact_id[32] ‖ key_version[1] (u8, `0x01` today); the same AAD binds both the contact ciphertext under the per-user DEK and the DEK wrap under `CONTACT_ENC_KEY` | 0–1 |
| `univrs.otp.v1` | HMAC | §4.2 | 1 |
| `univrs.session.v1` | SHA-256 | session_id[32] | 1 |
| `univrs.claim.v1` | SHA-256 | handle[32] ‖ sprout_id[32] | 0 (issue) / 1 (claim); blocked on O7 |
| `univrs.contact.undo.v1` | SHA-256 | undo[32] ‖ change_id[16] | 1 |
| `univrs.otp.binding.v1` | SHA-256 | binding[32] (`__Host-univrs_otp` cookie, 10 min) | 1 |
| `univrs.device.v1` | SHA-256 | device[32] (`__Host-univrs_device` cookie, 180 days sliding) | 1 |
| `univrs.pairwise.v1` | HMAC | aud 0x00 user_id | 3 |
| `univrs.identity.assertion.v1` | Ed25519 | dCBOR assertion | 3 |
| `univrs.cap.delegation.v1` / `.invocation.v1` / `.revoke.v1` | Ed25519 | dCBOR | 3–4 |
| `univrs.exec.receipt.v1` | Ed25519 | dCBOR receipt | 3 |
| `univrs.ns.genesis.v1` / `univrs.ns.op.v1` | SHA-256 / Ed25519 | dCBOR op | 4 |
| `univrs.spirit.name.v1` | Ed25519 | dCBOR name record | 4 |
| `univrs.spirit.status.v1` | Ed25519 | dCBOR yank record | 4 |
| `univrs.log.checkpoint.v1` | Ed25519 | dCBOR checkpoint | 4 |
| `univrs.provenance.rebuild.v1` | Ed25519 | dCBOR attestation | 4 |
| `univrs.commons.membership.v1` | Ed25519 | dCBOR record | 5 |

"dCBOR" means RFC 8949 deterministic CBOR with the encoding rules pinned as RFC 0003 §9.3 requires.

## 6. Credentials and assurance [BETA]

| Level | Credential | What it proves | Phase |
|---|---|---|---|
| **IA0** | None | Nothing. Anonymous birth, public reads | 0 |
| **IA1 (low assurance)** | Email OTP | Control of a mailbox *right now*. **Not phishing-resistant; not an authenticator in NIST terms** | 1 |
| **IA2** | Synced passkey (WebAuthn) | Possession of an AAL2-capable authenticator | 2 |
| **IA3** [FUTURE] | User-held Ed25519 principal key | Control of a key the user holds, verifiable offline | 2–3 |

Email OTP is labelled low assurance on purpose. NIST SP 800-63B-4 §3.1.3.1: "Email SHALL NOT be used for out-of-band authentication", although codes sent "to validate email addresses or … as recovery codes … are not authentication processes." Email OTP is acceptable for account creation, login to view one's own Sprouts, and claim (§15). It MUST NOT be the sole gate for publishing Spirits, binding author or namespace keys, changing contacts, or moving Saints.

**Step-up.** Those sensitive actions require a fresh verification: in Phase 1 an OTP (purpose `login`, to the primary address) within the last **1 hour** recorded as `stepped_up_until` (§7), matching ID-T18; a successful sign-in counts as step-up, and a step-up rotates the session ID; from Phase 2 a passkey assertion.

**OTP rules.**

- `POST /auth/otp`: Turnstile siteverify first (server-side; the widget alone protects nothing), then `norm_v1`, then `contact_id`. Limits per IP, per `contact_id` and global, all failing closed. Create `{challenge_id, purpose, code_mac, exp = now + 10 min}` and send through Resend. The response MUST be byte-identical whether or not the contact exists. The code MUST NOT appear in the email subject.
- `POST /auth/verify`: constant-time compare, single use, atomic attempt accounting with a D1 conditional update.
- **Failure cap.** The consecutive-failure counter lives in `contact_auth`, keyed by `contact_id` and independent of `users` (§7). The row is created on the **first challenge** for a contact, before any account exists, so guesses against a first-time address are capped exactly like guesses against an existing account; otherwise pre-signup takeover by OTP guessing is uncapped. Issuing a new code MUST NOT reset the counter (NIST §3.1.3.2: "Generating a new authentication secret SHALL NOT reset the failed authentication count"). Only a successful verification resets it. The rule applies to every purpose (`login`, `link`, `change`, `recover`), signup included. Cap 20, well under NIST's 100, with exponential backoff between failures (`locked_until`). At the cap the contact is locked and recovers via the §6 recovery rules.
- **Lockout griefing (0.1.4).** Each challenge is bound to the requesting browser (`otp_challenges.binding_hash`, tag `univrs.otp.binding.v1`); a code entered without its binding fails and touches no counter, and a browser's new code replaces only its own earlier one, so nobody else can supersede the owner's code. Every successful verification marks the browser a **known device** (`known_devices`, tag `univrs.device.v1`, 180-day sliding window, only for the account currently owning the contact). A known device is not held by its contact's lock; its failures count on the device alone (cap 10, then revoked), and it has its own per-contact code budget (5/h). Unknown devices keep the cap of 20 with backoff (ID-T06). When a contact locks, its owner is mailed at most once per 24 h (`contact_auth.lock_notice_at`), after the response so nothing leaks. Revoke-all and erasure revoke known devices; an email undo revokes devices used since the change. Residual risk: an owner on a new browser with no recovery address can still be kept out by an attacker who keeps spending the shared budgets. With these numbers an online attacker succeeds with probability at most 20/10⁶ per lockout cycle; the groundwork's "5 per code, counters reset" rule gives ≈20 %/year against a targeted address.

**Never:** passwords, SMS login (§19), plaintext codes, codes in logs.

**Contact change and recovery (Phase 1).**

- A contact change MUST require either an active session plus an OTP to the **new** address, or a passkey plus an OTP to the new address (Phase 2). It is a sensitive action, so it also needs step-up.
- The **old** address MUST be notified, with an undo link valid for **72 hours** (§4.2 undo token; the window follows did:plc's 72 h recovery window). Using it within 72 h reverts the change (the old contact is restored and the new one unlinked) and revokes every session created after the change. After 72 h the undo token MUST be refused.
- Users MAY register **two recovery addresses** (`user_contacts.is_recovery`); NIST §4.2.1: CSPs "SHALL allow the subscriber to establish at least two recovery addresses."
- Neither a change, an undo nor a recovery rewrites authorship (P6). `user_id`, claimed Sprouts and signatures are unchanged.

**Passkeys and principal keys (Phase 2).** Synced, discoverable passkeys for login and step-up. A user-held Ed25519 principal key is generated randomly on the client and **wrapped** with a key derived (HKDF) from the WebAuthn PRF output; the identity key MUST NOT be derived directly from PRF. Recovery codes carry ≥ 64 bits; emailed recovery codes expire within 24 h. Recovery addresses are defined above.

## 7. Sessions [BETA]

- Opaque `session_id` (§4.1), cookie `__Host-univrs_session; HttpOnly; Secure; SameSite=Lax; Path=/`. D1 stores only the tagged hash.
- Every state-changing request MUST carry a same-site `Origin`; others are rejected (ID-T15).
- Lifetime: absolute 30 days, idle 7 days (NIST 800-63B-4 §2.1.3: AAL1 overall timeout "SHOULD be no more than 30 days"). Sensitive actions follow the AAL2 posture, "no more than 24 hours" overall and inactivity "no more than 1 hour" (§2.2.3), tracked as `stepped_up_until`.
- Rotate the ID on login and on privilege change. Support per-session revoke, revoke-all and a session list. Revocation takes effect on the next request (OWASP: invalidate "at least on server side").

**Beta data model (informative).**

```sql
users(user_id TEXT PK, created_at, status /*active|locked|deleted*/, age_attested NULL)
contact_auth(contact_id TEXT PK, failed_count INT DEFAULT 0, locked_until INT NULL,
      last_failure_at INT NULL)  -- created on the first challenge; no FK to users
user_contacts(contact_id TEXT PK, key_version INT, user_id FK, kind /*email*/,
      enc_value BLOB, dek_wrapped BLOB, verified_at, is_recovery INT, norm_version INT)
otp_challenges(challenge_id TEXT PK, contact_id, purpose, code_mac BLOB,
      attempts INT, exp INT, used_at NULL, ip_bucket)
sessions(session_hash TEXT PK, user_id, created_at, last_seen, exp,
      stepped_up_until NULL, ua_hint, revoked_at NULL)
user_spirits(user_id, sprout_id, role /*owner*/, claimed_at, claim_method,
      visibility /*private|unlisted|public*/, PRIMARY KEY(user_id, sprout_id))
consents(contact_id, purpose /*newsletter*/, granted_at, text_version, source, withdrawn_at NULL)
contact_changes(change_id TEXT PK, user_id, old_contact_id, new_contact_id, changed_at,
      undo_hash, undo_exp, undone_at NULL)
user_events(user_id, surface, event, ref /*e.g. instance id*/, created_at)  -- operational
```

`spirits` (existing) gains `sprout_id`, `claimed_by`, `claim_hash` and `claim_exp` (Phase 0; the claim columns stay NULL until O7 resolves). The `seed` column is readable only by the birth and claim paths. `user_events` holds operational logs only: no plaintext contacts, and rows are deleted after a fixed retention period (proposal: 90 days).

## 8. Identity assertions [FUTURE: Phase 3, non-normative for beta]

```
assertion = dCBOR {
  v: 1, iss: "imagine.univrs.io", sub: subject@aud, aud, iat, nbf,
  exp,                 // exp - iat ≤ 15 min
  jti,                 // 16 random bytes
  kid,                 // ASSERTION_KEY id
  cnf?: holder_pubkey, // proof-of-possession binding
  amr: ["otp-email" | "passkey" | "principal-key"],
  claims: { … }        // never PII (P3)
}
sig = Ed25519(ASSERTION_KEY[kid], SHA-256("univrs.identity.assertion.v1" 0x00 ‖ dCBOR(assertion)))
```

A verifier MUST, in order: decode strictly (reject non-deterministic encodings and unknown `v`); resolve `kid` in the published key set (unknown → reject); verify the signature; check `aud` equals itself; check `nbf ≤ now < exp` with bounded skew; reject a `jti` already in its replay cache until `exp`; check the subject against gossiped revocations; then evaluate the required capability (§9). Signature validity alone authorizes nothing (P2). Previously issued, unexpired assertions MUST verify with imagine offline (ID-T27).

## 9. Capabilities, delegation and invocation [FUTURE: Phase 3–4, non-normative for beta]

The existing fuel rule is attenuation: a request may lower, never raise, the signed fuel budget. This section generalises it.

```
delegation = dCBOR { iss, aud, sub: resource (package_hash | ns/name), cmd,
                     fuel_max, host_caps: [world_*…], nbf, exp, nonce,
                     prf: [hash(parent delegation)…] }
invocation = dCBOR { iss, aud: node, cap: hash(delegation), args, fuel, nonce, iat }
```

Attenuation rules (P5), each checked at every link of the `prf` chain:

1. `aud` of the parent equals `iss` of the child.
2. Resource and `cmd` are equal to or narrower than the parent's.
3. `fuel_max` is ≤ the parent's; the effective run budget is min(invocation `fuel`, every `fuel_max` in the chain, signed manifest `resources.fuel`).
4. `host_caps` is a subset of the parent's and of the capabilities the signed manifest declares.
5. `[nbf, exp]` lies inside the parent's window.

Revocation is a signed `/ucan/revoke`-style record naming the delegation hash. Following UCAN, "Revocations MUST be irreversible". Revocations are gossiped on Nexus and verifiers MUST check them at invocation time. Format: RFC 0003 CBOR and domain-tag discipline, adopting UCAN's semantics (audience-bound, signed invocation, proof chain by hash) rather than a JWT or JSON stack.

**Entitlements.** Paid entitlements SHOULD be delegations audience-bound to the buyer's principal key, so a leaked token is useless without that key. Public content-addressed wasm cannot be copy-protected: entitlements gate execution and hosting on commons nodes and access to paid services, not possession of bytes. Authorship ("who signed") is settled by namespace records (§10), not by delegation chains; capabilities only answer "who may do what" (the lesson of Nostr NIP-26).

## 10. Namespaces, name records and yanking [FUTURE: Phase 4, non-normative for beta]

### 10.1 Namespace ≠ key

Today the author key *is* the namespace: losing it orphans the namespace, and compromising it allows publishing forever. Following did:plc (priority-ordered rotation keys, a 72 h recovery window), KERI (pre-rotation via `next_digest`) and TUF (delegated, thresholded roles):

```
namespace_op = dCBOR { type: "univrs.ns.op.v1", prev: hash | null,
  signing_keys: [ed25519…],          // may sign name records
  rotation_keys: [recovery, primary],// priority order; may change keys
  next_digest?: SHA-256(next_rotation_pubkey),
  handles?: ["alice.example"],       // optional, bidirectionally verified
  sig }
```

A higher-priority rotation key MAY override a lower-priority op within 72 h. Legacy names `<64-hex>/name@v` stay valid forever as **legacy namespaces** whose only key is the author key; a creator upgrades by signing a genesis op with that key, after which resolvers prefer `ns:<namespace_id>/name@v`.

### 10.2 Signed name records

Each DHT value becomes `dCBOR {ns, name, version, package_hash, seq, iat}` signed under `univrs.spirit.name.v1` by a current signing key. Resolvers MUST reject a record whose `seq` is lower than one already seen. **A bound `name@version` is immutable**: a second hash for the same `name@version` is evidence of compromise, not an update, and MUST be flagged. Until then, the existing manifest check (§1 fact 3) remains the defence against substitution.

### 10.3 Yank

A yank is a signed status record `{ns, name, version, status: yanked | deprecated | compromised, reason}`. Name resolution warns on or refuses yanked versions; **`summon <hash>` still runs**, with a warning if the hash appears in a `compromised` record. Nodes MAY refuse to host compromised hashes; they MUST NOT reinterpret what a hash means (RFC 0003 I10). Key revocation is not retroactive: signatures made before a rotation stay valid as of their log position (P6, §11).

## 11. Transparency log [FUTURE: Phase 4, non-normative for beta]

Nexus nodes maintain or witness an append-only Merkle log of namespace ops, name records and status records, with signed checkpoints (`univrs.log.checkpoint.v1`) and inclusion proofs, in the manner of Sigstore Rekor. Creators run monitors on their own namespaces, which turns silent key compromise into detectable compromise. The log supplies the "signed at" position bare Ed25519 lacks. The log MUST NOT contain contacts or `user_id` (P3); Sigstore's own documentation notes that the OIDC email "appears there", which is the failure to avoid.

## 12. Provenance and rebuild attestations [FUTURE: Phase 4, non-normative for beta]

Wrap reproducible builds (e.g. `sprout.wasm` via `build.sh`) as an in-toto Statement with an SLSA Provenance v1 predicate whose `subject` is the wasm SHA-256 and whose `buildDefinition` names the DOL commit and toolchain. Independent commons nodes rebuild and sign "same hash" (`univrs.provenance.rebuild.v1`). A provenance digest that mismatches the wasm MUST be rejected. Provenance proves where bytes came from, not that they are benign: the VUDO sandbox, fuel limits and capability-gated host ABI remain the safety boundary.

## 13. Commons membership and execution receipts [FUTURE: Phase 3–5, non-normative for beta]

- **Membership:** `dCBOR {principal | node, commons_id, role, capabilities, status, iat, exp}` signed by a commons root that is threshold-keyed (TUF-style: root offline, threshold ≥ 2). A node identity change requires a new membership record; expired or threshold-revoked memberships are rejected.
- **Beta attribution (Phases 1–2, [BETA]):** imagine records `user_id → instance` in D1 `user_events` when a signed-in user summons or witnesses (operational only, no plaintext contacts, retention as in §7). Nodes learn nothing about users. The target replaces this with signed invocation capabilities (§9) plus node execution receipts naming pairwise subjects (below).
- **Execution receipts:** a node signs `dCBOR {instance, package_hash, invoker: subject@node, fuel_used, final_state_hash}` under `univrs.exec.receipt.v1`. Receipts give VUDO attribution without the node learning `user_id`, and the rendering-off state hash (RFC 0004 §2.6) lets any other node check the result.
- **Saints:** a Saints account is separate from author and node keys. Beta: no Saints. When introduced: credits only to verified contacts, per-contact issuance caps, no transfers before passkeys.

## 14. Privacy [BETA except where tagged]

- **Pairwise subjects** [FUTURE]: imagine knows `user_id`; VUDO, the marketplace and each node receive only `subject@aud` (OIDC `pairwise`: "MUST NOT be reversible by any party other than the OpenID Provider"). Public creator identity is opt-in, through a namespace record, never inferred from an account.
- **Visibility:** `private` (requires authorization), `unlisted` (reachable by exact `sprout_id`, excluded from listings), `public` (listed; seed revealed for full replay). New Sprouts default to **unlisted**. Share pages publish `{sprout_id, package_hash, ticks, state_hashes}`; because the Sprout state body contains the 256-bit seed, a state hash is a hiding commitment to it and verifiability survives without revealing the seed.
- **Entropy rule (also proposed for RFC 0003):** any secret or personal input that enters a hashed world state MUST carry ≥ 128 bits of entropy or be blinded.
- **Already-shared URLs** (`/spirit/<seed>`) are public. They keep working, and the privacy notice says so.
- **Erasure:** contacts are encrypted under per-user data keys. Erasure destroys the key (crypto-shredding), deletes the `users` and `user_contacts` rows and records an erasure event without PII. Spirits, namespaces and logs reference only P3-permitted identifiers. An email-derived Spirit is **deleted entirely** on erasure (its row, seed, `sprout_id` and witness record): `sprout_id` is a hash of a seed keyed from the email, so whoever holds `SPROUT_SEED_KEY_V1` could recompute it from a guessed address, which makes it pseudonymous, not anonymous. Signing up again with the same address regrows the identical Sprout deterministically, and it is witnessed afresh. Anonymously born Spirits hold nothing email-derived and are released unclaimed and private. Whether crypto-shredding equals legal erasure is unsettled (EDPB Guidelines 01/2025 on pseudonymisation), so real deletion MUST be used wherever data is mutable. **Legal review required.**
- **Subscribers:** encrypted at rest with a `contact_id` lookup and consent provenance (source, time, text version). Never used for authentication; not auto-converted to users (§15).
- **Minors:** the intended audience MUST be decided before public signup. If general: a self-attested age gate at signup, no data beyond email, minors excluded from Saints and payouts, no age verification in beta. Jurisdiction-specific obligations (e.g. COPPA for under-13s in the US) **require legal review** before launch.

## 15. Migration and claim [BETA]

1. Freeze `norm_v1` exactly as implemented (§4.2).
2. Backfill `spirits.sprout_id` for every row.
3. Treat every existing row as **unclaimed** (`claimed_by NULL`), whoever witnessed it.
4. **Anonymous births:** an anonymously born Sprout stays unclaimed until its birther presents its claim handle (§4.2) with an active session within 30 days. The handle is proposed pending §18 O7; until O7 resolves, no claim of anonymous births ships and Phase 0 code implements no claim path. Whatever O7 decides MUST NOT use the seed or `sprout_id` as the proof (P1).
5. **Legacy claim (MUST):** only after successful OTP for email *E*, the server computes the email-derived seed for `norm_v1(E)` (§4.2). If a `spirits` row exists for it, insert `user_spirits(user_id, sprout_id, 'owner', now, 'otp-email-v1', 'unlisted')`. The client never supplies a seed to claim. A squatter's earlier witness does not block the claim; the bytes are identical by determinism, and the original witness metadata is kept as operational history only.
6. A second verified email may claim a second Sprout. Users may own several.
7. Unlisting after a claim hides a Sprout from listings but cannot recall URLs already shared; users are told this plainly.
8. Subscribers are not auto-converted. One re-consent-and-verify mail; only a verified click creates `consents` or `users` rows.

**Production scope.** With 3 subscribers (all the owner's) and 0 witnessed Spirits (§1), steps 2–5 are a no-op in production today. They remain normative because staging and development data exist, and because the rule must hold if witnessing is re-enabled before Phase 1. Because the seed key was rotated (§18 O1), any staging or development row born under `SPIRIT_SECRET` no longer matches its email and cannot be claimed by step 5; such rows are test data and MAY be deleted.

## 16. Threat model

| Threat | Asset | Mitigation | Phase |
|---|---|---|---|
| Summon oracle: squatting, de-anonymisation | Ownership, privacy | Anonymous birth; no email-derived seed before verification; P4; fail-closed limits; Turnstile | 0 |
| Online OTP guessing | Account | Non-resetting cap 20, backoff, per-contact limits | 1 |
| Pre-signup account takeover by OTP guessing | Account not yet created | `contact_auth` counter created on the first challenge, independent of `users`; same cap and backoff for signup | 1 |
| Contact-change hijack (stolen session) | Account | Step-up + OTP to new address; old address notified; 72 h undo revoking later sessions | 1 |
| Stolen claim handle | Unclaimed anonymous Sprout | Handle needs an active session; single use; 30-day expiry; only its hash stored | 1 |
| D1 dump | Contacts, OTPs, sessions | Encrypted contacts, peppered OTP MACs, hashed session IDs | 0–1 |
| Mailbox compromise, real-time OTP phishing | Account | IA1 label; step-up; passkeys for value actions; new-login notices | 1–2 |
| `SPROUT_SEED_KEY_V1` leak | Seed confidentiality for every email | Seed is never a credential (P1); ownership only by claim; isolation; fresh key held outside tooling (§18 O1) | 0 |
| Session theft / CSRF | Account | `__Host-`, HttpOnly, SameSite=Lax, Origin checks, rotation, revoke | 1 |
| Author key compromise | Namespace integrity | Rotation keys, recovery window, monitors, immutable versions, yank | 4 |
| Author key loss | Namespace continuity | Higher-priority recovery keys; legacy upgrade path | 4 |
| DHT name poisoning | Name resolution | Today: manifest check prevents substitution (DoS remains). Phase 4: signed records, `seq`, immutable versions | now / 4 |
| Malicious Spirit with valid provenance | Hosts, users | Sandbox, fuel, host-capability gating; rebuild attestations | ongoing |
| Assertion replay or wrong audience | Node authority | `aud`, `exp ≤ 15 min`, `jti` cache | 3 |
| Delegation exceeding scope | Execution authority | Attenuation checks at every link; monotone `fuel_max` | 3–4 |
| Cross-service correlation | Privacy | Pairwise subjects; P3 | 3 |
| Sybil farming of Saints | Economy | Verified-contact caps; no transfers before passkeys | 4 |
| Rogue node | Result integrity | Membership, signed receipts, cross-host state-hash checks | 3–5 |
| Erasure vs immutable logs | Compliance | P3; crypto-shredding plus real deletion | 1 |
| Email-provider compromise or outage | Login availability | Dedicated sending subdomain; passkeys from Phase 2 remove dependence | 1–2 |

## 17. Conformance suite and freeze gates

### 17.1 Freeze gates

| Phase | Scope | Freeze gate (MUST pass) |
|---|---|---|
| **0** (in progress) | Anonymous birth, key separation, `sprout_id`, `claimed_by`, fail-closed limits + Turnstile, encrypted pending contacts and subscribers. No claim code | ID-T01–T04 + vectors A.1, A.3, A.4 (and A.2 where Phase 0 keys limits or pending contacts by `contact_id`). **Blocked on O7:** Freeze 0 does not pass until O7 is resolved and vector A.6 is frozen; no claim of anonymous births ships before then |
| **0.5** | dol/vudo pin hygiene tracked in RFC 0004 | Existing RFC 0003 suites |
| **1** (beta auth) | Email OTP via Resend, sessions, the §7 tables, claim, consent, contact change with 72 h undo, beta attribution (§13). **Then, still within Phase 1, the W0 Phase-2 live run**, which follows beta auth | ID-T05–T18, ID-T41–T42 + vectors A.2, A.5, A.6, A.7. Freezes §3–§7 and §15 |
| **2** (strong auth) | Passkeys, step-up, recovery codes, optional PRF-wrapped principal key | ID-T19–T22 |
| **3** (protocol) | Assertions, pairwise subjects, offline verification, revocation gossip, receipts | ID-T23–T30. Freezes §8, §9 core |
| **4** (marketplace) | Namespaces, signed name records, log, yank, provenance, entitlements, Saints | ID-T31–T38. Freezes §10–§12 |
| **5** (commons) | Membership, threshold root, governance | ID-T39–T40. Freezes §13 |

After a gate passes, changes to the frozen semantics require a new tag version (§5.2), never an in-place change.

### 17.2 Tests

- **ID-T01** `/summon` returns nothing derived from the submitted email (no email-derived seed, no token over one).
- **ID-T02** Witnessing creates no `user_spirits` row and sets no `claimed_by`.
- **ID-T03** With the limiter backend unavailable, `/summon` and `/witness` return 503 (fail closed).
- **ID-T04** `SPROUT_SEED_KEY_V1` is referenced only by the birth and claim modules (static check); a witness token under `SPIRIT_SECRET`, or past `exp`, or with a reused `challenge_id`, is rejected.
- **ID-T05** OTP request responses are byte-identical for existing and new contacts.
- **ID-T06** A new code does not reset the `contact_auth` failure counter; the contact locks at the cap. The same holds for a contact with **no `users` row** (first-time signup): 20 failures across any number of codes lock it.
- **ID-T07** A `login` code fails for `change`; a code fails at `exp` + 1 s; a used code fails on reuse.
- **ID-T08** A D1 dump contains no plaintext email or code (scan).
- **ID-T09** Normalisation and derivation match Appendix A; the email-derived seed matches A.3.
- **ID-T10** Same email on two devices → one `user_id`, two sessions.
- **ID-T11** Revoking one session leaves the other valid; revoke-all invalidates both on the next request.
- **ID-T12** OTP for *E* claims exactly the Sprout derived from *E*; a squatter's witness does not block it; an anonymous Sprout is claimed only with its claim handle.
- **ID-T13** An email change requires a session or passkey plus OTP to the new address, keeps `user_id` and Sprouts, and notifies the old address. The undo link at 72 h − 1 s reverts the change and revokes sessions created after it; at 72 h + 1 s it is refused; a second use is refused.
- **ID-T14** One user owns several Spirits.
- **ID-T15** A POST without a same-site `Origin` is rejected.
- **ID-T16** Anonymous access by `sprout_id` follows visibility (`private` rejected; `unlisted` resolvable but unlisted).
- **ID-T17** A missing, expired or reused Turnstile token is rejected server-side.
- **ID-T18** A sensitive action without step-up within 1 h is rejected; an IA1-only session cannot publish or bind keys.
- **ID-T19** Passkey registration and step-up succeed.
- **ID-T20** Device loss recovers via a recovery code or a second recovery address, without changing authorship.
- **ID-T21** An emailed recovery code older than 24 h fails.
- **ID-T22** A PRF-wrapped principal key fails to unwrap with the wrong credential.
- **ID-T23** Assertion vectors: fixed dCBOR bytes, tag and signature.
- **ID-T24** Expired and `nbf`-future assertions are rejected.
- **ID-T25** Wrong-`aud` assertions and replayed `jti`s are rejected.
- **ID-T26** An unknown `kid` is rejected; a revoked subject is rejected after gossip.
- **ID-T27** With imagine unavailable, previously issued valid assertions still verify offline.
- **ID-T28** Pairwise subjects differ across audiences and are stable within one.
- **ID-T29** A delegated `fuel_max` above the parent's, or a `host_caps` superset, is rejected.
- **ID-T30** A revoked delegation is rejected at invocation; revocation cannot be undone.
- **ID-T31** A modified package hash is rejected (existing).
- **ID-T32** The same `name@version` with a different hash is flagged as compromise.
- **ID-T33** A name record with lower `seq` is rejected.
- **ID-T34** A rotation by a lower-priority key is overridden within the window.
- **ID-T35** Signatures made before a rotation still verify at their log position.
- **ID-T36** A yanked version refuses name resolution; `summon <hash>` still runs with a warning.
- **ID-T37** A provenance digest that mismatches the wasm is rejected.
- **ID-T38** A bound entitlement presented by a non-audience key is rejected.
- **ID-T39** A node identity change requires a new membership record.
- **ID-T40** An expired or threshold-revoked membership is rejected.
- **ID-T41** Claim handle: the correct handle with an active session before `claim_exp` claims the Sprout (A.6). Rejected: no session; a wrong handle; a valid handle for another `sprout_id`; after 30 days; on reuse. D1 contains `claim_hash` but never the handle.
- **ID-T42** A user can register two recovery addresses, and recovery through either keeps `user_id` and authorship.

ID-T41 and ID-T42 were added in 0.1.1; they are Phase 1 tests.

## 18. Open issues

- **O1 (resolved 2026-12-06): rotate the seed key before launch.** The user generated a fresh `SPROUT_SEED_KEY_V1` (32 random bytes, hex in the environment), holds its offline backup, and set it in Cloudflare directly, so the key never passed through tooling. It was rotated before any witnessed Spirit existed (0 witnessed; 3 subscribers, all the owner's), so no Sprout changed. It is permanent from here on. `SPIRIT_SECRET` is retired once Phase 0 ships (§5.1).
- **O2 (resolved 2026-12-07): seed source for a verified signup with no anonymous Sprout.** Email-derived: a verified user's lasting Sprout is born from `HMAC-SHA256(SPROUT_SEED_KEY_V1, "imagine.spirit.v1:" ‖ norm_v1(email))`, so the same verified email always grows the same Spirit (the product's original "your email is your Spirit" promise). This is safe only because derivation now happens after OTP verification: the seed is never returned for an unverified email, closing the Phase 0 oracle and squatting hole. Anonymous births stay random. `SPROUT_SEED_KEY_V1` remains referenced only by the lasting-Spirit module (ID-T04).
- **O3:** transparency-log witnessing with four nodes (all operated by one party today).
- **O4:** Saints settlement law; entitlement resale (requires issuer cooperation).
- **O5:** marketplace name and audience (the "Imaginarium" name also refers to the tarot.univrs.io parlor). Identity only requires that the marketplace be a distinct audience.
- **O6:** audience decision for minors (§14).
- **O7:** how an anonymous birth is bound to its birther for a later claim. The proposal is the claim handle (§4.2, A.6, ID-T41). **Blocks Freeze 0** (§17.1).

## 19. Decisions log

| Date | Decision | By |
|---|---|---|
| 2026-12-06 | Phase 1 email provider: **Resend**, on a dedicated sending subdomain with SPF, DKIM and DMARC; transactional and marketing streams separate; bounce/complaint webhooks feed `consents` | user |
| 2026-12-06 | **No SMS login, ever**, in beta. Phone at most a later recovery address | user |
| 2026-12-06 | **Anonymous birth until verification** (random server seed, no email linkage) | user |
| 2026-12-06 | RFC 0005 lives in univrs-dol `worlds/RFC/` | user |
| 2026-12-06 | Random `user_id`; `contact_id` keyed lookup; Sprout linked to the account, never the account (P1) | groundwork, adopted in this draft |
| 2026-12-06 | Opaque server-side sessions, not stateless HMAC tokens | groundwork, adopted in this draft |
| 2026-12-06 | **Fresh `SPROUT_SEED_KEY_V1`**: 32 random bytes, hex in env, hex-decoded for use; generated by the user with an offline backup they hold; set in Cloudflare by the user, never through tooling; rotated before any witnessed Spirit existed; permanent from here on. `SPIRIT_SECRET` retired once Phase 0 ships (§18 O1) | user |
| 2026-12-06 | **User review (0.1.1):** (1) restored the groundwork's contact-change rules: session or passkey + OTP to the new address, 72 h undo that also revokes later sessions, two recovery addresses, no authorship rewrite; (2) specified the claim handle (tag, layout, client-held, hash-only storage, 30 days, single use, vector A.6, ID-T41) and blocked Freeze 0 on O7; (3) moved the OTP failure counter to `contact_auth`, keyed by `contact_id` and created on the first challenge, closing pre-signup takeover; **the groundwork README had the same gap** (its counter sat on `users`); (4) restored beta attribution (`user_events`) and the W0 Phase-2 live run sequencing | user |
| 2026-12-06 | New share route `/sprout/<sprout_id>`; `/spirit/<seed>` stays seed-only (§4.1) | coordinator |
| 2026-12-07 | **O2: email-derived seeds for verified users**, derived only after OTP verification; anonymous births stay random (§18) | coordinator, per the user's original wish |
| 2026-12-07 | **Phase 1b (0.1.3):** step-up window is 1 h (§6 said 10 min, contradicting ID-T18 and §7); on erasure the email-derived seed is wiped and Spirits are released unclaimed/private; sign-in records `terms` + `transactional` consents (`imagine.signin.terms.v1`), `newsletter` only when ticked (`imagine.newsletter.v1`); an email change or recovery address never grows or claims a new lasting Spirit; a successful sign-in through any of an account's addresses clears locks on all of them (lockout-griefing mitigation) | user (erasure, consent wording); coordinator (rest) |
| 2026-12-07 | **Correction (0.1.4):** 0.1.3 kept the `sprout_id` and witness record of an erased email-derived Spirit and called it anonymous; it is recomputable from the email with `SPROUT_SEED_KEY_V1`. Erasure now deletes the email-derived Spirit entirely; re-signup regrows it and witnesses it again (found by the legal review packet) | user |
| 2026-12-07 | **Lockout griefing (0.1.4):** requester-bound challenges, known devices, lock notice (§6); "one live code per browser" instead of a per-contact live-code cap, which an attacker with several browsers could crowd out | coordinator; user approved closing the gap |
| 2026-12-07 | Mail secret named `RESEND_API_KEY` (was `EMAIL_API_KEY`); `contact.enc` AAD key version is one byte, `0x01`; the DEK wrap reuses the same AAD (§5) | as built, Phase 1a (imagine #13) |

## Appendix A. Test vectors (Phase 0/1)

**All keys below are TEST-ONLY. They MUST NOT be deployed.** Computed with Node 22 (`node:crypto`, the Worker's semantics) and cross-checked with Python `hmac`/`hashlib`.

| Name | Value |
|---|---|
| `SPROUT_SEED_KEY_V1` (test) | `606162…7f` (bytes 0x60–0x7f), hex-decoded as specified |
| `SPIRIT_SECRET` (retired keying, regression only) | UTF-8 string `TEST-ONLY sprout seed key v1, never deploy` |
| `CONTACT_LOOKUP_KEY_V1` (test) | `000102…1f` (bytes 0x00–0x1f) |
| `WITNESS_KEY` (test) | `202122…3f` (bytes 0x20–0x3f) |
| `OTP_PEPPER` (test) | `404142…5f` (bytes 0x40–0x5f) |
| `challenge_id` (test) | `a0a1a2a3a4a5a6a7a8a9aaabacadaeaf` |
| `exp` (test) | `1796601600` (2026-12-07T00:00:00Z) |

### A.1 `norm_v1`

| Input (JSON string) | Output | Output UTF-8 hex |
|---|---|---|
| `" A@B.com "` | `a@b.com` | `6140622e636f6d` |
| `"\tAlice.Smith+Tag@Example.COM\r\n"` | `alice.smith+tag@example.com` | `616c6963652e736d6974682b746167406578616d706c652e636f6d` |
| `"\u00a0Bob@X.io\ufeff"` | `bob@x.io` | `626f6240782e696f` |
| `"\u00c9LODIE@Exemple.FR"` (composed) | `élodie@exemple.fr` | `c3a96c6f646965406578656d706c652e6672` |
| `"E\u0301LODIE@Exemple.FR"` (decomposed) | `e\u0301lodie@exemple.fr` | `65cc816c6f646965406578656d706c652e6672` |

The last two rows look identical but differ in bytes: `norm_v1` does not apply NFC.

### A.2 `contact_id`

| Email | Message hex | `contact_id` |
|---|---|---|
| `" A@B.com "` | `756e697672732e636f6e746163742e763100656d61696c006140622e636f6d` | `1c829a696a4b14213bbaa130b6df078ea6dcf7ac6b90793afee104540aabfbd6` |
| `"\u00c9LODIE@Exemple.FR"` | `756e697672732e636f6e746163742e763100656d61696c00c3a96c6f646965406578656d706c652e6672` | `a681fec3fcf8017938c54574c59d142b3950d18879b71c5be1a672f14dd82844` |

### A.3 Seeds and `sprout_id`

| Seed source | Seed (hex) | `sprout_id` |
|---|---|---|
| **Email-derived (normative)**, `SPROUT_SEED_KEY_V1` = bytes 0x60–0x7f, email `" A@B.com "` | `cfbd0b27f46a5a1e269c9b8efbedd9308b1d53d77c3bde050b8cc57eeb915f9c` | `ba618fd50653948a122cfdbbcbad710ec26de467c3279725f92f9362aafd8230` |
| Anonymous, fixed test seed | `000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f` | `1337e753ac76f5ca60069a8f1c33a2796aa4d191cdd3518d68bc07169b1cd26c` |
| Retired `SPIRIT_SECRET` keying (UTF-8 env string), email `" A@B.com "`, **regression only** | `ac5e0ed1dbcfda966f2f598d2fdf8d128f67fbd2c1a0d840288eadea4d4b2eda` | `1196edbdb8b6d9d337c14647629aa9b01207b0bf02c216fbcd59918ebac74555` |

Retired `"witness:" + seed` token for the regression seed, same retired keying, regression only: `ddd6bc93bd4dc856b90f9d25a0269079b004f96684164e21fbaa7d6993a72a8b`.

### A.4 Witness token v1

For the anonymous test seed (`sprout_id` `1337e753…cd26c`), the test `challenge_id` and `exp`:

- Message (74 bytes): `756e697672732e7769746e6573732e763100` `a0a1a2a3a4a5a6a7a8a9aaabacadaeaf` `1337e753ac76f5ca60069a8f1c33a2796aa4d191cdd3518d68bc07169b1cd26c` `00f7156b00000000`
- Token: `f6b7e08c775a708e153d438cae0acdb1cd00d993f9a3b0af9d4e3c542738fa86`

### A.5 OTP MAC

`contact_id` from A.2 (`a@b.com`), the test `challenge_id`, code `042917`:

| Purpose | Message (69 bytes, hex) | `code_mac` |
|---|---|---|
| `login` (0x01) | `756e697672732e6f74702e763100` `a0a1a2a3a4a5a6a7a8a9aaabacadaeaf` `01` `1c829a696a4b14213bbaa130b6df078ea6dcf7ac6b90793afee104540aabfbd6` `303432393137` | `e6e62b20881925d61190dee6a3c86d8e31531d017cf450ca9f58ad8f81654b96` |
| `change` (0x03) | same with `03` | `28dafbeed389ef14d6ebef45f66a8b5977ca4456738d05d0682b6e3f70f6dc34` |

The two MACs differ only by the purpose byte, which is the property ID-T07 tests.

### A.6 Claim handle (proposed; frozen when O7 resolves)

Test `handle` = bytes 0xc0–0xdf, for the anonymous test Sprout (`sprout_id` `1337e753…cd26c`):

- Handle as sent to the client (base64url, no padding): `wMHCw8TFxsfIycrLzM3Oz9DR0tPU1dbX2Nna29zd3t8`
- Message (80 bytes): `756e697672732e636c61696d2e763100` `c0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedf` `1337e753ac76f5ca60069a8f1c33a2796aa4d191cdd3518d68bc07169b1cd26c`
- `claim_hash`: `fcaee1e1b842c6bbd6afb37e4c2c0afd723afbe7bfc00aff487c2b40689dd7ff`

### A.7 Contact-change undo token

Test `undo` = bytes 0xe0–0xff, test `change_id` = bytes 0xb0–0xbf:

- Undo token as mailed (base64url, no padding): `4OHi4-Tl5ufo6err7O3u7_Dx8vP09fb3-Pn6-_z9_v8`
- Message (71 bytes): `756e697672732e636f6e746163742e756e646f2e763100` `e0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfeff` `b0b1b2b3b4b5b6b7b8b9babbbcbdbebf`
- `undo_hash`: `fffdf18ec85116fd647e55c0c29e65b4f074d2dbd0eb1cb2b8c13007970c640f`

## Appendix B. Implementation homes

- **Phases 0–2:** the imagine Worker (`src/lib/server/`) and its D1. No node change.
- **Phase 3+ candidate: `univrs-identity`** (`src/`). It already provides Ed25519 keypairs (`keypair.rs`), public keys and signatures with hex/base58/base64 and PeerId encodings (`signature.rs`), encrypted key storage (scrypt + ChaCha20-Poly1305, `storage.rs`) and wasm bindings for sign/verify in the browser (`wasm.rs`). Its `SignedClaim` (`claims.rs`) signs `serde_json` bytes with no domain tag, no `aud`, `jti` or `kid`, and is **not** conformant with §8 or RFC 0003 §9.4. Phase 3 SHOULD add a separate dCBOR assertion and capability module there rather than extend `SignedClaim`, and the same crate compiled to wasm can verify assertions in `/play` the way the browser already verifies `SignedPackage`.
