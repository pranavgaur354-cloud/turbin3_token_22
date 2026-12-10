pub mod constants;
pub mod error;
pub mod instructions;
pub mod state;

use anchor_lang::prelude::*;

pub use constants::*;
pub use instructions::*;
pub use state::*;

declare_id!("zEArQDET8oquX4oHXf7aRWUxeLtxESsGyiEMFJHHcC7");

#[program]
pub mod turbin3_token_22 {
    use super::*;

    pub fn initialize(ctx: Context<Initialize>) -> Result<()> {
        crate::instructions::initialize::handle_initialize(ctx)
    }

    pub fn increment(ctx: Context<Increment>) -> Result<()> {
        crate::instructions::increment::handle_increment(ctx)
    }

    // ---------------- Token-2022 remittance stablecoin ----------------

    /// Task 1: create the mint with all four extensions + on-mint metadata.
    pub fn create_mint(ctx: Context<CreateMint>, args: CreateMintArgs) -> Result<()> {
        crate::instructions::create_mint::handle_create_mint(ctx, args)
    }

    /// Tasks 2 + 3: fee-aware transfer, reading state via StateWithExtensions.
    pub fn transfer_with_fee(ctx: Context<TransferWithFee>, amount: u64) -> Result<()> {
        crate::instructions::transfer_with_fee::handle_transfer_with_fee(ctx, amount)
    }

    /// Task 4: freeze authority thaws ONE account after KYC clears.
    pub fn thaw_after_kyc(ctx: Context<ThawAfterKyc>) -> Result<()> {
        crate::instructions::thaw_after_kyc::handle_thaw_after_kyc(ctx)
    }

    // ---------------- Part 2: confidential + seizable re-issue ----------------

    /// Task 5: re-issue the mint with PermanentDelegate + confidential transfers (manual approve).
    pub fn create_mint_v2(ctx: Context<CreateMintV2>, args: CreateMintV2Args) -> Result<()> {
        crate::instructions::create_mint_v2::handle_create_mint_v2(ctx, args)
    }
}
