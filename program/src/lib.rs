//! CastPool — binary parimutuel prediction markets on Solana (native program, no Anchor).
//!
//! Phase 1 scaffold: account layouts, instruction enum, and processor stubs.
//! Instruction logic lands in phase 2 (see DESIGN.md in the hackathon workspace).
//!
//! Accounts (all PDAs):
//! - Market   seeds ["market", creator, market_id]  — question, end_ts, state, pool totals
//! - Vault    seeds ["vault", market]               — holds all staked SOL for a market
//! - Position seeds ["position", market, user]      — user's YES/NO stake + claimed flag

use borsh::{BorshDeserialize, BorshSerialize};
use solana_program::{
    account_info::AccountInfo, entrypoint, entrypoint::ProgramResult, pubkey::Pubkey,
};

/// Market lifecycle state.
#[derive(BorshSerialize, BorshDeserialize, Debug, Clone, PartialEq)]
pub enum MarketState {
    Open,
    ResolvedYes,
    ResolvedNo,
}

/// Market account data.
#[derive(BorshSerialize, BorshDeserialize, Debug, Clone)]
pub struct Market {
    pub creator: Pubkey,
    pub question: String,
    pub end_ts: i64,
    pub state: MarketState,
    pub total_yes: u64,
    pub total_no: u64,
}

/// Position account data (one per user per market).
#[derive(BorshSerialize, BorshDeserialize, Debug, Clone)]
pub struct Position {
    pub market: Pubkey,
    pub user: Pubkey,
    pub yes_amount: u64,
    pub no_amount: u64,
    pub claimed: bool,
}

/// Instruction set. Discriminant = first byte of instruction data.
#[derive(BorshSerialize, BorshDeserialize, Debug, Clone)]
pub enum CastPoolInstruction {
    /// Accounts: [creator (signer, writable), market (writable), vault (writable),
    ///            system_program]
    CreateMarket { question: String, end_ts: i64, market_id: u64 },
    /// Accounts: [user (signer, writable), market (writable), vault (writable),
    ///            position (writable), system_program]
    PlaceBet { side_yes: bool, lamports: u64 },
    /// Accounts: [resolver (signer), market (writable)]
    ResolveMarket { outcome_yes: bool },
    /// Accounts: [user (signer, writable), market (writable), vault (writable),
    ///            position (writable), system_program]
    ClaimWinnings,
}

entrypoint!(process_instruction);

pub fn process_instruction(
    _program_id: &Pubkey,
    _accounts: &[AccountInfo],
    _instruction_data: &[u8],
) -> ProgramResult {
    // Phase 2: deserialize CastPoolInstruction and dispatch to the four processors.
    Ok(())
}
