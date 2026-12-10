use anchor_lang::prelude::*;

#[error_code]
pub enum ErrorCode {
    #[msg("Only the counter authority can update this counter")]
    Unauthorized,
    #[msg("Counter has reached the maximum value")]
    CounterOverflow,

    // ---- Token-2022 project errors ----
    #[msg("Transfer fee calculation overflowed")]
    FeeCalculationFailed,
    #[msg("Token account does not belong to this mint")]
    MintMismatch,
    #[msg("Token account is frozen (KYC not cleared)")]
    AccountFrozen,
    #[msg("Token account is not frozen")]
    AccountNotFrozen,
    #[msg("Signer is not the mint's freeze authority")]
    InvalidFreezeAuthority,
}
