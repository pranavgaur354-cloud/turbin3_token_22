//! Extension challenge — the "agent / automation" pattern.
//!
//! A user `Approve`s a PDA owned by this program as the DELEGATE of their token
//! account (with an allowance). An off-chain bot (the `operator`) then calls
//! `execute_transfer`; the program signs for the PDA and CPIs into Token-2022.
//!
//! `transfer_as_owner` exists only to show what CPI Guard blocks: a CPI where
//! the OWNER is the authority.

#![allow(unreachable_code, unused_variables)] // remove once execute_transfer is done

use anchor_lang::prelude::*;
use anchor_spl::{
    token_2022::{
        spl_token_2022::{
            extension::{transfer_fee::TransferFeeConfig, BaseStateWithExtensions, StateWithExtensions},
            state::Mint,
        },
        Token2022,
    },
    token_2022_extensions::{transfer_checked_with_fee, TransferCheckedWithFee},
};

declare_id!("GC8Sox9TVzqEmtmjb1WHQGJw4FbbYayzGY4vv35TpUj8");

pub const AGENT_SEED: &[u8] = b"agent";

#[program]
pub mod agent {
    use super::*;

    /// Delegated path: the PDA (the approved delegate) is the transfer authority.
    pub fn execute_transfer(ctx: Context<ExecuteTransfer>, amount: u64) -> Result<()> {
        let (decimals, fee) = read_fee(&ctx.accounts.mint, amount)?;

        // ---- YOUR CODE (extension challenge) ------------------------ (~20 lines)
        // The PDA `agent_authority` is the approved DELEGATE. A PDA has no private key,
        // so the program "signs" for it by passing its seeds to the CPI:
        //
        //   let owner = ctx.accounts.owner.key();
        //   let operator = ctx.accounts.operator.key();
        //   let seeds: &[&[u8]] = &[AGENT_SEED, owner.as_ref(), operator.as_ref(), &[ctx.bumps.agent_authority]];
        //
        // Then copy `transfer_as_owner` below, with two changes:
        //   - CpiContext::new  →  CpiContext::new_with_signer(program_id, accounts, &[seeds])
        //   - authority: the owner  →  the agent_authority PDA
        //
        // Then run the test and answer in FINDING.md: why does CPI Guard block
        // transfer_as_owner but not this?
        todo!("extension challenge: delegated transfer")
    }

    /// Owner path through a CPI: this is exactly what CPI Guard forbids.
    pub fn transfer_as_owner(ctx: Context<TransferAsOwner>, amount: u64) -> Result<()> {
        let (decimals, fee) = read_fee(&ctx.accounts.mint, amount)?;
        transfer_checked_with_fee(
            CpiContext::new(
                ctx.accounts.token_program.key(),
                TransferCheckedWithFee {
                    token_program_id: ctx.accounts.token_program.to_account_info(),
                    source: ctx.accounts.source.to_account_info(),
                    mint: ctx.accounts.mint.to_account_info(),
                    destination: ctx.accounts.destination.to_account_info(),
                    authority: ctx.accounts.owner.to_account_info(),
                },
            ),
            amount,
            decimals,
            fee,
        )
    }
}

fn read_fee(mint: &UncheckedAccount, amount: u64) -> Result<(u8, u64)> {
    let data = mint.try_borrow_data()?;
    let state = StateWithExtensions::<Mint>::unpack(&data)?;
    let fee = state
        .get_extension::<TransferFeeConfig>()
        .ok()
        .and_then(|cfg| cfg.calculate_epoch_fee(Clock::get().ok()?.epoch, amount))
        .unwrap_or(0);
    Ok((state.base.decimals, fee))
}

#[derive(Accounts)]
pub struct ExecuteTransfer<'info> {
    /// The automation bot allowed to drive this delegation.
    pub operator: Signer<'info>,
    /// CHECK: only used as a PDA seed (the token account owner who approved the agent).
    pub owner: UncheckedAccount<'info>,
    /// CHECK: PDA signer; Token-2022 checks it is the account's delegate.
    #[account(seeds = [AGENT_SEED, owner.key().as_ref(), operator.key().as_ref()], bump)]
    pub agent_authority: UncheckedAccount<'info>,
    /// CHECK: owner-checked; Token-2022 validates the rest.
    #[account(owner = token_program.key())]
    pub mint: UncheckedAccount<'info>,
    /// CHECK: owner-checked; Token-2022 validates the rest.
    #[account(mut, owner = token_program.key())]
    pub source: UncheckedAccount<'info>,
    /// CHECK: owner-checked; Token-2022 validates the rest.
    #[account(mut, owner = token_program.key())]
    pub destination: UncheckedAccount<'info>,
    pub token_program: Program<'info, Token2022>,
}

#[derive(Accounts)]
pub struct TransferAsOwner<'info> {
    pub owner: Signer<'info>,
    /// CHECK: owner-checked
    #[account(owner = token_program.key())]
    pub mint: UncheckedAccount<'info>,
    /// CHECK: owner-checked
    #[account(mut, owner = token_program.key())]
    pub source: UncheckedAccount<'info>,
    /// CHECK: owner-checked
    #[account(mut, owner = token_program.key())]
    pub destination: UncheckedAccount<'info>,
    pub token_program: Program<'info, Token2022>,
}
