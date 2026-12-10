# Token-2022 Remittance Stablecoin — Learning Guide

> **How to use this guide.** Work through the modules in order. Each one ends with a
> **✅ Checkpoint**: questions to answer *in your own words* (in chat with your guide)
> before moving on. Modules 1–4 are fundamentals. Don't skip them: every task in
> Module 7 uses them.
>
> Code you'll write lives in `programs/turbin3_token_22/src/instructions/`
> (look for `TODO`). The tests in `programs/turbin3_token_22/tests/test_token22.rs`
> are your definition of "done".

```
Module 1  Rust you actually need            ─┐
Module 2  Solana's account model             │  fundamentals
Module 3  Tokens: mints & token accounts     │
Module 4  Anchor, by reading the counter     ─┘
Module 5  Token-2022 extensions (the core idea)
Module 6  Reading state: StateWithExtensions
Module 7  The four tasks (hands-on)
── Part 2 ─────────────────────────────────────────────
Module 8  PermanentDelegate (seizure)
Module 9  Confidential transfers (ElGamal, pending/available, ZK proofs)
Module 10 Tasks 5 + 6 (hands-on)
Module 11 CPI Guard + the agent pattern (optional challenge)
Module 12 The written finding + submission
Appendix  Commands, glossary, common errors
```

---

## Module 1 — Rust you actually need

You don't need all of Rust. You need these six things.

### 1.1 `let`, `mut`, and types
```rust
let x = 5;          // immutable: can't be changed
let mut y = 5;      // mutable
y += 1;
let amount: u64 = 1_000_000;  // u64 = unsigned 64-bit integer. Token amounts are u64.
let bps: u16 = 50;            // u16 = small unsigned int. Fee basis points are u16.
```

### 1.2 `struct` and `enum`
```rust
struct Mint { decimals: u8, supply: u64 }       // a bundle of named fields
enum AccountState { Uninitialized, Initialized, Frozen }  // exactly ONE of these values
```
A token account's `state` is an enum. A frozen account has `state == AccountState::Frozen`.

### 1.3 `Option` and `Result`: Rust has no `null` and no exceptions
```rust
Option<T>    = Some(value) | None          // "maybe there's a value"
Result<T, E> = Ok(value)   | Err(error)    // "this might fail"
```
The **`?` operator** means: "if this is an error, return the error from my function
right now; otherwise give me the value."
```rust
let space = ExtensionType::try_calculate_account_len::<Mint>(&exts)?;  // Err → we return early
```
To turn an `Option` into a `Result` (so you can use `?`), use `.ok_or(error)`:
```rust
let fee = fee_config.calculate_epoch_fee(epoch, amount)   // Option<u64>
    .ok_or(ErrorCode::FeeCalculationFailed)?;             // u64, or return the error
```

### 1.4 References and borrowing: the part that matters most on Solana
`&x` borrows `x` (read-only), and `&mut x` borrows it mutably. A borrow lasts until the end
of the `{ }` block it was created in. On Solana, account data is borrowed at runtime:
```rust
{
    let data = account.try_borrow_data()?;   // borrow starts
    // ... read data ...
}                                            // borrow ends HERE
// now it's safe to hand the account to another program (CPI)
```
If you still hold a borrow on a *writable* account when you call another program,
the runtime fails with `AccountBorrowFailed`. **Habit: put every read inside its own `{ }` block.**

### 1.5 Generics: read `Foo<Bar>` as "Foo, specialised for Bar"
```rust
StateWithExtensions::<Mint>::unpack(&data)          // decode bytes as a Mint (+ extensions)
StateWithExtensions::<TokenAccount>::unpack(&data)  // same decoder, different shape
state.get_extension::<TransferFeeConfig>()          // "give me the TransferFeeConfig part"
```
You don't need to *write* generics here. You only need to read them and fill in the `<...>`.

### 1.6 Traits and `use`: why "method not found" happens
A **trait** is a set of methods a type can have. Those methods are only callable if
the trait is **imported** with `use`. Classic error:
```
error[E0599]: no method named `get_extension` found for struct `StateWithExtensions`
```
Fix: `use spl_token_2022::extension::BaseStateWithExtensions;`. The method lives on that trait.

### ✅ Checkpoint 1
1. What does `?` do when the value is `Err(e)`? And when it's `Ok(v)`?
2. `calculate_epoch_fee` returns `Option<u64>`. Why can't you put `?` on it directly inside a function returning `Result<()>`?
3. Why do we wrap account reads in `{ }` before calling another program?

---

## Module 2 — Solana's account model

### 2.1 Everything is an account
An account is just a record at an address (a `Pubkey`):

| field        | meaning |
|--------------|---------|
| `lamports`   | SOL balance (1 SOL = 10⁹ lamports) |
| `data`       | a byte array (`Vec<u8>`). Its meaning depends on the owner. |
| `owner`      | the **program** allowed to modify `data` and debit lamports |
| `executable` | is this account a program? |

**Programs are stateless.** A program's code lives in one account, and the data it manages
lives in *other* accounts that it owns. The Token-2022 program doesn't "contain" your mint.
Your mint is a separate account whose `owner` is Token-2022.

### 2.2 Rent
An account must hold enough lamports for its size (`Rent::minimum_balance(len)`), or it can't
exist. **Bigger account means more lamports.** That's why sizing matters in Task 1.

### 2.3 Transactions, instructions, signers
- An **instruction** = (program id, list of accounts, data bytes).
- A **transaction** = one or more instructions, plus signatures. All of them succeed, or none do.
- Every account an instruction touches **must be listed up front**, marked writable or read-only,
  and signer or not.
- A **signer** proved they hold the private key. The System Program will only create an account
  at an address that signs, which is why our `mint` keypair signs in Task 1.

### 2.4 CPI (Cross-Program Invocation)
Your program can call another program mid-instruction. That is a CPI. Our program does *no*
token accounting itself. It validates inputs, then CPIs into Token-2022, which does the real work.
In Anchor a CPI looks like:
```rust
some_cpi_fn(CpiContext::new(target_program_id, AccountsStruct { ... }), arg1, arg2)?;
```

### 2.5 Epochs
Time on Solana is measured in **slots** (~400 ms) grouped into **epochs** (~2–3 days).
Programs read the current epoch with `Clock::get()?.epoch`. Transfer fees are scheduled
**by epoch** (Module 5).

### ✅ Checkpoint 2
1. Who is allowed to change the bytes inside our mint account?
2. Why must the `mint` keypair sign the `create_mint` transaction?
3. What is a CPI, and why does our program use one instead of changing balances itself?

---

## Module 3 — Tokens: mints and token accounts

### 3.1 Two kinds of account
```
           ┌──────────── MINT (one per currency, e.g. "rUSD") ─────────────┐
           │ supply, decimals, mint_authority, freeze_authority, extensions│
           └───────────────────────────────────────────────────────────────┘
                 ▲                       ▲                       ▲
   ┌─────────────┴───────┐ ┌─────────────┴───────┐ ┌─────────────┴───────┐
   │ TOKEN ACCOUNT        │ │ TOKEN ACCOUNT        │ │ TOKEN ACCOUNT        │
   │ mint, owner=Alice    │ │ mint, owner=Bob      │ │ mint, owner=Carol    │
   │ amount, state        │ │ amount, state        │ │ amount, state        │
   └──────────────────────┘ └──────────────────────┘ └──────────────────────┘
```
- **Mint**: defines the currency. There is exactly one.
- **Token account**: holds *one owner's* balance of *one mint*.
- **ATA (Associated Token Account)**: the standard token account for (owner, mint), at an address
  anyone can compute. The tests create ATAs for Alice and Bob.

### 3.2 Decimals and base units
Amounts on-chain are integers in **base units**. With `decimals = 6`,
`1_000_000` base units = **1.000000 token**. Fees and max fees are in base units too.

### 3.3 Authorities
| authority          | can… |
|--------------------|------|
| mint authority     | create new supply (`mint_to`) |
| freeze authority   | **freeze** / **thaw** individual token accounts |
| close authority*   | close the mint (Token-2022 extension, only when supply = 0) |
| fee authorities*   | change the fee / withdraw collected fees |

`*` = only exists through Token-2022 extensions.

### 3.4 Account state
`Initialized` (normal) or `Frozen` (can't send, receive, or burn). Only the mint's **freeze
authority** can switch between them.

### 3.5 Token vs Token-2022
Two separate programs. **Token** (`Tokenkeg…`) is the original, with fixed features.
**Token-2022** (`TokenzQd…`) is a superset that adds **extensions**. A mint belongs to one
program or the other, and all its token accounts belong to the same one.

### ✅ Checkpoint 3
1. Alice wants to hold rUSD. Which account does she need, and which mint does it point to?
2. With `decimals = 6`, how many base units is 2.5 tokens?
3. A token account is `Frozen`. Who can unfreeze it?

---

## Module 4 — Anchor, by reading the counter

`anchor init` generated a tiny counter program. **Read it before writing anything.**

Files: `src/lib.rs`, `src/instructions/initialize.rs`, `src/instructions/increment.rs`,
`tests/test_initialize.rs`.

| Anchor thing | What it means |
|---|---|
| `#[program] mod …` | the list of instructions (entry points) of your program |
| `#[derive(Accounts)] struct X<'info>` | the accounts an instruction needs, **checked before your code runs** |
| `Signer<'info>` | "this account must have signed" |
| `Program<'info, Token2022>` | "this must be the Token-2022 program". Stops callers swapping in a fake program. |
| `UncheckedAccount<'info>` + `/// CHECK:` | "Anchor, don't decode this. I'll validate it myself." Anchor forces you to write a `CHECK` comment explaining why. |
| `#[account(mut)]` | the account will be modified (writable) |
| `#[account(owner = token_program.key())]` | constraint: the account's owner must be Token-2022 |
| `Context<X>` / `ctx.accounts.foo` | how your handler reaches the accounts |
| `#[error_code] enum` + `require!(cond, Err)` | custom errors, plus an early return when the condition is false |
| `'info` | a lifetime. Read it as "these references live as long as the instruction". Ignore otherwise. |

**Exercise (do this now):**
```bash
anchor build                                         # compiles the on-chain .so
cargo test -p turbin3_token_22 --test test_initialize
```
It should pass. Then open `tests/test_initialize.rs` and find: where the program is loaded into
LiteSVM (an in-process fake validator), where the instruction is built, and where the account is
read back.

### ✅ Checkpoint 4
1. In `Increment`, what stops a stranger from incrementing someone else's counter?
2. What would go wrong if `token_program` were an `UncheckedAccount` instead of `Program<Token2022>`?

---

## Module 5 — Token-2022 extensions (the core idea)

### 5.1 An extension is extra bytes appended to the account
```
 Mint account data (our stablecoin, 387 bytes before metadata)
 ┌───────────────┬─────────┬──┬──────────── TLV entries ────────────────────────────────────┐
 │ base Mint     │ padding │AT│ [T][L][ value ]  [T][L][ value ]  [T][L][v]  [T][L][ value ] │
 │ 82 bytes      │ to 165  │1B│ TransferFee 108  MetadataPtr 64   DefState 1  CloseAuth 32  │
 └───────────────┴─────────┴──┴─────────────────────────────────────────────────────────────┘
   AT = AccountType byte (says "this is a Mint")      T = 2-byte type, L = 2-byte length
```
**TLV = Type-Length-Value**: each extension is tagged with *what it is* and *how long it is*,
so a reader can walk the list. This is why you can't decode an extended mint with the old
fixed-size decoder (Module 6).

Check the arithmetic: `165 + 1 + (4+108) + (4+64) + (4+1) + (4+32) = 387`.
`ExtensionType::try_calculate_account_len::<Mint>(&[...])` does this for you.

### 5.2 The three rules of creating an extended mint
1. **Size it exactly.** Allocate `try_calculate_account_len` bytes for the fixed-size extensions.
2. **Extensions first, mint last.** Every `Initialize<Extension>` instruction must run
   *before* `InitializeMint`. `InitializeMint` "seals" the layout. After that, the program
   refuses to add these extensions. (Verified: swap the order and you get `InvalidAccountData`.)
3. **Variable-length data goes after the mint.** `TokenMetadata` (name/symbol/uri) has no fixed
   size. You initialize it **after** `InitializeMint`, and Token-2022 grows the account for you.

#### ⚠️ The metadata space trap
If you allocate `space + metadata_len` bytes up front, `InitializeMint` sees extra uninitialized
bytes, can't parse them as TLV, and fails with `InvalidAccountData` (verified in this repo).
The fix: **allocate** only `space`, but **fund lamports** for `space + metadata_len`, so the
later resize is already paid for. The boilerplate does this for you. Read STEP 1b.

### 5.3 The four extensions in this project

**TransferFeeConfig** (issuer revenue)
- Fields: `transfer_fee_config_authority`, `withdraw_withheld_authority`, `withheld_amount`,
  and **two** fee schedules, `older_transfer_fee` and `newer_transfer_fee`, each with
  `{ epoch, maximum_fee, transfer_fee_basis_points }`.
- Fee = `ceil(amount × bps / 10_000)`, capped at `maximum_fee`.
- The fee is **not** sent to the issuer during the transfer. It is **withheld inside the
  recipient's token account** (`TransferFeeAmount` extension on the token account). Later the
  withdraw authority collects it (`harvest`/`withdraw_withheld_*`). Receiver gets `amount − fee`.
- **Why two schedules?** When the authority changes the fee, the new rate only applies from
  2 epochs in the future, so nobody gets a surprise fee mid-transaction.
  `calculate_epoch_fee(current_epoch, amount)` picks the correct schedule for *now*.
  A cached rate would be wrong right after a fee change. That's why Task 2 forbids it.

**MetadataPointer** (on-chain metadata)
- Stores *where* the metadata lives. We point it **at the mint itself**, so the metadata
  (`TokenMetadata` extension) sits inside the same account. Wallets read one account and trust
  the Token-2022 program, not an off-chain registry.

**DefaultAccountState** (KYC gate)
- Every *new* token account for this mint starts in this state. We use `Frozen`.
- Requires the mint to **have a freeze authority**. Otherwise nobody could ever thaw anything
  (`MintCannotFreeze`).

**MintCloseAuthority** (decommissioning)
- Lets the authority close the mint account and reclaim its rent. This only works when
  `supply == 0`. Classic SPL Token mints can never be closed.

### ✅ Checkpoint 5
1. Why must `InitializeTransferFeeConfig` come *before* `InitializeMint`?
2. Why is `TokenMetadata` **not** in the list passed to `try_calculate_account_len`?
3. Alice sends Bob 100 tokens with a 0.5% fee, max 5 tokens. What does Bob's balance go up by, and where is the fee?
4. Why does `calculate_epoch_fee` take an epoch at all?

---

## Module 6 — Reading state: `StateWithExtensions`

### 6.1 Why raw `unpack` breaks
The classic way, `Mint::unpack(&data)` (the `Pack` trait), checks that `data.len()` is
**exactly** 82 bytes. Our mint is 387+ bytes, so it fails. Even if it worked, it would ignore
every extension.

### 6.2 The right way
```rust
use spl_token_2022::extension::{StateWithExtensions, BaseStateWithExtensions};

let data  = account_info.try_borrow_data()?;
let state = StateWithExtensions::<Mint>::unpack(&data)?;

state.base.decimals                                   // ← the classic Mint fields
state.get_extension::<TransferFeeConfig>()?           // ← a fixed-size extension
state.get_variable_len_extension::<TokenMetadata>()?  // ← a variable-size one (tests use this)
state.get_extension_types()?                          // ← list which extensions are present
```
The same works for token accounts: `StateWithExtensions::<TokenAccount>::unpack`, then
`.base.mint`, `.base.owner`, `.base.amount`, `.base.state`.

### 6.3 Pod types
Extension fields are stored as raw byte-aligned "Pod" types (`PodU16`, `PodU64`,
`OptionalNonZeroPubkey`). Convert them with `.into()` / `u64::from(...)`. Methods like
`calculate_epoch_fee` already do this for you.

### ✅ Checkpoint 6
1. What exactly goes wrong if you call `Mint::unpack` on our mint?
2. Which trait must be imported to call `get_extension`?

---

## Module 7 — The four tasks

Run all task tests at any time:
```bash
anchor build && cargo test -p turbin3_token_22 --test test_token22
```
Add `-- --nocapture` to see program logs when a test fails.

**Suggested order:** Task 1 → Task 4 → Task 2/3. (You can't send tokens until accounts are thawed.)

### Task 1 — `create_mint.rs`
| step | what | status |
|---|---|---|
| 1 | list 4 extensions, `try_calculate_account_len::<Mint>` | **you** |
| 1b | metadata length + rent | given |
| 2 | `create_account` CPI | given |
| 3a | `transfer_fee_initialize` CPI | given (copy its shape) |
| 3b–3d | metadata pointer, default state, close authority CPIs | **you** |
| 4 | `initialize_mint2` | **you** |
| 5 | `token_metadata_initialize` | **you** |

Test: `task1_mint_has_all_extensions_and_metadata`.

### Task 4 — `thaw_after_kyc.rs`
Validate (right freeze authority, right mint, currently frozen), then CPI `thaw_account`.
This touches **one token account only**. It never calls `default_account_state_update`, so
the *next* new account is still born frozen (the test checks this).
Test: `task4_…`.

### Tasks 2 + 3 — `transfer_with_fee.rs`
Read the mint with `StateWithExtensions`, get `TransferFeeConfig`, compute the fee with
`calculate_epoch_fee(Clock::get()?.epoch, amount)`, then CPI `transfer_checked_with_fee`.
Token-2022 recomputes the fee itself and **rejects the transfer if yours doesn't match**. That
check protects the sender from a fee change they didn't expect.
Tests: `task2_transfer_withholds_epoch_fee`, `task2_fee_is_capped_at_maximum`.

### Stretch goals (after all tests pass)
- `close_mint` instruction using `MintCloseAuthority` (needs supply = 0: burn first).
- `collect_fees`: `withdraw_withheld_tokens_from_accounts` into the issuer's treasury.
- Split the single `issuer` into separate mint / freeze / fee / close authorities.

---
---

# Part 2 — Confidential + seizable re-issue

> Don't start Part 2 until all Part 1 tests pass. Part 2 builds on every module above.

The new scenario: **regulators** want the issuer to be able to seize funds from sanctioned
wallets, and **users** want transfer amounts hidden. Both requirements land on one mint.

---

## Module 8 — PermanentDelegate (seizure)

A normal delegate is set **per token account** by its owner (`Approve`), with an allowance.
A **permanent delegate** is set **once, on the mint**. It can transfer or burn from **every**
token account of that mint, at any time, with no approval and no limit.

```
            owner signs?   allowance?   scope
delegate    yes (Approve)  yes          one account
permanent   never          none         every account of the mint
```

- Seizing is an ordinary `transfer_checked_with_fee` (or `burn`) where the **authority is the
  permanent delegate**. Fees still apply, because it's a normal transfer.
- Like every mint extension, it must be initialized **before `InitializeMint`**. You can't add
  it to a live mint.
- Trust trade-off: holders must trust the key behind it completely. In production it is a
  multisig or governance program, never one hot key.

### ✅ Checkpoint 8
1. What can a permanent delegate do that a normal delegate can't?
2. Which balance does a permanent-delegate transfer move: the public `amount`, or something else?

---

## Module 9 — Confidential transfers

### 9.1 Three balances, not one
With the extension, a token account holds:

```
 ┌──────────────── token account ─────────────────┐
 │ amount            (public u64, like before)     │──Deposit──┐
 │                                                 │           ▼
 │ pending_balance   (encrypted, lo + hi parts)    │◀── incoming transfers / deposits
 │        │ ApplyPendingBalance (owner)            │
 │        ▼                                        │
 │ available_balance (encrypted, spendable)        │──Transfer──▶ someone's pending
 │        │ Withdraw (owner)                       │
 │        └───────────────▶ amount                 │
 └─────────────────────────────────────────────────┘
```

**Why "pending"?** Outgoing transfers carry ZK proofs about your *available* balance
ciphertext. If incoming transfers changed that ciphertext directly, any proof you had already
built would become invalid (anyone could grief you by sending 1 token). So incoming funds wait
in `pending` until *you* fold them in with `ApplyPendingBalance`.

### 9.2 Two keys per account
| key | kind | used for |
|---|---|---|
| **ElGamal** keypair | public-key, *additively homomorphic* | the program can **add and subtract** encrypted balances without decrypting them; others can encrypt *to* you |
| **AES** key (`AeKey`) | symmetric | a fast private copy of your available balance (`decryptable_available_balance`) that only you can read |

Decrypting ElGamal means solving a small discrete log, which is only fast for small numbers.
That's why amounts are split into **lo (16 bits)** and **hi (32 bits)** parts (`decrypt_u32`).

Keys are usually **derived from the owner's wallet signature** (`ElGamalKeypair::new_from_signer`),
so nothing new has to be backed up.

### 9.3 Zero-knowledge proofs: proving without revealing
The program can't see amounts, so the sender proves facts about them:

| step | proofs needed | what they prove |
|---|---|---|
| ConfigureAccount | PubkeyValidity | "I know the secret for this ElGamal pubkey" |
| Deposit | none | the amount is public anyway (it comes from `amount`) |
| ApplyPendingBalance | none | owner just supplies the new AES ciphertext + expected counter |
| Transfer (with fee) | 5: equality, 3-handle validity, percentage-with-cap, 2-handle fee validity, range (U256) | "new balance = old − amount", "ciphertexts are well-formed for sender/recipient/auditor", "fee = rate × amount, capped", "nothing went negative" |
| Withdraw | 2: equality, range (U64) | "remaining balance matches and is ≥ 0" |

Proofs are generated **client-side** (they need your secret keys), verified by the
**ZK ElGamal Proof program**, and the result is stored in a **context-state account**.
Token-2022 then just checks "this account holds a verified proof of the right kind".
This splitting is required: a transaction is at most **1232 bytes**, and the range proof
alone nearly fills one. Range proofs also need more than the default compute budget.

### 9.4 Approve policy = manual
`ConfidentialTransferMint.auto_approve_new_accounts = false` means that after an owner
configures their account, the mint's **confidential-transfer authority** must `ApproveAccount`
before it can be used. It's a second KYC gate, specifically for confidentiality.

### 9.5 The extension the task didn't mention
A mint with **both** `TransferFeeConfig` and `ConfidentialTransferMint` must also have
**`ConfidentialTransferFeeConfig`**. Fees on confidential transfers are themselves encrypted,
to the **withdraw-withheld authority's ElGamal key**. Each token account then needs
`ConfidentialTransferFeeAmount`, next to `ConfidentialTransferAccount`.

### 9.6 Accounts must grow
The ATA program only sizes an account for extensions the mint *requires* (e.g. `TransferFeeAmount`).
The confidential extensions are added by the **owner** with `Reallocate` before `ConfigureAccount`.

### 9.7 Real-world lesson: version skew (already solved for you)
The ZK proof program in your local validator (Agave 4.1) verifies with `solana-zk-sdk` **5**.
The proof generator that pairs with this Token-2022 interface was built on zk-sdk **4**, and the
proof transcript changed between them. Proofs built with v4 fail on-chain with
`proof verification failed: SigmaProof(..., AlgebraicRelation)`. The fix in this repo:
`vendor/ct-proof-gen-zk5` is the same generator recompiled against zk-sdk 5, and the tests
convert between the two versions' types as raw bytes (`cast`). Lesson: **the client's prover
must match the cluster's verifier.**

### ✅ Checkpoint 9
1. Why can't incoming transfers land directly in `available_balance`?
2. Why does Deposit need no proof, while Withdraw needs two?
3. What does the auditor key let its holder do, and what does it *not* let them do?
4. Why must the owner (not "anyone") perform ConfigureAccount?

---

## Module 10 — Tasks 5 + 6

```bash
anchor build && cargo test -p turbin3_token_22 --test test_confidential -- --test-threads=1
```
(The ZK tests take ~20 s.)

### Task 5 — `src/instructions/create_mint_v2.rs`
The v1 parts are given. You add the three new extensions to the size list and initialize them
(PermanentDelegate, ConfidentialTransferMint with manual approve, ConfidentialTransferFeeConfig).
Two of these have no anchor-spl wrapper: you build the instruction and `invoke` it yourself.
Test: `task5_mint_v2_carries_forward_and_adds_extensions`.

### Task 6 — `tests/test_confidential.rs` (client side)
Fill in, in this order: `configure` → the approval in `onboard` → `deposit` → `apply_pending`
→ the builder call in `confidential_transfer` → `withdraw`.
Tests: `task6_unapproved_account_cannot_deposit`, `task6_full_confidential_lifecycle`.

The lifecycle test checks the order the task asks for: deposit lands in **pending**, so you
must apply it before it counts. A transfer lands in Bob's **pending**, so Bob must apply it
**before withdrawing**.

---

## Module 11 — CPI Guard + the agent pattern (optional challenge)

**Agent pattern:** the user `Approve`s a **PDA** of the `agent` program as delegate, with an
allowance. A bot (`operator`) calls the program, which signs for the PDA with its seeds
(`CpiContext::new_with_signer`) and CPIs a transfer.

**CPI Guard** is a *token-account* extension the owner turns on. While enabled, Token-2022
rejects certain actions **when they arrive via CPI and use the owner's authority**:
transfer, burn, approve, close, set-authority. The threat it stops: a malicious program you
call takes your signature and quietly moves your tokens inside a CPI.

**The point of the challenge:** a **delegate**-authority transfer via CPI is *not* blocked,
because the owner already opted in explicitly with a top-level `Approve`, bounded by an
allowance. `programs/agent/tests/test_agent.rs` proves both halves: `transfer_as_owner` breaks
under the guard, while `execute_transfer` keeps working unchanged.

```bash
anchor build && cargo test -p agent --test test_agent
```
Your TODO: `execute_transfer` in `programs/agent/src/lib.rs`.

---

## Module 12 — The written finding + submission

**The question:** *what happens if a sanctioned user moves their balance into the confidential
system before the permanent delegate acts?*

The test `finding_permanent_delegate_cannot_reach_confidential_balance` already runs this
scenario. Run it, read every assertion, then write `FINDING.md` yourself. Questions to drive
your investigation (answer them; don't just copy them):

1. Which field does a permanent-delegate transfer debit? Where did the user's tokens go?
2. What would it take to move an *encrypted* available balance? Who holds what's needed?
3. Is there a race? What does the user need to do, and how fast, to escape seizure?
4. Which issuer levers still work? Try them in a test:
   - Can the **freeze authority** freeze the account, and does that stop confidential ops?
   - What does the **auditor** key give (visibility?) and not give (control?)
   - Does **manual approve** help *before* a user is sanctioned? After?
   - Is there a confidential-transfer setting the issuer could have chosen differently?
5. So what is "the gap between the two requirements"? Propose a mitigation and its cost to user privacy.

**Submission checklist**
- [ ] All tests pass. Take a screenshot of `anchor build && cargo test --workspace -- --test-threads=1`.
- [ ] `README.md` filled in (template in the repo).
- [ ] `FINDING.md` written in your own words (optional: publish it on X/LinkedIn).

---

## Appendix

### Commands
```bash
anchor build                                            # compile program (.so) — needed before tests
cargo test -p turbin3_token_22 --test test_token22      # task tests
cargo test -p turbin3_token_22 --test test_token22 task1 -- --nocapture   # one test + logs
cargo check -p turbin3_token_22                         # fast type-check while editing
cargo test -p turbin3_token_22 --test test_confidential -- --test-threads=1   # Part 2
cargo test -p agent --test test_agent                   # optional challenge
cargo test --workspace -- --test-threads=1              # everything (for the screenshot)
```

### ⚠️ Don't run `cargo update`
`Cargo.lock` pins `solana-address` 2.6.1, `solana-signature` 3.4.1, `solana-pubkey` 4.2.0 and
`solana-bls-signatures` 3.3.0. Newer releases of these switch to `wincode` 0.6, which clashes
with LiteSVM 0.15 (`wincode` 0.5) and fails with dozens of `SchemaRead`/`SchemaWrite` errors.

### Common errors
| error | usual cause |
|---|---|
| `InvalidAccountData` in create_mint | extension init after `InitializeMint`, or metadata space allocated up front |
| `MintCannotFreeze` | `DefaultAccountState::Frozen` but `freeze_authority = None` |
| `AccountFrozen` / `0x11` | sending to/from an account that hasn't been thawed |
| `FeeMismatch` | the fee you passed ≠ what Token-2022 computed (stale/cached rate?) |
| `AccountBorrowFailed` | still holding `try_borrow_data()` during a CPI |
| `no method named get_extension` | missing `use …::BaseStateWithExtensions` |
| `include_bytes!` can't find `.so` | run `anchor build` first |
| `proof verification failed: ... AlgebraicRelation` | prover/verifier zk-sdk version mismatch (Module 9.7) |
| `ComputationalBudgetExceeded` on a proof | add a compute-budget instruction (see `compute_budget` helper) |
| `InvalidAccountData` on ConfigureAccount | forgot to `Reallocate` the confidential extensions first |
| `cannot borrow w as immutable because it is also borrowed as mutable` | build the instruction in a `let` before `send(&mut w.svm, …)` |

### Glossary
**bps**: basis point, 0.01 %. **CPI**: one program calling another. **Epoch**: ~2–3 days of slots.
**ElGamal**: public-key encryption you can add/subtract under. **Context-state account**: holds a verified ZK proof.
**PDA**: program-derived address, an address with no private key that a program can sign for.
**Lamport**: 10⁻⁹ SOL. **Pod**: plain-old-data, byte-for-byte layout. **TLV**: type-length-value
encoding. **ATA**: associated token account. **LiteSVM**: fast in-process Solana VM for tests.
