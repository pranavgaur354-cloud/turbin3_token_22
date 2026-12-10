# Remittance Stablecoin on Token-2022

> Template: replace every quote block with your own words before submitting.

## What this is
> One paragraph: the product (remittance stablecoin) and the four requirements
> (protocol fee, KYC-gated accounts, on-chain metadata, closable mint), then the
> Part 2 additions (seizure + confidential transfers).

## Architecture
> - `programs/turbin3_token_22`: what each instruction does (create_mint, transfer_with_fee, thaw_after_kyc, create_mint_v2)
> - `programs/agent`: the delegated-automation program
> - Client-side confidential lifecycle (`tests/test_confidential.rs`): why it lives off-chain
> - `vendor/ct-proof-gen-zk5`: why it exists (one sentence)

## Mint extensions
| extension | v1 | v2 | why |
|---|---|---|---|
| TransferFeeConfig | ✓ | ✓ | > |
| MetadataPointer (→ mint) + TokenMetadata | ✓ | ✓ | > |
| DefaultAccountState = Frozen | ✓ | ✓ | > |
| MintCloseAuthority | ✓ | ✓ | > |
| PermanentDelegate | | ✓ | > |
| ConfidentialTransferMint (manual approve) | | ✓ | > |
| ConfidentialTransferFeeConfig | | ✓ | > |

## Key design decisions
> - Why every extension init comes before InitializeMint
> - Why the fee is computed with calculate_epoch_fee at transfer time
> - Why state is read with StateWithExtensions
> - Why thawing is per-account and never touches DefaultAccountState
> - Anything you'd do differently in production (e.g. separate authorities, multisig)

## Running it
```bash
anchor build
cargo test --workspace -- --test-threads=1
```

## Test results
> ![all tests passing](docs/tests-passing.png)

## Written finding
See [FINDING.md](FINDING.md). > optional: link to your X / LinkedIn post
