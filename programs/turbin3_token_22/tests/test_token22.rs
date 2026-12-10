//! End-to-end tests for the remittance stablecoin.
//!
//! These tests are your "definition of done". They are written for you —
//! read them to understand what each TODO in `src/instructions/` must achieve.
//!
//! Run with:   anchor build && cargo test -p turbin3_token_22 --test test_token22
//! (`anchor build` compiles the on-chain .so that LiteSVM loads.)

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
                default_account_state::DefaultAccountState,
                metadata_pointer::MetadataPointer,
                mint_close_authority::MintCloseAuthority,
                transfer_fee::{TransferFeeAmount, TransferFeeConfig},
                BaseStateWithExtensions, ExtensionType, StateWithExtensions,
            },
            state::{Account as TokenAccount, AccountState, Mint},
        },
        token_2022_extensions::spl_token_metadata_interface::state::TokenMetadata,
    },
    litesvm::LiteSVM,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
    turbin3_token_22::CreateMintArgs,
};

const DECIMALS: u8 = 6;
const FEE_BPS: u16 = 50; // 0.50 %
const MAX_FEE: u64 = 5_000_000; // 5 tokens (6 decimals)

// ------------------------------------------------------------------ helpers

fn setup() -> (LiteSVM, Keypair) {
    let mut svm = LiteSVM::new();
    let bytes = include_bytes!(concat!(
        env!("CARGO_TARGET_TMPDIR"),
        "/../deploy/turbin3_token_22.so"
    ));
    svm.add_program(turbin3_token_22::id(), bytes).unwrap();
    let issuer = Keypair::new();
    svm.airdrop(&issuer.pubkey(), 10_000_000_000).unwrap();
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

fn create_mint(svm: &mut LiteSVM, issuer: &Keypair) -> Keypair {
    let mint = Keypair::new();
    let ix = Instruction::new_with_bytes(
        turbin3_token_22::id(),
        &turbin3_token_22::instruction::CreateMint {
            args: CreateMintArgs {
                decimals: DECIMALS,
                transfer_fee_basis_points: FEE_BPS,
                maximum_fee: MAX_FEE,
                name: "Remit USD".to_string(),
                symbol: "rUSD".to_string(),
                uri: "https://example.com/rusd.json".to_string(),
            },
        }
        .data(),
        turbin3_token_22::accounts::CreateMint {
            issuer: issuer.pubkey(),
            mint: mint.pubkey(),
            token_program: spl_token_2022::ID,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    assert!(send(svm, &[ix], issuer, &[issuer, &mint]), "create_mint failed");
    mint
}

fn open_ata(svm: &mut LiteSVM, payer: &Keypair, owner: &Pubkey, mint: &Pubkey) -> Pubkey {
    let ix = create_associated_token_account(&payer.pubkey(), owner, mint, &spl_token_2022::ID);
    assert!(send(svm, &[ix], payer, &[payer]), "create ATA failed");
    get_associated_token_address_with_program_id(owner, mint, &spl_token_2022::ID)
}

fn thaw_ix(authority: &Pubkey, mint: &Pubkey, token_account: &Pubkey) -> Instruction {
    Instruction::new_with_bytes(
        turbin3_token_22::id(),
        &turbin3_token_22::instruction::ThawAfterKyc {}.data(),
        turbin3_token_22::accounts::ThawAfterKyc {
            freeze_authority: *authority,
            mint: *mint,
            token_account: *token_account,
            token_program: spl_token_2022::ID,
        }
        .to_account_metas(None),
    )
}

fn transfer_ix(sender: &Pubkey, mint: &Pubkey, src: &Pubkey, dst: &Pubkey, amount: u64) -> Instruction {
    Instruction::new_with_bytes(
        turbin3_token_22::id(),
        &turbin3_token_22::instruction::TransferWithFee { amount }.data(),
        turbin3_token_22::accounts::TransferWithFee {
            sender: *sender,
            mint: *mint,
            source: *src,
            destination: *dst,
            token_program: spl_token_2022::ID,
        }
        .to_account_metas(None),
    )
}

fn token_account_state(svm: &LiteSVM, addr: &Pubkey) -> (AccountState, u64, u64) {
    let acc = svm.get_account(addr).unwrap();
    let state = StateWithExtensions::<TokenAccount>::unpack(&acc.data).unwrap();
    let withheld: u64 = state.get_extension::<TransferFeeAmount>().unwrap().withheld_amount.into();
    (state.base.state, state.base.amount, withheld)
}

// ------------------------------------------------------------------ Task 1

#[test]
fn task1_mint_has_all_extensions_and_metadata() {
    let (mut svm, issuer) = setup();
    let mint = create_mint(&mut svm, &issuer);

    let acc = svm.get_account(&mint.pubkey()).unwrap();
    assert_eq!(acc.owner, spl_token_2022::ID, "mint must be owned by Token-2022");

    let state = StateWithExtensions::<Mint>::unpack(&acc.data).unwrap();
    assert!(state.base.is_initialized);
    assert_eq!(state.base.decimals, DECIMALS);
    assert_eq!(Option::<Pubkey>::from(state.base.freeze_authority), Some(issuer.pubkey()));

    let types = state.get_extension_types().unwrap();
    for t in [
        ExtensionType::TransferFeeConfig,
        ExtensionType::MetadataPointer,
        ExtensionType::DefaultAccountState,
        ExtensionType::MintCloseAuthority,
        ExtensionType::TokenMetadata,
    ] {
        assert!(types.contains(&t), "missing extension {t:?}");
    }

    let fee = state.get_extension::<TransferFeeConfig>().unwrap();
    assert_eq!(u16::from(fee.newer_transfer_fee.transfer_fee_basis_points), FEE_BPS);
    assert_eq!(u64::from(fee.newer_transfer_fee.maximum_fee), MAX_FEE);

    let ptr = state.get_extension::<MetadataPointer>().unwrap();
    assert_eq!(Option::<Pubkey>::from(ptr.metadata_address), Some(mint.pubkey()), "pointer must target the mint itself");

    let das = state.get_extension::<DefaultAccountState>().unwrap();
    assert_eq!(das.state, AccountState::Frozen as u8);

    let close = state.get_extension::<MintCloseAuthority>().unwrap();
    assert_eq!(Option::<Pubkey>::from(close.close_authority), Some(issuer.pubkey()));

    let md = state.get_variable_len_extension::<TokenMetadata>().unwrap();
    assert_eq!(md.symbol, "rUSD");
}

// ------------------------------------------------------------------ Task 4

#[test]
fn task4_new_accounts_start_frozen_and_only_freeze_authority_can_thaw() {
    let (mut svm, issuer) = setup();
    let mint = create_mint(&mut svm, &issuer);
    let alice = Keypair::new();
    svm.airdrop(&alice.pubkey(), 1_000_000_000).unwrap();
    let alice_ata = open_ata(&mut svm, &issuer, &alice.pubkey(), &mint.pubkey());

    assert_eq!(token_account_state(&svm, &alice_ata).0, AccountState::Frozen, "DefaultAccountState should freeze new accounts");

    // A random signer cannot thaw.
    let ix = thaw_ix(&alice.pubkey(), &mint.pubkey(), &alice_ata);
    assert!(!send(&mut svm, &[ix], &alice, &[&alice]), "non-authority thaw must fail");

    // The freeze authority can ("KYC cleared").
    let ix = thaw_ix(&issuer.pubkey(), &mint.pubkey(), &alice_ata);
    assert!(send(&mut svm, &[ix], &issuer, &[&issuer]), "authority thaw failed");
    assert_eq!(token_account_state(&svm, &alice_ata).0, AccountState::Initialized);

    // Thawing an already-thawed account is rejected.
    let ix = thaw_ix(&issuer.pubkey(), &mint.pubkey(), &alice_ata);
    assert!(!send(&mut svm, &[ix], &issuer, &[&issuer]), "double thaw must fail");

    // The mint-level default is untouched: the NEXT account is still frozen.
    let bob = Keypair::new();
    let bob_ata = open_ata(&mut svm, &issuer, &bob.pubkey(), &mint.pubkey());
    assert_eq!(token_account_state(&svm, &bob_ata).0, AccountState::Frozen);
}

// ------------------------------------------------------------------ Tasks 2 + 3

#[test]
fn task2_transfer_withholds_epoch_fee() {
    let (mut svm, issuer) = setup();
    let mint = create_mint(&mut svm, &issuer);
    let alice = Keypair::new();
    let bob = Keypair::new();
    svm.airdrop(&alice.pubkey(), 1_000_000_000).unwrap();
    let alice_ata = open_ata(&mut svm, &issuer, &alice.pubkey(), &mint.pubkey());
    let bob_ata = open_ata(&mut svm, &issuer, &bob.pubkey(), &mint.pubkey());

    // KYC Alice, then fund her.
    assert!(send(&mut svm, &[thaw_ix(&issuer.pubkey(), &mint.pubkey(), &alice_ata)], &issuer, &[&issuer]));
    let mint_to = spl_token_2022::instruction::mint_to(
        &spl_token_2022::ID, &mint.pubkey(), &alice_ata, &issuer.pubkey(), &[], 1_000_000_000,
    )
    .unwrap();
    assert!(send(&mut svm, &[mint_to], &issuer, &[&issuer]));

    // Bob has not cleared KYC: transfer must fail.
    let amount = 100_000_000; // 100 tokens -> 0.5 % = 0.5 tokens fee (below cap)
    let ix = transfer_ix(&alice.pubkey(), &mint.pubkey(), &alice_ata, &bob_ata, amount);
    assert!(!send(&mut svm, &[ix], &alice, &[&alice]), "transfer into frozen account must fail");

    // KYC Bob, transfer again.
    assert!(send(&mut svm, &[thaw_ix(&issuer.pubkey(), &mint.pubkey(), &bob_ata)], &issuer, &[&issuer]));
    let ix = transfer_ix(&alice.pubkey(), &mint.pubkey(), &alice_ata, &bob_ata, amount);
    assert!(send(&mut svm, &[ix], &alice, &[&alice]), "transfer failed");

    let expected_fee = amount * FEE_BPS as u64 / 10_000; // 500_000
    let (_, alice_bal, _) = token_account_state(&svm, &alice_ata);
    let (_, bob_bal, bob_withheld) = token_account_state(&svm, &bob_ata);
    assert_eq!(alice_bal, 1_000_000_000 - amount);
    assert_eq!(bob_bal, amount - expected_fee, "recipient receives amount minus fee");
    assert_eq!(bob_withheld, expected_fee, "fee is withheld in the recipient account");
}

#[test]
fn task2_fee_is_capped_at_maximum() {
    let (mut svm, issuer) = setup();
    let mint = create_mint(&mut svm, &issuer);
    let alice = Keypair::new();
    let bob = Keypair::new();
    svm.airdrop(&alice.pubkey(), 1_000_000_000).unwrap();
    let alice_ata = open_ata(&mut svm, &issuer, &alice.pubkey(), &mint.pubkey());
    let bob_ata = open_ata(&mut svm, &issuer, &bob.pubkey(), &mint.pubkey());
    for ata in [&alice_ata, &bob_ata] {
        assert!(send(&mut svm, &[thaw_ix(&issuer.pubkey(), &mint.pubkey(), ata)], &issuer, &[&issuer]));
    }
    let big = 10_000_000_000; // 10,000 tokens -> 0.5 % = 50 tokens, capped to 5
    let mint_to = spl_token_2022::instruction::mint_to(
        &spl_token_2022::ID, &mint.pubkey(), &alice_ata, &issuer.pubkey(), &[], big,
    )
    .unwrap();
    assert!(send(&mut svm, &[mint_to], &issuer, &[&issuer]));
    assert!(send(&mut svm, &[transfer_ix(&alice.pubkey(), &mint.pubkey(), &alice_ata, &bob_ata, big)], &alice, &[&alice]));
    let (_, bob_bal, bob_withheld) = token_account_state(&svm, &bob_ata);
    assert_eq!(bob_withheld, MAX_FEE);
    assert_eq!(bob_bal, big - MAX_FEE);
}
