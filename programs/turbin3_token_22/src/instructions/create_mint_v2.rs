//! TASK 5 — Re-issue the mint: everything from v1, plus seizure + confidentiality.
//!
//! Read first: LEARNING.md → Module 8 (PermanentDelegate) and Module 9 (confidential transfers).
//! Done when:  cargo test -p turbin3_token_22 --test test_confidential task5   passes.
//!
//! Why a NEW mint? ConfidentialTransferMint can only be initialized before InitializeMint,
//! like every other mint extension. A live mint can't gain it, so the issuer re-issues.
//!
//! What's given: the v1 parts you already wrote in Task 1 (sizing pattern, the
//! rent trick, the four v1 extensions, InitializeMint2, metadata).
//! What's new for you: three more extensions, and where they go in the order.

#![allow(unused_imports, unused_variables, unreachable_code)] // remove once you've filled in the TODOs

use anchor_lang::{
    prelude::*,
    solana_program::program::invoke,
    system_program::{create_account, CreateAccount},
};
use anchor_spl::{
    token_2022::{
        initialize_mint2,
        spl_token_2022::{
            extension::{
                confidential_transfer::instruction::initialize_mint as ct_initialize_mint,
                confidential_transfer_fee::instruction::initialize_confidential_transfer_fee_config,
                ExtensionType,
            },
            solana_zk_sdk::encryption::pod::elgamal::PodElGamalPubkey,
            state::{AccountState, Mint},
        },
        InitializeMint2, Token2022,
    },
    token_2022_extensions::{
        default_account_state_initialize, metadata_pointer_initialize,
        mint_close_authority_initialize, permanent_delegate_initialize,
        spl_pod::optional_keys::OptionalNonZeroPubkey,
        spl_token_metadata_interface::state::TokenMetadata, token_metadata_initialize,
        transfer_fee_initialize, DefaultAccountStateInitialize, MetadataPointerInitialize,
        MintCloseAuthorityInitialize, PermanentDelegateInitialize, TokenMetadataInitialize,
        TransferFeeInitialize,
    },
};

use crate::CreateMintArgs;

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct CreateMintV2Args {
    /// Same fields as v1 (decimals, fee, name, ...).
    pub base: CreateMintArgs,
    /// Who may move/burn tokens from ANY account of this mint (the regulator-facing key).
    pub seizure_authority: Pubkey,
    /// Optional ElGamal key that can decrypt every confidential transfer amount.
    pub auditor_elgamal_pubkey: Option<[u8; 32]>,
    /// ElGamal key that can decrypt the confidential FEES withheld in accounts.
    pub withdraw_withheld_authority_elgamal_pubkey: [u8; 32],
}

/// Accounts (given) — identical to v1.
#[derive(Accounts)]
pub struct CreateMintV2<'info> {
    #[account(mut)]
    pub issuer: Signer<'info>,
    #[account(mut)]
    pub mint: Signer<'info>,
    pub token_program: Program<'info, Token2022>,
    pub system_program: Program<'info, System>,
}

pub fn handle_create_mint_v2(ctx: Context<CreateMintV2>, args: CreateMintV2Args) -> Result<()> {
    let issuer = ctx.accounts.issuer.key();
    let mint = ctx.accounts.mint.key();
    let tp = ctx.accounts.token_program.to_account_info();
    let mi = ctx.accounts.mint.to_account_info();
    let base = args.base;

    // ------------------------------------------------------------------
    // STEP 1 — SIZE                                           (TODO, 3 lines)
    // ------------------------------------------------------------------
    // The four v1 extensions are listed. Add the three new FIXED-size ones:
    //   PermanentDelegate, ConfidentialTransferMint, and ...?
    // Hint: what does Token-2022 need when a mint has BOTH transfer fees AND
    // confidential transfers? (LEARNING.md "The extension the task didn't mention")
    let extensions = [
        ExtensionType::TransferFeeConfig,
        ExtensionType::MetadataPointer,
        ExtensionType::DefaultAccountState,
        ExtensionType::MintCloseAuthority,
        // TODO: three more
    ];
    let space = ExtensionType::try_calculate_account_len::<Mint>(&extensions)?;
    let metadata = TokenMetadata {
        update_authority: OptionalNonZeroPubkey::try_from(Some(issuer))?,
        mint,
        name: base.name.clone(),
        symbol: base.symbol.clone(),
        uri: base.uri.clone(),
        additional_metadata: vec![],
    };
    let lamports = Rent::get()?.minimum_balance(space + metadata.tlv_size_of()?);

    // STEP 2 — ALLOCATE (given)
    create_account(
        CpiContext::new(
            ctx.accounts.system_program.key(),
            CreateAccount { from: ctx.accounts.issuer.to_account_info(), to: mi.clone() },
        ),
        lamports,
        space as u64,
        &tp.key(),
    )?;

    // STEP 3 — v1 EXTENSIONS, carried forward (given)
    transfer_fee_initialize(
        CpiContext::new(tp.key(), TransferFeeInitialize { token_program_id: tp.clone(), mint: mi.clone() }),
        Some(&issuer),
        Some(&issuer),
        base.transfer_fee_basis_points,
        base.maximum_fee,
    )?;
    metadata_pointer_initialize(
        CpiContext::new(tp.key(), MetadataPointerInitialize { token_program_id: tp.clone(), mint: mi.clone() }),
        Some(issuer),
        Some(mint),
    )?;
    default_account_state_initialize(
        CpiContext::new(tp.key(), DefaultAccountStateInitialize { token_program_id: tp.clone(), mint: mi.clone() }),
        &AccountState::Frozen,
    )?;
    mint_close_authority_initialize(
        CpiContext::new(tp.key(), MintCloseAuthorityInitialize { token_program_id: tp.clone(), mint: mi.clone() }),
        Some(&issuer),
    )?;

    // ------------------------------------------------------------------
    // STEP 4 — NEW EXTENSIONS                                 (TODO, ~25 lines)
    // ------------------------------------------------------------------
    // 4a. PermanentDelegate — anchor-spl has a wrapper:
    //       fn permanent_delegate_initialize(ctx, delegate: &Pubkey)
    //       accounts struct: PermanentDelegateInitialize { token_program_id, mint }
    //     Use args.seizure_authority.
    //
    // 4b. ConfidentialTransferMint — anchor-spl has NO wrapper, so build the
    //     instruction yourself and `invoke` it (this is what the wrappers do inside):
    //       let ix = ct_initialize_mint(
    //           &token_program_id, &mint,
    //           authority: Option<Pubkey>,          // who approves accounts (manual policy)
    //           auto_approve_new_accounts: bool,    // the task says: manual
    //           auditor: Option<PodElGamalPubkey>,  // args.auditor_elgamal_pubkey.map(PodElGamalPubkey::from)
    //       )?;
    //       invoke(&ix, &[mi.clone()])?;
    //
    // 4c. ConfidentialTransferFeeConfig — also no wrapper:
    //       initialize_confidential_transfer_fee_config(
    //           &token_program_id, &mint,
    //           authority: Option<Pubkey>,
    //           withdraw_withheld_authority_elgamal_pubkey: &PodElGamalPubkey,
    //       )?
    //     Convert the [u8; 32] arg with PodElGamalPubkey::from(...).

    // STEP 5 — INITIALIZE THE MINT + METADATA (given; same as v1)
    initialize_mint2(
        CpiContext::new(tp.key(), InitializeMint2 { mint: mi.clone() }),
        base.decimals,
        &issuer,
        Some(&issuer),
    )?;
    token_metadata_initialize(
        CpiContext::new(
            tp.key(),
            TokenMetadataInitialize {
                program_id: tp.clone(),
                metadata: mi.clone(),
                update_authority: ctx.accounts.issuer.to_account_info(),
                mint_authority: ctx.accounts.issuer.to_account_info(),
                mint: mi.clone(),
            },
        ),
        base.name,
        base.symbol,
        base.uri,
    )?;
    Ok(())
}
