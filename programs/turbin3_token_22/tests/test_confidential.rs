//! Part 2 — Tasks 5 + 6: the confidential, seizable re-issue.
//!
//! TASK 6 IS IN THIS FILE. The confidential lifecycle is CLIENT-side work: every
//! step needs the owner's secret keys (to decrypt balances and build ZK proofs),
//! and secrets never go on-chain. Look for "YOUR CODE" below.
//! Done when:  cargo test -p turbin3_token_22 --test test_confidential -- --test-threads=1   passes.
//!
//! Run with:  anchor build && cargo test -p turbin3_token_22 --test test_confidential -- --test-threads=1
//!
//! Two crypto libraries meet in this file (see LEARNING.md Module 9, "Version skew"):
//!   * `anchor_spl::token_2022::spl_token_2022`  → Token-2022 instruction builders + account
//!                                                 layouts (built on zk-sdk 4 *types*)
//!   * `zk` (solana-zk-sdk 5) + `ct_proof_gen`   → keys, encryption, proofs. Must match the
//!                                                 on-chain verifier, which is zk-sdk 5.
//! They only touch through raw bytes (`to5` / `to4`) and context-state accounts.

#![allow(unused_imports, unused_variables, unreachable_code)] // remove once Task 6 is done

use {
    anchor_lang::{
        prelude::Pubkey, solana_program::instruction::Instruction, system_program,
        InstructionData, ToAccountMetas,
    },
    anchor_spl::{
        associated_token::spl_associated_token_account::{
            address::get_associated_token_address_with_program_id,
            instruction::create_associated_token_account,
        },
        token_2022::spl_token_2022::{
            self,
            extension::{
                confidential_transfer::{
                    instruction as ct_ix, ConfidentialTransferAccount, ConfidentialTransferMint,
                },
                confidential_transfer_fee::ConfidentialTransferFeeConfig,
                permanent_delegate::PermanentDelegate,
                BaseStateWithExtensions, ExtensionType, StateWithExtensions,
            },
            state::{Account as TokenAccount, Mint},
        },
    },
    bytemuck::Pod,
    ct_proof_extraction::instruction::ProofLocation,
    ct_proof_gen::{
        transfer_with_fee::transfer_with_fee_split_proof_data, withdraw::withdraw_proof_data,
    },
    litesvm::LiteSVM,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
    turbin3_token_22::{CreateMintArgs, CreateMintV2Args},
    zk_sdk::{
        encryption::{
            auth_encryption::{AeCiphertext, AeKey},
            elgamal::{ElGamalCiphertext, ElGamalKeypair, ElGamalPubkey},
            pod::{auth_encryption::PodAeCiphertext, elgamal::{PodElGamalCiphertext, PodElGamalPubkey}},
        },
        zk_elgamal_proof_program::{
            self as zk_program,
            instruction::{ContextStateInfo, ProofInstruction},
            proof_data::{PubkeyValidityProofData, ZkProofData},
            state::ProofContextState,
        },
    },
};

const DECIMALS: u8 = 6;
const FEE_BPS: u16 = 50;
const MAX_FEE: u64 = 5_000_000;

// ------------------------------------------------------------ plumbing (given)

/// Reinterpret a pod value from one zk-sdk version as the other (same bytes, same size).
fn cast<A: Pod, B: Pod>(a: A) -> B {
    bytemuck::cast(a)
}

fn setup() -> (LiteSVM, Keypair) {
    let mut svm = LiteSVM::new();
    let bytes = include_bytes!(concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/turbin3_token_22.so"));
    svm.add_program(turbin3_token_22::id(), bytes).unwrap();
    let issuer = Keypair::new();
    svm.airdrop(&issuer.pubkey(), 100_000_000_000).unwrap();
    (svm, issuer)
}

fn send(svm: &mut LiteSVM, ixs: &[Instruction], payer: &Keypair, signers: &[&Keypair]) -> bool {
    let msg = Message::new_with_blockhash(ixs, Some(&payer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), signers).unwrap();
    let res = svm.send_transaction(tx);
    if let Err(e) = &res {
        println!("tx failed: {:?}\nlogs:\n{}", e.err, e.meta.logs.join("\n"));
    }
    svm.expire_blockhash();
    res.is_ok()
}

/// Verify a proof into a fresh context-state account (2 transactions: create, verify).
/// Token-2022 then just checks "this account holds a verified proof of the right type".
/// Doing this for every proof keeps each transaction under the 1232-byte limit.
fn verify_into_context<T, U>(svm: &mut LiteSVM, payer: &Keypair, kind: ProofInstruction, proof: &T) -> Pubkey
where
    T: Pod + ZkProofData<U>,
    U: Pod,
{
    let ctx = Keypair::new();
    let space = std::mem::size_of::<ProofContextState<U>>();
    let rent = svm.minimum_balance_for_rent_exemption(space);
    let create = anchor_lang::solana_program::system_instruction::create_account(
        &payer.pubkey(), &ctx.pubkey(), rent, space as u64, &zk_program::id(),
    );
    assert!(send(svm, &[create], payer, &[payer, &ctx]), "create context account failed");
    let verify = kind.encode_verify_proof(
        Some(ContextStateInfo { context_state_account: &ctx.pubkey(), context_state_authority: &payer.pubkey() }),
        proof,
    );
    // Range proofs are expensive: ask for more compute than the default 200k units.
    assert!(send(svm, &[compute_budget(400_000), verify], payer, &[payer]), "proof verification failed: {}", std::any::type_name::<T>());
    ctx.pubkey()
}

/// ComputeBudget::SetComputeUnitLimit, built by hand (discriminator 2 + u32 LE).
fn compute_budget(units: u32) -> Instruction {
    let mut data = vec![2u8];
    data.extend_from_slice(&units.to_le_bytes());
    Instruction::new_with_bytes(
        "ComputeBudget111111111111111111111111111111".parse().unwrap(),
        &data,
        vec![],
    )
}

struct Issuer {
    kp: Keypair,
    /// ElGamal key that can decrypt the confidential *fees* (withdraw-withheld authority).
    fee_elgamal: ElGamalKeypair,
}

struct User {
    kp: Keypair,
    ata: Pubkey,
    elgamal: ElGamalKeypair,
    aes: AeKey,
}

fn create_mint_v2(svm: &mut LiteSVM, issuer: &Issuer, seizer: &Pubkey) -> Keypair {
    let mint = Keypair::new();
    let fee_pk: PodElGamalPubkey = (*issuer.fee_elgamal.pubkey()).into();
    let ix = Instruction::new_with_bytes(
        turbin3_token_22::id(),
        &turbin3_token_22::instruction::CreateMintV2 {
            args: CreateMintV2Args {
                base: CreateMintArgs {
                    decimals: DECIMALS,
                    transfer_fee_basis_points: FEE_BPS,
                    maximum_fee: MAX_FEE,
                    name: "Remit USD (private)".into(),
                    symbol: "prUSD".into(),
                    uri: "https://example.com/prusd.json".into(),
                },
                seizure_authority: *seizer,
                auditor_elgamal_pubkey: None,
                withdraw_withheld_authority_elgamal_pubkey: cast(fee_pk),
            },
        }
        .data(),
        turbin3_token_22::accounts::CreateMintV2 {
            issuer: issuer.kp.pubkey(),
            mint: mint.pubkey(),
            token_program: spl_token_2022::ID,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    assert!(send(svm, &[ix], &issuer.kp, &[&issuer.kp, &mint]), "create_mint_v2 failed");
    mint
}

fn thaw(svm: &mut LiteSVM, issuer: &Keypair, mint: &Pubkey, ata: &Pubkey) {
    let ix = Instruction::new_with_bytes(
        turbin3_token_22::id(),
        &turbin3_token_22::instruction::ThawAfterKyc {}.data(),
        turbin3_token_22::accounts::ThawAfterKyc {
            freeze_authority: issuer.pubkey(),
            mint: *mint,
            token_account: *ata,
            token_program: spl_token_2022::ID,
        }
        .to_account_metas(None),
    );
    assert!(send(svm, &[ix], issuer, &[issuer]), "thaw failed");
}

fn ct_state(svm: &LiteSVM, ata: &Pubkey) -> ConfidentialTransferAccount {
    let acc = svm.get_account(ata).unwrap();
    let s = StateWithExtensions::<TokenAccount>::unpack(&acc.data).unwrap();
    *s.get_extension::<ConfidentialTransferAccount>().unwrap()
}

fn public_balance(svm: &LiteSVM, ata: &Pubkey) -> u64 {
    let acc = svm.get_account(ata).unwrap();
    StateWithExtensions::<TokenAccount>::unpack(&acc.data).unwrap().base.amount
}

/// The owner's private view of their *available* confidential balance (AES-decrypted).
fn confidential_available(u: &User, ct: &ConfidentialTransferAccount) -> u64 {
    let pod: PodAeCiphertext = cast(ct.decryptable_available_balance);
    u.aes.decrypt(&AeCiphertext::try_from(pod).unwrap()).unwrap()
}

/// Encrypt a balance for the owner's eyes only, in the layout Token-2022 expects.
fn decryptable<T: Pod>(u: &User, amount: u64) -> T {
    let pod: PodAeCiphertext = u.aes.encrypt(amount).into();
    cast(pod)
}

fn elgamal_ct(pod4: impl Pod) -> ElGamalCiphertext {
    let pod: PodElGamalCiphertext = cast(pod4);
    ElGamalCiphertext::try_from(pod).unwrap()
}

// ------------------------------------------------------------ the lifecycle

/// Task 6, step 1 — ConfigureAccount. OWNER-only: unlike ATA creation (anyone can pay
/// for it), only the owner can prove they hold the ElGamal secret for this account.
fn configure(svm: &mut LiteSVM, user: &User, mint: &Pubkey) {
    // ---- YOUR CODE: ConfigureAccount (owner-only) ------------------- (~12 lines)
    // a) Build a PubkeyValidityProofData from user.elgamal ("I own the secret for this pubkey")
    //    and verify it into a context account with verify_into_context(..., VerifyPubkeyValidity, ...).
    // b) The ATA has no room for the confidential extensions yet. Build
    //    spl_token_2022::instruction::reallocate(program, account, payer, owner, &[], &[extension types])
    //    for ConfidentialTransferAccount AND ConfidentialTransferFeeAmount.
    // c) ct_ix::configure_account(program, ata, mint, &decryptable(user, 0), 65_536,
    //        owner, &[], ProofLocation::ContextStateAccount(&ctx))  → returns Vec<Instruction>
    // d) Send realloc + configure in ONE transaction, signed by the owner.
    todo!("Task 6: configure the account");
}

/// Anyone may create the ATA; KYC thaws it; only the OWNER can configure it for
/// confidential use (they must prove they hold the ElGamal secret); then the
/// mint's confidential-transfer authority approves it (approve policy = manual).
fn onboard(svm: &mut LiteSVM, issuer: &Keypair, mint: &Pubkey) -> User {
    let kp = Keypair::new();
    svm.airdrop(&kp.pubkey(), 10_000_000_000).unwrap();

    // 1. anyone (here: the issuer) creates the ATA → starts Frozen (DefaultAccountState)   (given)
    let ix = create_associated_token_account(&issuer.pubkey(), &kp.pubkey(), mint, &spl_token_2022::ID);
    assert!(send(svm, &[ix], issuer, &[issuer]));
    let ata = get_associated_token_address_with_program_id(&kp.pubkey(), mint, &spl_token_2022::ID);

    // 2. KYC   (given)
    thaw(svm, issuer, mint, &ata);

    // 3. owner derives keys from their wallet signature   (given)
    let elgamal = ElGamalKeypair::new_from_signer(&kp, ata.as_ref()).unwrap();
    let aes = AeKey::new_from_signer(&kp, ata.as_ref()).unwrap();
    let user = User { kp, ata, elgamal, aes };

    configure(svm, &user, mint);

    // ---- YOUR CODE: manual approval ----------------------------------- (~2 lines)
    // The mint was created with auto_approve = false. Who must now call
    // ct_ix::approve_account(...), and who signs?
    todo!("Task 6: approve the account");

    user
}

fn deposit(svm: &mut LiteSVM, u: &User, mint: &Pubkey, amount: u64) {
    // ---- YOUR CODE: DepositConfidentialTokens ------------------------ (~2 lines)
    // ct_ix::deposit(program, token_account, mint, amount, decimals, owner, &[])
    // Question: does a deposit need a ZK proof? Why / why not?
    todo!("Task 6: deposit")
}

fn apply_pending(svm: &mut LiteSVM, u: &User) {
    // ---- YOUR CODE: ApplyPendingBalance ------------------------------ (~8 lines)
    // 1. let ct = ct_state(svm, &u.ata);
    // 2. The pending balance is split into two ElGamal ciphertexts: lo (16 bits) and hi (32 bits).
    //    Decrypt each:  u.elgamal.secret().decrypt_u32(&elgamal_ct(ct.pending_balance_lo)).unwrap()
    // 3. new_available = confidential_available(u, &ct) + lo + (hi << 16)
    // 4. ct_ix::apply_pending_balance(program, ata,
    //        expected_pending_balance_credit_counter = u64::from(ct.pending_balance_credit_counter),
    //        &decryptable(u, new_available), owner, &[])
    // Why does the program need YOU to supply new_available (encrypted with your AES key)?
    todo!("Task 6: apply pending balance")
}

fn confidential_transfer(svm: &mut LiteSVM, from: &User, to: &User, issuer: &Issuer, mint: &Pubkey, amount: u64) {
    let ct = ct_state(svm, &from.ata);
    let available = confidential_available(from, &ct);
    let to_pk: PodElGamalPubkey = cast(ct_state(svm, &to.ata).elgamal_pubkey);
    let proofs = transfer_with_fee_split_proof_data(
        &elgamal_ct(ct.available_balance),
        &AeCiphertext::try_from(cast::<_, PodAeCiphertext>(ct.decryptable_available_balance)).unwrap(),
        amount,
        &from.elgamal,
        &from.aes,
        &ElGamalPubkey::try_from(to_pk).unwrap(),
        None,
        issuer.fee_elgamal.pubkey(),
        FEE_BPS,
        MAX_FEE,
    )
    .unwrap();
    let p = &from.kp;
    let validity = &proofs.transfer_amount_ciphertext_validity_proof_data_with_ciphertext;
    let eq = verify_into_context(svm, p, ProofInstruction::VerifyCiphertextCommitmentEquality, &proofs.equality_proof_data);
    let v3 = verify_into_context(svm, p, ProofInstruction::VerifyBatchedGroupedCiphertext3HandlesValidity, &validity.proof_data);
    let pct = verify_into_context(svm, p, ProofInstruction::VerifyPercentageWithCap, &proofs.percentage_with_cap_proof_data);
    let v2 = verify_into_context(svm, p, ProofInstruction::VerifyBatchedGroupedCiphertext2HandlesValidity, &proofs.fee_ciphertext_validity_proof_data);
    let rng = verify_into_context(svm, p, ProofInstruction::VerifyBatchedRangeProofU256, &proofs.range_proof_data);
    // ---- YOUR CODE: the confidential Transfer ------------------------ (~12 lines)
    // All five proofs are verified above into context accounts (eq, v3, pct, v2, rng).
    // Build ct_ix::transfer_with_fee(...) — see its signature in LEARNING.md Module 9.
    //   new_source_decryptable_available_balance = decryptable(from, available - amount)
    //   auditor ciphertexts                      = cast(validity.ciphertext_lo / _hi)
    //   each proof                               = ProofLocation::ContextStateAccount(&addr)
    let ixs: Vec<Instruction> = todo!("Task 6: confidential transfer");
    assert!(send(svm, &ixs, &from.kp, &[&from.kp]), "confidential transfer failed");
}

fn withdraw(svm: &mut LiteSVM, u: &User, mint: &Pubkey, amount: u64) {
    // ---- YOUR CODE: WithdrawConfidentialTokens ----------------------- (~10 lines)
    // Model it on confidential_transfer above, but simpler:
    //   withdraw_proof_data(&elgamal_ct(ct.available_balance), available, amount, &u.elgamal)
    //   → .equality_proof_data  (VerifyCiphertextCommitmentEquality)
    //   → .range_proof_data     (VerifyBatchedRangeProofU64)
    //   ct_ix::withdraw(program, ata, mint, amount, DECIMALS,
    //                   &decryptable(u, available - amount), owner, &[], eq_location, range_location)
    // Note: withdraw only spends AVAILABLE balance — which is why the test applies pending first.
    todo!("Task 6: withdraw")
}

// ------------------------------------------------------------ tests

#[test]
fn task5_mint_v2_carries_forward_and_adds_extensions() {
    let (mut svm, kp) = setup();
    let issuer = Issuer { kp, fee_elgamal: ElGamalKeypair::new_rand() };
    let seizer = Keypair::new();
    let mint = create_mint_v2(&mut svm, &issuer, &seizer.pubkey());

    let acc = svm.get_account(&mint.pubkey()).unwrap();
    let s = StateWithExtensions::<Mint>::unpack(&acc.data).unwrap();
    let types = s.get_extension_types().unwrap();
    for t in [
        // carried forward from v1
        ExtensionType::TransferFeeConfig, ExtensionType::MetadataPointer,
        ExtensionType::DefaultAccountState, ExtensionType::MintCloseAuthority,
        ExtensionType::TokenMetadata,
        // new in v2
        ExtensionType::PermanentDelegate, ExtensionType::ConfidentialTransferMint,
        // required because fees + confidentiality coexist
        ExtensionType::ConfidentialTransferFeeConfig,
    ] {
        assert!(types.contains(&t), "missing {t:?}");
    }
    let ct = s.get_extension::<ConfidentialTransferMint>().unwrap();
    assert!(!bool::from(ct.auto_approve_new_accounts), "approve policy must be manual");
    let pd = s.get_extension::<PermanentDelegate>().unwrap();
    assert_eq!(Option::<Pubkey>::from(pd.delegate), Some(seizer.pubkey()));
    assert!(s.get_extension::<ConfidentialTransferFeeConfig>().is_ok());
}

#[test]
fn task6_unapproved_account_cannot_deposit() {
    let (mut svm, kp) = setup();
    let issuer = Issuer { kp, fee_elgamal: ElGamalKeypair::new_rand() };
    let mint = create_mint_v2(&mut svm, &issuer, &Keypair::new().pubkey()).pubkey();
    let alice = onboard(&mut svm, &issuer.kp, &mint);
    let mint_to = spl_token_2022::instruction::mint_to(&spl_token_2022::ID, &mint, &alice.ata, &issuer.kp.pubkey(), &[], 1_000_000).unwrap();
    assert!(send(&mut svm, &[mint_to], &issuer.kp, &[&issuer.kp]));
    // sanity: approved account can deposit
    deposit(&mut svm, &alice, &mint, 1_000_000);

    // a second user who configures but is NOT approved
    let bob = Keypair::new();
    svm.airdrop(&bob.pubkey(), 1_000_000_000).unwrap();
    assert!(send(&mut svm, &[create_associated_token_account(&issuer.kp.pubkey(), &bob.pubkey(), &mint, &spl_token_2022::ID)], &issuer.kp, &[&issuer.kp]));
    let bob_ata = get_associated_token_address_with_program_id(&bob.pubkey(), &mint, &spl_token_2022::ID);
    thaw(&mut svm, &issuer.kp, &mint, &bob_ata);
    let elgamal = ElGamalKeypair::new_from_signer(&bob, bob_ata.as_ref()).unwrap();
    let aes = AeKey::new_from_signer(&bob, bob_ata.as_ref()).unwrap();
    let u = User { kp: bob, ata: bob_ata, elgamal, aes };
    configure(&mut svm, &u, &mint); // configured, but never approved
    let mint_to = spl_token_2022::instruction::mint_to(&spl_token_2022::ID, &mint, &u.ata, &issuer.kp.pubkey(), &[], 1_000_000).unwrap();
    assert!(send(&mut svm, &[mint_to], &issuer.kp, &[&issuer.kp]));
    let ix = ct_ix::deposit(&spl_token_2022::ID, &u.ata, &mint, 1_000_000, DECIMALS, &u.kp.pubkey(), &[]).unwrap();
    assert!(!send(&mut svm, &[ix], &u.kp, &[&u.kp]), "unapproved account must not deposit");
}

#[test]
fn task6_full_confidential_lifecycle() {
    let (mut svm, kp) = setup();
    let issuer = Issuer { kp, fee_elgamal: ElGamalKeypair::new_rand() };
    let mint = create_mint_v2(&mut svm, &issuer, &Keypair::new().pubkey()).pubkey();
    let alice = onboard(&mut svm, &issuer.kp, &mint);
    let bob = onboard(&mut svm, &issuer.kp, &mint);

    let mint_to = spl_token_2022::instruction::mint_to(&spl_token_2022::ID, &mint, &alice.ata, &issuer.kp.pubkey(), &[], 1_000_000_000).unwrap();
    assert!(send(&mut svm, &[mint_to], &issuer.kp, &[&issuer.kp]));

    // Deposit: public → PENDING (not yet spendable)
    deposit(&mut svm, &alice, &mint, 400_000_000);
    assert_eq!(public_balance(&svm, &alice.ata), 600_000_000);
    assert_eq!(confidential_available(&alice, &ct_state(&svm, &alice.ata)), 0, "deposit lands in pending");

    // ApplyPendingBalance: pending → available
    apply_pending(&mut svm, &alice);
    assert_eq!(confidential_available(&alice, &ct_state(&svm, &alice.ata)), 400_000_000);

    // Confidential transfer (with fee) → lands in Bob's PENDING balance
    let amount = 100_000_000;
    confidential_transfer(&mut svm, &alice, &bob, &issuer, &mint, amount);
    assert_eq!(confidential_available(&alice, &ct_state(&svm, &alice.ata)), 300_000_000);
    assert_eq!(confidential_available(&bob, &ct_state(&svm, &bob.ata)), 0);

    // Withdraw BEFORE applying pending must fail: nothing is available yet
    let ct = ct_state(&svm, &bob.ata);
    assert!(withdraw_proof_data(&elgamal_ct(ct.available_balance), 0, 1, &bob.elgamal).is_err());

    // Apply, then withdraw (confidential → public)
    let fee = 500_000; // 0.5 % of 100 tokens
    apply_pending(&mut svm, &bob);
    assert_eq!(confidential_available(&bob, &ct_state(&svm, &bob.ata)), amount - fee);
    withdraw(&mut svm, &bob, &mint, amount - fee);
    assert_eq!(public_balance(&svm, &bob.ata), amount - fee);
    assert_eq!(confidential_available(&bob, &ct_state(&svm, &bob.ata)), 0);
}

#[test]
fn finding_permanent_delegate_cannot_reach_confidential_balance() {
    let (mut svm, kp) = setup();
    let issuer = Issuer { kp, fee_elgamal: ElGamalKeypair::new_rand() };
    let seizer = Keypair::new();
    svm.airdrop(&seizer.pubkey(), 1_000_000_000).unwrap();
    let mint = create_mint_v2(&mut svm, &issuer, &seizer.pubkey()).pubkey();
    let sanctioned = onboard(&mut svm, &issuer.kp, &mint);
    let treasury = onboard(&mut svm, &issuer.kp, &mint);
    let mint_to = spl_token_2022::instruction::mint_to(&spl_token_2022::ID, &mint, &sanctioned.ata, &issuer.kp.pubkey(), &[], 1_000_000_000).unwrap();
    assert!(send(&mut svm, &[mint_to], &issuer.kp, &[&issuer.kp]));

    // The user front-runs the seizure: moves 900 of 1000 tokens into the confidential balance.
    deposit(&mut svm, &sanctioned, &mint, 900_000_000);
    apply_pending(&mut svm, &sanctioned);

    // The permanent delegate can still seize the PUBLIC part...
    let seize = |amt| spl_token_2022::extension::transfer_fee::instruction::transfer_checked_with_fee(
        &spl_token_2022::ID, &sanctioned.ata, &mint, &treasury.ata, &seizer.pubkey(), &[], amt, DECIMALS,
        (amt * FEE_BPS as u64).div_ceil(10_000).min(MAX_FEE),
    ).unwrap();
    assert!(send(&mut svm, &[seize(100_000_000)], &seizer, &[&seizer]), "public seizure should work");
    assert_eq!(public_balance(&svm, &sanctioned.ata), 0);

    // ...but there is no public balance left, and the delegate has no instruction
    // that moves the encrypted balance (it would need the owner's ElGamal secret
    // to build the proofs).
    assert!(!send(&mut svm, &[seize(1)], &seizer, &[&seizer]), "nothing public left to seize");
    assert_eq!(confidential_available(&sanctioned, &ct_state(&svm, &sanctioned.ata)), 900_000_000);
}
