# World Kernel RFCs

Files use stable sequential numbers (`NNNN-slug.md`). The version lives in each file's header line, never in the filename, so references survive revisions. Revise an RFC in place and bump the version in its header; start a new number only for a new document.

| RFC | Title | Version | Status |
|---|---|---|---|
| [0001](0001-world-kernel.md) | World Kernel & Multiverse Execution Architecture | 0.1.0 | Superseded by 0002 |
| [0002](0002-world-kernel-rebased-dol-0.8.3.md) | World Kernel & Multiverse Architecture, rebased on DOL 0.8.3 | 0.2.1 | Superseded by 0003 |
| [0003](0003-correctness-execution-contract.md) | Correctness and Execution Contract | 0.2.2 | **Normative baseline** |
| [0004](0004-spirit-developer-path.md) | Spirit Developer Path: .dol → vudo → local/browser → marketplace → nexus | 0.1.0 | Accepted (living; steps tracked in §3) |
| [0005](0005-principal-identity.md) | Principal Identity, Credentials & Delegated Authority | 0.2.0 | Accepted (0.1.2); amendment §3.5 Draft |
| [0006](0006-contracts-on-fun.md) | Contracts on `fun` (`requires`, `ensures`, `old`, `result`) | 0.1.1 | Draft |
| [0007](0007-executable-rules.md) | Executable rules (`holds`, `check_rules`, `host_rule_check`) | 0.1.1 | Draft (implemented in dol) |
| [0008](0008-deontic-norms.md) | Deontic norms (`role`, `action`, `norm`: permit, prohibit, oblige) | 0.1.2 | Accepted |
| [0009](0009-world-snapshot.md) | Snapshot and restore for DOL worlds (`restored()`, named state) | 0.1.0 | Draft (implemented in dol) |
| [0010](0010-sound-and-streaming-log.md) | Sound events and the streaming log (`world.sound.v1`, `input_log_drain`, segments) | 0.2.1 | Accepted |

Note: RFC 0003 §20 sketches `0001-world-kernel.md` / `0002-correctness-execution-contract.md`. All three historical documents are kept, so the contract is 0003. §20's example list is illustrative and is not edited.
