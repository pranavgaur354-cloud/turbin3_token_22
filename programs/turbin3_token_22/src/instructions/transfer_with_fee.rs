//! TASKS 2 + 3 — Transfer with a fee, reading state only through StateWithExtensions.
//!
//! Read first: LEARNING.md → Module 6 (reading state) and Module 7 / Task 2.
//! Done when:  cargo test -p turbin3_token_22 --test test_token22 task2   passes.

#![allow(unused_imports, unused_variables, unreachable_code)] // remove once you've filled in the TODOs

use anchor_lang::prelude::*;
use anchor_spl::{
    token_2022::{
        spl_token_2022::{
            extension::{
                transfer_fee::TransferFeeConfig, BaseStateWithExtensions, StateWithExtensions,
            },
            state::{Account as TokenAccount, AccountState, Mint},
        },
        Token2022,
    },
    token_2022_extensions::{transfer_checked_with_fee, TransferCheckedWithFee},
};

use crate::error::ErrorCode;

/// Accounts (given).
///
/// We use `UncheckedAccount` + an `owner` constraint on purpose, NOT Anchor's
/// `InterfaceAccount<Mint>`. That way YOU do the decoding with StateWithExtensions
/// (Task 3) and nothing is hidden from you.
#[derive(Accounts)]
pub struct TransferWithFee<'info> {
    /// Owner of the source token account.
    pub sender: Signer<'info>,
    /// CHECK: owner is checked to be Token-2022; the bytes are decoded with StateWithExtensions.
    #[account(owner = token_program.key())]
    pub mint: UncheckedAccount<'info>,
    /// CHECK: owner is checked; the bytes are decoded with StateWithExtensions.
    #[account(mut, owner = token_program.key())]
    pub source: UncheckedAccount<'info>,
    /// CHECK: owner is checked; Token-2022 validates the rest during the CPI.
    #[account(mut, owner = token_program.key())]
    pub destination: UncheckedAccount<'info>,
    pub token_program: Program<'info, Token2022>,
}

pub fn handle_transfer_with_fee(ctx: Context<TransferWithFee>, amount: u64) -> Result<()> {
    // ------------------------------------------------------------------
    // STEP 1 — READ THE MINT, WORK OUT decimals AND fee       (TODO, ~8 lines)
    // ------------------------------------------------------------------
    // Fill in the block below. It must evaluate to the tuple (decimals, fee).
    //
    //   a) Borrow the mint's bytes:          ctx.accounts.mint.try_borrow_data()?
    //   b) Decode them:                      StateWithExtensions::<Mint>::unpack(&bytes)?
    //   c) Get the fee extension:            state.get_extension::<TransferFeeConfig>()?
    //   d) Get the current epoch:            Clock::get()?.epoch
    //   e) Calculate the fee:                fee_config.calculate_epoch_fee(epoch, amount)
    //                                        → returns Option<u64>; turn None into
    //                                          ErrorCode::FeeCalculationFailed with .ok_or(...)?
    //   f) decimals live on the base mint:   state.base.decimals
    //
    // Why the extra { } block? The borrow from (a) ends at the closing brace.
    // See LEARNING.md "Borrows must end before a CPI".
    let (decimals, fee): (u8, u64) = {
        todo!("STEP 1: read the mint")
    };

    // ------------------------------------------------------------------
    // STEP 2 — CHECK THE SOURCE ACCOUNT                       (TODO, ~5 lines)
    // ------------------------------------------------------------------
    // Decode `source` with StateWithExtensions::<TokenAccount>, then:
    //   - require_keys_eq!(src.base.mint, ctx.accounts.mint.key(), ErrorCode::MintMismatch);
    //   - require! that src.base.state is not AccountState::Frozen   → ErrorCode::AccountFrozen
    // (Token-2022 would reject these too — checking first gives callers a clearer error.)
    {
        // TODO
    }

    // ------------------------------------------------------------------
    // STEP 3 — THE CPI                                        (TODO, ~15 lines)
    // ------------------------------------------------------------------
    //   fn transfer_checked_with_fee(ctx, amount: u64, decimals: u8, fee: u64)
    //   Accounts struct `TransferCheckedWithFee` has 5 fields:
    //     token_program_id, source, mint, destination, authority
    //   Use CpiContext::new(program_id, accounts). Copy the shape of
    //   transfer_fee_initialize in create_mint.rs.

    msg!("transferred {} (fee {})", amount, fee);
    Ok(())
}
