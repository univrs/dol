# The Seed of Identity: community meeting slides

> A 12-slide outline drawn from the [identity guide](README.md). Each `---` is a slide. Speaker notes follow `Notes:`.

---

## 1. The Seed of Identity

How Univrs knows *who*: the first piece is live on imagine.univrs.io.

Notes: Spirits tell us *what* happened (deterministic, verifiable). Identity tells us *who* asked, *who* owns it and *who* may publish. RFC 0005.

---

## 2. Spirits are verifiable; people need to be too

- Same Spirit plus same seed = same state, on any machine
- The network re-runs it and checks: *witnessed: identical*
- But: who owns it? who may publish? who pays?

Notes: determinism gives integrity, not authority. Identity is the missing half.

---

## 3. The hole we found

- Old flow: email → Spirit seed, returned **without** checking you own the email
- Anyone could **squat** your Spirit, or **guess** whose Spirit a page showed
- No real users affected; fixed before launch

Notes: one secret did several jobs. A good lesson: identity first, features second.

---

## 4. Five ideas

1. Account ≠ email ≠ Spirit
2. Watching is not owning
3. Your email never goes anywhere public
4. Every secret has one job
5. Authority only shrinks when passed on; recovery never rewrites history

Notes: these are invariants P1–P7 in plain words. Everything else in the RFC follows from them.

---

## 5. Phase 0: close the hole (live)

- Anonymous birth: random seed, no email link
- Single-use, expiring witness tickets
- Fail-closed rate limits + bot check
- No silent mailing list; pending contacts encrypted

---

## 6. Phase 1a: sign in (live)

- 6-digit email code, 10 minutes, single use
- 20 wrong guesses per address, ever, even before you have an account
- Sessions you can revoke per device or everywhere
- Your lasting Spirit: grown from your email **only after** you prove it's yours

Notes: first real sign-in verified in production 2026-12-07.

---

## 7. The sign-in flow

Email + bot check → code to your mailbox → verify → session → lasting Spirit grows in your browser → network re-runs it → *identical*

Notes: show the sequence diagram from the guide, section 4.

---

## 8. A stolen database copy reveals almost nothing

- Emails: encrypted, one key per person (built for crypto-shredding on deletion)
- Lookups: keyed hashes
- Codes and sessions: hashed only
- Account IDs: random

---

## 9. One principal, the whole ecosystem

Your account will own Spirits (imagine), bind author keys (vudo), hold namespaces (marketplace), delegate capabilities to Spirits, earn and spend credits (Nexus), and join a commons.

Notes: show the ecosystem diagram from the guide, section 7.

---

## 10. The road ahead

| Phase | Adds |
|---|---|
| 1b | email change with 72 h undo, recovery addresses, consent |
| 2 | passkeys, recovery codes |
| 3 | signed assertions, pseudonyms, capabilities |
| 4 | namespaces, signed names, transparency log |
| 5 | commons membership and governance |

---

## 11. Honest limits

- Email is the only sign-in today; passkeys come in Phase 2
- No self-service account deletion yet
- Anonymous Spirits can't be claimed yet (open decision O7)
- Network name records aren't signed yet (can block, can't swap)
- One operator runs all nodes today

---

## 12. Get involved

- Try it: imagine.univrs.io
- Read: `worlds/identity/README.md` and RFC 0005 in univrs/dol
- Verify: test vectors in RFC 0005 Appendix A, reproducible in any language
- Build: Spirits with `vudo`; see learn.univrs.io
