# The Seed of Identity

> A plain-language guide to Univrs identity: what is live today, how it works, and why it is the foundation for the whole ecosystem.
>
> Normative source: [RFC 0005: Principal Identity, Credentials & Delegated Authority](../RFC/0005-principal-identity.md). Where this guide and the RFC disagree, the RFC wins.
>
> Status: 2026-12-07. Phases 0, 1a and 1b are live on [imagine.univrs.io](https://imagine.univrs.io).

---

## 1. Why identity, and why now

Univrs runs **Spirits**: small deterministic programs (worlds) that run the same way in your browser and on the Nexus network. The same Spirit with the same input always reaches the same state. Any node can re-run it and check.

Determinism lets us verify *what happened*. It says nothing about *who* asked for it, *who owns* the result, or *who may publish* the next version. As soon as people can sign in, own Spirits, publish to a marketplace and spend credits, every one of those actions needs an answer to "who did this, and were they allowed to?"

The first version of imagine.univrs.io got this wrong in an instructive way. It turned an email address straight into a Spirit and handed back the Spirit's secret seed, with no check that you owned the address. Anyone could:

- **squat**: grow and claim the Spirit for somebody else's email before they did, and
- **de-anonymise**: guess which email belonged to a shared Spirit page by trying candidate addresses.

No real users were affected (the only addresses were the operator's own), but it showed that identity has to come first. RFC 0005 is the design that closes that hole and gives the ecosystem one consistent answer to "who".

## 2. Five ideas to remember

These are the RFC's invariants in everyday language. Everything else follows from them.

| # | Idea | Why it matters |
|---|---|---|
| 1 | **Your account, your email and your Spirit are three different things.** A Spirit is never an identity (P1). | Losing or sharing a Spirit link never gives anyone your account. |
| 2 | **Watching is not owning.** Witnessing a Spirit's birth proves it grew correctly, not who owns it (P4). | Nobody can "squat" your Spirit by witnessing it first. |
| 3 | **Your email never goes anywhere public** (P3). | Spirit pages, network records and logs carry only opaque IDs and public keys. |
| 4 | **Every secret has exactly one job** (P7). | A leak of one key damages one thing, and keys that must rotate can rotate. |
| 5 | **Authority can only shrink as it is passed on** (P5), **and recovery never rewrites history** (P6). | Delegating to a Spirit can never grant more than you have; recovering an account never changes who signed what. |

## 3. What is live today

### Phase 0: close the hole (live 2026-12-06)

- **Anonymous birth.** Before you prove anything, a Spirit is born from a **random** seed with no link to any email. Nothing about your email can be learned from it.
- **Witness tickets.** To ask the network to witness a birth, the browser needs a single-use, time-limited ticket signed with a dedicated `WITNESS_KEY`. A ticket works once, for one Spirit, before it expires.
- **Fail-closed limits.** If the rate limiter is unavailable, requests are refused, not waved through. Cloudflare Turnstile (the "guardian") screens bots before any work is done.
- **No silent mailing list.** The old "subscribe" endpoint that stored emails without consent was removed. Pending contacts are stored encrypted.

### Phase 1a: sign in, and a Spirit that lasts (live 2026-12-07)

- **Email sign-in by code.** You enter your email and receive a 6-digit code (from `spirit@mail.univrs.io`, via Resend). The code expires in 10 minutes and works once.
- **Guessing protection.** Each address allows 20 wrong codes in total. Asking for a new code does **not** reset the count, and the count exists before an account does, so a brand-new signup cannot be brute-forced either.
- **No account probing.** The response to "send me a code" is identical whether or not the email already has an account.
- **Sessions you control.** Signing in creates a server-side session in a locked-down cookie (`__Host-univrs_session`, HttpOnly, SameSite). It lasts at most 30 days, ends after 7 idle days, and can be revoked one device at a time or everywhere at once.
- **Your lasting Spirit.** Once your email is verified, and only then, your lasting Spirit is grown from a seed derived from that email. The same verified email always grows the same Spirit. Because the seed is only produced *after* you prove you own the address, the Phase 0 oracle stays closed.
- **Your Spirits page (`/me`).** It lists the Spirits you own. Each is `private`, `unlisted` (reachable by link) or `public` (listed).

### Phase 1b: stay in control of your account (live 2026-12-07)

- **Step-up.** Sensitive actions (changing your email, adding recovery addresses, deleting your account) need a code from the last hour.
- **Change your email** with a code sent to the new address. Your old address is told, and gets a **72-hour undo** link that reverts the change and signs out any session created after it. Your account and Spirits stay the same.
- **Two recovery addresses**, each verified by code, that sign in to the same account.
- **Consent you can see.** Signing in records that we may email you codes and account notices, and nothing else. The newsletter is a separate, unticked box.
- **Lockout protection.** A code only works in the browser that asked for it, so nobody else can guess it or replace it. Browsers you have signed in on before keep working even if someone locks your address by guessing, and you are emailed when that happens. Signing in through any of your addresses clears the lock.
- **Delete your account** yourself. Your email becomes permanently unreadable and is deleted, the Spirit grown from your email is deleted entirely, and Spirits born anonymously are released. Nothing derived from your email is kept. Sign up again with the same email and the same Spirit regrows.

The first real end-to-end sign-in was verified in production on 2026-12-07: account created, email stored encrypted, session issued, lasting Spirit grown from the email and witnessed by the network as **identical**.

## 4. How sign-in works

```mermaid
sequenceDiagram
    autonumber
    participant B as Your browser
    participant I as imagine.univrs.io
    participant M as Your mailbox
    participant N as Nexus network

    B->>I: My email is ... (+ Turnstile token)
    I->>I: contact_id = keyed hash of the email
    I->>M: 6-digit code (valid 10 min, single use)
    I-->>B: "Check your email" (same reply for new and existing addresses)
    B->>I: The code is ...
    I->>I: Check the code; count failures per contact_id
    I-->>B: Session cookie (__Host-univrs_session)
    I->>I: Derive your lasting seed from the verified email
    B->>B: Grow your Spirit from the seed (360 ticks)
    B->>I: Please witness (single-use ticket)
    I->>N: Run the same Spirit package with the same seed
    N-->>I: Final state hash
    I-->>B: Witnessed: identical (browser hash = network hash)
```

## 5. What we keep, and how

The database is designed so that a full copy of it, in the wrong hands, reveals as little as possible.

| What | How it is stored | What a stolen database copy reveals |
|---|---|---|
| Your email | Encrypted with a key unique to you, which is itself encrypted ("wrapped") by `CONTACT_ENC_KEY` | Ciphertext only |
| Looking up your email | `contact_id`: a keyed hash (HMAC) of the normalised address under `CONTACT_LOOKUP_KEY_V1` | Not reversible without the key |
| Your sign-in codes | A keyed hash under `OTP_PEPPER`, never the code itself | Nothing usable |
| Your session | Only a hash of the session ID | Cannot be replayed as a cookie |
| Your account | A random `user_id`, not derived from anything about you | Nothing |
| Your Spirit | `sprout_id` (a hash of its seed), state hash, visibility | No email, no account |

Erasure is real: deleting your account destroys your personal key, making your stored email permanently unreadable ("crypto-shredding"), deletes the rows, and deletes the Spirit grown from your email entirely, including its ID and witness record, because even that ID could be recomputed from your email by whoever holds our seed key. Signing up again with the same email regrows the identical Spirit.

### Every secret has one job

| Secret | Its one job |
|---|---|
| `SPROUT_SEED_KEY_V1` | Turn a **verified** email into a lasting Spirit seed. Permanent (rotating it would change every lasting Spirit), backed up offline, and used by exactly one module |
| `WITNESS_KEY` | Sign single-use witness tickets |
| `CONTACT_LOOKUP_KEY_V1` | Make `contact_id` lookup hashes |
| `CONTACT_ENC_KEY` | Wrap each user's personal encryption key |
| `OTP_PEPPER` | Hash sign-in codes |
| `TURNSTILE_SECRET` | Verify the bot check |
| `RESEND_API_KEY` | Send sign-in email |
| `NEXUS_AUTH` | Let imagine ask the network to witness |

The old single `SPIRIT_SECRET`, which did several of these jobs at once, has been retired and deleted.

## 6. Witnessing: how the network vouches for a Spirit

A Spirit is a deterministic program. Your browser grows it locally from its seed. Then imagine asks a Nexus node to run **the same published package** (`sprout@0.1.0`, pinned by its content hash) with **the same seed**. If both runs end in the same state hash, the page says *Witnessed by the network: identical*.

This proves the Spirit grew honestly, from that seed, under that exact code. It does **not** prove who owns it (idea 2). Ownership comes only from a **claim** after you verify your email.

## 7. Why this is the seed of identity for all of Univrs

imagine.univrs.io is the first place the design runs, but the RFC defines identity for every surface: imagine, VUDO, Nexus and the Spirit marketplace. Each later phase builds on the same principal: the `user_id` you now have.

```mermaid
flowchart LR
    P["Principal<br/>(your account, user_id)"]
    P -->|owns| S["Spirits<br/>imagine.univrs.io"]
    P -->|binds| K["Author keys<br/>vudo sign / publish"]
    K -->|publish| NS["Namespaces<br/>Spirit marketplace"]
    P -->|delegates capabilities| SP["Spirits acting for you<br/>(only ever less authority)"]
    P -->|spends / earns| C["Credits and receipts<br/>Nexus"]
    P -->|joins| CM["Commons membership<br/>governance"]
```

| Phase | What it adds | What it means for you |
|---|---|---|
| **0**, live | Anonymous birth, key separation, witness tickets, fail-closed limits | The hole is closed |
| **1a**, live | Email sign-in, sessions, lasting Spirit, `/me` | You have an account and a Spirit that is yours |
| **1b**, live | Change email with a 72-hour undo, two recovery addresses, consent records, step-up for sensitive actions | You can't be locked out, and a stolen session can't quietly take your account |
| **2** | Passkeys, recovery codes, an optional personal signing key | Sign in without email; strong authentication for anything valuable |
| **3** | Signed identity assertions, per-service pseudonyms, offline verification, capabilities and delegation | Nexus nodes can check "who and what is allowed" without calling imagine; services can't correlate you |
| **4** | Namespaces, signed name records, a transparency log, yanking, build provenance, entitlements | Publishing `name@version` on the marketplace is owned, auditable and recoverable |
| **5** | Commons membership, threshold governance | Nodes and members join a commons under rules the community controls |

### For developers

- **Spirit authors (vudo):** today a package is signed by an Ed25519 author key, and the network already refuses a name record that points at a different package. Phase 4 ties author keys to a *namespace* owned by a principal, so a lost or stolen key can be rotated without losing your name, and old signatures stay valid (idea 5).
- **Node operators (Nexus):** today writes are gated by a shared login. Phase 3 replaces that with short-lived signed assertions (`aud`, `exp` of 15 minutes or less, replay protection), so a node can verify a request offline. Phase 5 adds signed membership for nodes themselves.
- **Spirits acting on your behalf:** capabilities can only be narrowed as they are delegated. The fuel rule from RFC 0004 ("a run's budget is the smaller of the request and the signed limit") is the first instance of this rule; Phase 3 generalises it.
- **Privacy by construction:** no email, phone or `user_id` ever enters a signed, content-addressed, gossiped or logged object (idea 3). Public objects carry only `sprout_id`, per-service pseudonyms, namespace IDs and public keys.

## 8. Verify it yourself

Every derivation has byte-exact test vectors in [RFC 0005, Appendix A](../RFC/0005-principal-identity.md#appendix-a-test-vectors-phase-01): email normalisation, `contact_id`, the lasting seed, `sprout_id`, witness tickets, sign-in code hashes and session hashes. Any implementation, in any language, must reproduce them exactly. The sprout world itself lives in [`worlds/spirits/sprout/`](../spirits/sprout/) and is rebuilt and checked in CI.

## 9. Honest limits

- **Email is the only sign-in method today.** Whoever controls your mailbox can sign in as you. Passkeys (Phase 2) remove that dependence for anything valuable.
- **Anonymous Spirits cannot be claimed yet.** Phase 0 births are not tied to anyone, and the safe way to claim one later (the "claim handle") is still an open decision (RFC §18, O7).
- **Network name records are not signed yet.** A tampered record can block a lookup but cannot swap in a different package. Signed records arrive in Phase 4.
- **One operator today.** All Nexus nodes are currently run by one party. Commons governance (Phase 5) is what changes that.

## 10. Where to go next

- The full design and threat model: [RFC 0005](../RFC/0005-principal-identity.md)
- The developer path for Spirits: [RFC 0004](../RFC/0004-spirit-developer-path.md)
- Try it: [imagine.univrs.io](https://imagine.univrs.io)
- Slides for community meetings: [slides.md](slides.md)
