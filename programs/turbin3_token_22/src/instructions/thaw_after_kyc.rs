//! TASK 4 — "KYC cleared": the freeze authority thaws ONE token account.
//!
//! Read first: LEARNING.md → Module 7 / Task 4.
//! Done when:  cargo test -p turbin3_token_22 --test test_token22 task4   passes.
//!
//! Important: this does NOT change the mint's DefaultAccountState. New accounts
//! must still be born frozen. We only thaw the single account we were given.

#![allow(unused_imports, unused_variables, unreachable_code)] // remove once you've filled in the TODOs

use anchor_lang::prelude::*;
use anchor_spl::token_2022::{
    spl_token_2022::{
        extension::StateWithExtensions,
        state::{Account as TokenAccount, AccountState, Mint},
    },
    thaw_account, ThawAccount, Token2022,
};

use crate::error::ErrorCode;

/// Accounts (given).
#[derive(Accounts)]
pub struct ThawAfterKyc<'info> {
    pub freeze_authority: Signer<'info>,
    /// CHECK: owner is checked; decoded with StateWithExtensions
    #[account(owner = token_program.key())]
    pub mint: UncheckedAccount<'info>,
    /// CHECK: owner is checked; decoded with StateWithExtensions
    #[account(mut, owner = token_program.key())]
    pub token_account: UncheckedAccount<'info>,
    pub token_program: Program<'info, Token2022>,
}

pub fn handle_thaw_after_kyc(ctx: Context<ThawAfterKyc>) -> Result<()> {
    // ------------------------------------------------------------------
    // STEP 1 — VALIDATE                                       (TODO, ~8 lines)
    // ------------------------------------------------------------------
    // Inside this block (so the borrows end before the CPI):
    //   a) Decode the mint. Its freeze_authority is a `COption<Pubkey>`.
    //      Turn it into a normal Option:  let fa: Option<Pubkey> = mint.base.freeze_authority.into();
    //      require! that it equals Some(signer key)     → ErrorCode::InvalidFreezeAuthority
    //   b) Decode the token account and require:
    //        - its .base.mint matches the mint          → ErrorCode::MintMismatch
    //        - its .base.state is AccountState::Frozen  → ErrorCode::AccountNotFrozen
    //
    // Design question for you (put your answer in a comment): should thawing an
    // already-thawed account be an error, or a silent no-op? The tests expect an error. Why
    // might a compliance team prefer that?
    {
        // TODO
    }

    // ------------------------------------------------------------------
    // STEP 2 — THE CPI                                        (TODO, ~8 lines)
    // ------------------------------------------------------------------
    //   fn thaw_account(ctx)
    //   Accounts struct `ThawAccount { account, mint, authority }`.
    //   Note: thaw_account reads the program id from the CpiContext,
    //   so the first argument of CpiContext::new matters here.

    todo!("Task 4: validate, then CPI thaw_account")
}
