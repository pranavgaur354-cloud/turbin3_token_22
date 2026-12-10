//! Extension challenge: delegated automation keeps working under CPI Guard.
//!
//! Run with:  anchor build && cargo test -p agent --test test_agent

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
            extension::{cpi_guard, ExtensionType, StateWithExtensions},
            state::Account as TokenAccount,
        },
    },
    litesvm::LiteSVM,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
    turbin3_token_22::CreateMintArgs,
};

const DECIMALS: u8 = 6;
const FEE_BPS: u16 = 50;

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

fn balance(svm: &LiteSVM, ata: &Pubkey) -> u64 {
    let acc = svm.get_account(ata).unwrap();
    StateWithExtensions::<TokenAccount>::unpack(&acc.data).unwrap().base.amount
}

struct World {
    svm: LiteSVM,
    mint: Pubkey,
    alice: Keypair,
    alice_ata: Pubkey,
    bob_ata: Pubkey,
    operator: Keypair,
    agent_pda: Pubkey,
}

/// Stablecoin from Part 1, Alice + Bob KYC'd, Alice holds 1000 tokens.
fn world() -> World {
    let mut svm = LiteSVM::new();
    let stable = include_bytes!(concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/turbin3_token_22.so"));
    let agent_so = include_bytes!(concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/agent.so"));
    svm.add_program(turbin3_token_22::id(), stable).unwrap();
    svm.add_program(agent::id(), agent_so).unwrap();

    let issuer = Keypair::new();
    let alice = Keypair::new();
    let bob = Keypair::new();
    let operator = Keypair::new();
    for k in [&issuer, &alice, &bob, &operator] {
        svm.airdrop(&k.pubkey(), 10_000_000_000).unwrap();
    }

    let mint = Keypair::new();
    let ix = Instruction::new_with_bytes(
        turbin3_token_22::id(),
        &turbin3_token_22::instruction::CreateMint {
            args: CreateMintArgs {
                decimals: DECIMALS,
                transfer_fee_basis_points: FEE_BPS,
                maximum_fee: 5_000_000,
                name: "Remit USD".into(),
                symbol: "rUSD".into(),
                uri: "https://example.com/rusd.json".into(),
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
    assert!(send(&mut svm, &[ix], &issuer, &[&issuer, &mint]));
    let mint = mint.pubkey();

    let mut atas = vec![];
    for owner in [&alice, &bob] {
        let ix = create_associated_token_account(&issuer.pubkey(), &owner.pubkey(), &mint, &spl_token_2022::ID);
        assert!(send(&mut svm, &[ix], &issuer, &[&issuer]));
        let ata = get_associated_token_address_with_program_id(&owner.pubkey(), &mint, &spl_token_2022::ID);
        let thaw = Instruction::new_with_bytes(
            turbin3_token_22::id(),
            &turbin3_token_22::instruction::ThawAfterKyc {}.data(),
            turbin3_token_22::accounts::ThawAfterKyc {
                freeze_authority: issuer.pubkey(),
                mint,
                token_account: ata,
                token_program: spl_token_2022::ID,
            }
            .to_account_metas(None),
        );
        assert!(send(&mut svm, &[thaw], &issuer, &[&issuer]));
        atas.push(ata);
    }
    let mint_to = spl_token_2022::instruction::mint_to(&spl_token_2022::ID, &mint, &atas[0], &issuer.pubkey(), &[], 1_000_000_000).unwrap();
    assert!(send(&mut svm, &[mint_to], &issuer, &[&issuer]));

    let agent_pda = Pubkey::find_program_address(
        &[agent::AGENT_SEED, alice.pubkey().as_ref(), operator.pubkey().as_ref()],
        &agent::id(),
    )
    .0;
    World { svm, mint, alice, alice_ata: atas[0], bob_ata: atas[1], operator, agent_pda }
}

fn execute_ix(w: &World, amount: u64) -> Instruction {
    Instruction::new_with_bytes(
        agent::id(),
        &agent::instruction::ExecuteTransfer { amount }.data(),
        agent::accounts::ExecuteTransfer {
            operator: w.operator.pubkey(),
            owner: w.alice.pubkey(),
            agent_authority: w.agent_pda,
            mint: w.mint,
            source: w.alice_ata,
            destination: w.bob_ata,
            token_program: spl_token_2022::ID,
        }
        .to_account_metas(None),
    )
}

fn owner_cpi_ix(w: &World, amount: u64) -> Instruction {
    Instruction::new_with_bytes(
        agent::id(),
        &agent::instruction::TransferAsOwner { amount }.data(),
        agent::accounts::TransferAsOwner {
            owner: w.alice.pubkey(),
            mint: w.mint,
            source: w.alice_ata,
            destination: w.bob_ata,
            token_program: spl_token_2022::ID,
        }
        .to_account_metas(None),
    )
}

#[test]
fn delegated_transfer_survives_cpi_guard() {
    let mut w = world();
    let alice = w.alice.insecure_clone();
    let operator = w.operator.insecure_clone();

    // 1. Alice approves the agent PDA for 300 tokens (top-level instruction, signed by Alice).
    let approve = spl_token_2022::instruction::approve_checked(
        &spl_token_2022::ID, &w.alice_ata, &w.mint, &w.agent_pda, &alice.pubkey(), &[], 300_000_000, DECIMALS,
    )
    .unwrap();
    assert!(send(&mut w.svm, &[approve], &alice, &[&alice]));

    // 2. Before CPI Guard: both paths work.
    let ix = execute_ix(&w, 100_000_000); // build first: `send` needs `&mut w.svm`
    assert!(send(&mut w.svm, &[ix], &operator, &[&operator]), "delegated transfer (no guard)");
    let ix = owner_cpi_ix(&w, 1_000_000); // build first: `send` needs `&mut w.svm`
    assert!(send(&mut w.svm, &[ix], &alice, &[&alice]), "owner CPI transfer (no guard)");

    // 3. Alice enables CPI Guard on her account (grow the account, then enable — owner-signed, top level).
    let realloc = spl_token_2022::instruction::reallocate(
        &spl_token_2022::ID, &w.alice_ata, &alice.pubkey(), &alice.pubkey(), &[], &[ExtensionType::CpiGuard],
    )
    .unwrap();
    let enable = cpi_guard::instruction::enable_cpi_guard(&spl_token_2022::ID, &w.alice_ata, &alice.pubkey(), &[]).unwrap();
    assert!(send(&mut w.svm, &[realloc, enable], &alice, &[&alice]));

    // 4. Owner-authority CPI is now BLOCKED...
    let ix = owner_cpi_ix(&w, 1_000_000); // build first: `send` needs `&mut w.svm`
    assert!(!send(&mut w.svm, &[ix], &alice, &[&alice]), "CPI Guard must block owner CPI transfers");

    // 5. ...but the delegated path works UNMODIFIED (same instruction, same accounts).
    let before = balance(&w.svm, &w.alice_ata);
    let ix = execute_ix(&w, 100_000_000); // build first: `send` needs `&mut w.svm`
    assert!(send(&mut w.svm, &[ix], &operator, &[&operator]), "delegated transfer under CPI Guard");
    assert_eq!(balance(&w.svm, &w.alice_ata), before - 100_000_000);

    // 6. The allowance still bounds the agent: 100 left, so 150 fails.
    let ix = execute_ix(&w, 150_000_000); // build first: `send` needs `&mut w.svm`
    assert!(!send(&mut w.svm, &[ix], &operator, &[&operator]), "allowance exceeded");
}
