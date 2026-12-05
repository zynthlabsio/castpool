//! CastPool — binary parimutuel prediction markets on Solana (native program, no Anchor).
//!
//! Anyone creates a YES/NO market on a public question with a deadline. Users stake SOL
//! into the YES or NO pool. After the deadline the market's creator resolves it; the
//! winning side splits the entire pool pro-rata to stake.
//!
//! Accounts (all PDAs):
//! - Market   seeds ["market", creator, market_id]  — question, end_ts, state, pool totals
//! - Vault    seeds ["vault", market]               — program-owned, holds all staked SOL
//! - Position seeds ["position", market, user]      — user's YES/NO stake + claimed flag
//!
//! Resolution note: in this hackathon build the market creator is the resolver (demo
//! rule). The production path is optimistic resolution with a dispute window, or a
//! price feed (Switchboard/Pyth) for price questions — see the repo README/DESIGN.

use borsh::{BorshDeserialize, BorshSerialize};
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    clock::Clock,
    entrypoint,
    entrypoint::ProgramResult,
    msg,
    program::{invoke, invoke_signed},
    program_error::ProgramError,
    pubkey::Pubkey,
    rent::Rent,
    system_instruction, system_program,
    sysvar::Sysvar,
};

/// Max question length in bytes (kept short on-chain; longer metadata belongs off-chain).
pub const MAX_QUESTION_LEN: usize = 128;
/// Allocated size of a Market account (fixed headroom over the Borsh layout).
pub const MARKET_SPACE: usize = 256;
/// Allocated size of a Position account.
pub const POSITION_SPACE: usize = 96;

/// Custom program errors (returned as `ProgramError::Custom`).
#[derive(Debug, Clone, PartialEq)]
pub enum CastPoolError {
    /// Instruction data did not decode.
    InvalidInstruction = 0,
    /// Account is already initialized.
    AlreadyInitialized = 1,
    /// Bet placed after the market closed (deadline passed or already resolved).
    MarketClosed = 2,
    /// Claim attempted before the market was resolved.
    MarketNotResolved = 3,
    /// Position already claimed its winnings.
    AlreadyClaimed = 4,
    /// Claimant has no stake on the winning side (losing side or never bet).
    NoWinningStake = 5,
    /// Resolve attempted by someone other than the market creator.
    UnauthorizedResolver = 6,
    /// Resolve attempted before the market deadline.
    MarketNotEnded = 7,
    /// Passed account does not match the expected PDA.
    InvalidPda = 8,
    /// Question exceeds MAX_QUESTION_LEN bytes.
    QuestionTooLong = 9,
    /// Market end timestamp is not in the future.
    EndInPast = 10,
    /// Account is not owned by the expected program.
    InvalidAccountOwner = 11,
    /// Bet of zero lamports.
    ZeroAmount = 12,
    /// Arithmetic overflow.
    Overflow = 13,
    /// Market is already resolved.
    AlreadyResolved = 14,
}

impl From<CastPoolError> for ProgramError {
    fn from(e: CastPoolError) -> Self {
        ProgramError::Custom(e as u32)
    }
}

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

/// Instruction set. Discriminant = first byte of instruction data (Borsh enum).
#[derive(BorshSerialize, BorshDeserialize, Debug, Clone)]
pub enum CastPoolInstruction {
    /// Create a market. The creator becomes the resolver.
    /// Accounts: [creator (signer, writable), market (writable), vault (writable),
    ///            system_program]
    CreateMarket {
        question: String,
        end_ts: i64,
        market_id: u64,
    },
    /// Stake SOL on YES or NO. Creates the caller's Position PDA on first use.
    /// Accounts: [user (signer, writable), market (writable), vault (writable),
    ///            position (writable), system_program]
    PlaceBet { side_yes: bool, lamports: u64 },
    /// Resolve a market after its deadline. Creator (resolver) only.
    /// Accounts: [resolver (signer), market (writable)]
    ResolveMarket { outcome_yes: bool },
    /// Claim a pro-rata share of the whole pool for a winning position. Once only.
    /// Accounts: [user (signer, writable), market (writable), vault (writable),
    ///            position (writable)]
    ClaimWinnings,
}

#[cfg(not(feature = "no-entrypoint"))]
entrypoint!(process_instruction);

pub fn process_instruction(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    instruction_data: &[u8],
) -> ProgramResult {
    let instruction = CastPoolInstruction::try_from_slice(instruction_data)
        .map_err(|_| CastPoolError::InvalidInstruction)?;
    match instruction {
        CastPoolInstruction::CreateMarket {
            question,
            end_ts,
            market_id,
        } => process_create_market(program_id, accounts, question, end_ts, market_id),
        CastPoolInstruction::PlaceBet { side_yes, lamports } => {
            process_place_bet(program_id, accounts, side_yes, lamports)
        }
        CastPoolInstruction::ResolveMarket { outcome_yes } => {
            process_resolve_market(program_id, accounts, outcome_yes)
        }
        CastPoolInstruction::ClaimWinnings => process_claim_winnings(program_id, accounts),
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn check_pda(
    account: &AccountInfo,
    seeds: &[&[u8]],
    program_id: &Pubkey,
) -> Result<u8, ProgramError> {
    let (expected, bump) = Pubkey::find_program_address(seeds, program_id);
    if expected != *account.key {
        msg!("Invalid PDA: expected {}", expected);
        return Err(CastPoolError::InvalidPda.into());
    }
    Ok(bump)
}

fn check_program_owned(account: &AccountInfo, program_id: &Pubkey) -> Result<(), ProgramError> {
    if account.owner != program_id {
        return Err(CastPoolError::InvalidAccountOwner.into());
    }
    Ok(())
}

fn check_fresh(account: &AccountInfo) -> Result<(), ProgramError> {
    if account.owner != &system_program::ID || !account.data_is_empty() || account.lamports() > 0 {
        return Err(CastPoolError::AlreadyInitialized.into());
    }
    Ok(())
}

fn load_market(account: &AccountInfo) -> Result<Market, ProgramError> {
    let data = account.try_borrow_data()?;
    Market::deserialize(&mut &data[..]).map_err(|_| ProgramError::InvalidAccountData)
}

fn store_market(account: &AccountInfo, market: &Market) -> ProgramResult {
    let mut data = account.try_borrow_mut_data()?;
    let mut out = &mut data[..];
    market
        .serialize(&mut out)
        .map_err(|_| ProgramError::AccountDataTooSmall)?;
    Ok(())
}

fn load_position(account: &AccountInfo) -> Result<Position, ProgramError> {
    let data = account.try_borrow_data()?;
    Position::deserialize(&mut &data[..]).map_err(|_| ProgramError::InvalidAccountData)
}

fn store_position(account: &AccountInfo, position: &Position) -> ProgramResult {
    let mut data = account.try_borrow_mut_data()?;
    let mut out = &mut data[..];
    position
        .serialize(&mut out)
        .map_err(|_| ProgramError::AccountDataTooSmall)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// CreateMarket
// ---------------------------------------------------------------------------

fn process_create_market(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    question: String,
    end_ts: i64,
    market_id: u64,
) -> ProgramResult {
    let account_info_iter = &mut accounts.iter();
    let creator = next_account_info(account_info_iter)?;
    let market_account = next_account_info(account_info_iter)?;
    let vault_account = next_account_info(account_info_iter)?;
    let system_program_info = next_account_info(account_info_iter)?;

    if !creator.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if question.len() > MAX_QUESTION_LEN {
        return Err(CastPoolError::QuestionTooLong.into());
    }
    let now = Clock::get()?.unix_timestamp;
    if end_ts <= now {
        return Err(CastPoolError::EndInPast.into());
    }

    // Market PDA: ["market", creator, market_id]
    let market_id_bytes = market_id.to_le_bytes();
    let market_seeds: &[&[u8]] = &[b"market", creator.key.as_ref(), &market_id_bytes];
    let market_bump = check_pda(market_account, market_seeds, program_id)?;
    check_fresh(market_account)?;

    // Vault PDA: ["vault", market]
    let vault_seeds: &[&[u8]] = &[b"vault", market_account.key.as_ref()];
    let vault_bump = check_pda(vault_account, vault_seeds, program_id)?;
    check_fresh(vault_account)?;

    let rent = Rent::get()?;

    // Create the Market account (owned by this program).
    let market_signer_seeds: &[&[u8]] = &[
        b"market",
        creator.key.as_ref(),
        &market_id_bytes,
        &[market_bump],
    ];
    invoke_signed(
        &system_instruction::create_account(
            creator.key,
            market_account.key,
            rent.minimum_balance(MARKET_SPACE),
            MARKET_SPACE as u64,
            program_id,
        ),
        &[
            creator.clone(),
            market_account.clone(),
            system_program_info.clone(),
        ],
        &[market_signer_seeds],
    )?;

    // Create the Vault account (owned by this program, zero data — just holds SOL).
    let vault_signer_seeds: &[&[u8]] = &[b"vault", market_account.key.as_ref(), &[vault_bump]];
    invoke_signed(
        &system_instruction::create_account(
            creator.key,
            vault_account.key,
            rent.minimum_balance(0),
            0,
            program_id,
        ),
        &[
            creator.clone(),
            vault_account.clone(),
            system_program_info.clone(),
        ],
        &[vault_signer_seeds],
    )?;

    let market = Market {
        creator: *creator.key,
        question,
        end_ts,
        state: MarketState::Open,
        total_yes: 0,
        total_no: 0,
    };
    store_market(market_account, &market)?;
    msg!("CastPool: market created, ends at {}", end_ts);
    Ok(())
}

// ---------------------------------------------------------------------------
// PlaceBet
// ---------------------------------------------------------------------------

fn process_place_bet(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    side_yes: bool,
    lamports: u64,
) -> ProgramResult {
    let account_info_iter = &mut accounts.iter();
    let user = next_account_info(account_info_iter)?;
    let market_account = next_account_info(account_info_iter)?;
    let vault_account = next_account_info(account_info_iter)?;
    let position_account = next_account_info(account_info_iter)?;
    let system_program_info = next_account_info(account_info_iter)?;

    if !user.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if lamports == 0 {
        return Err(CastPoolError::ZeroAmount.into());
    }
    check_program_owned(market_account, program_id)?;
    check_pda(
        vault_account,
        &[b"vault", market_account.key.as_ref()],
        program_id,
    )?;
    check_program_owned(vault_account, program_id)?;
    let position_bump = check_pda(
        position_account,
        &[b"position", market_account.key.as_ref(), user.key.as_ref()],
        program_id,
    )?;

    let mut market = load_market(market_account)?;
    let now = Clock::get()?.unix_timestamp;
    if market.state != MarketState::Open || now >= market.end_ts {
        msg!("CastPool: bet rejected, market closed");
        return Err(CastPoolError::MarketClosed.into());
    }

    // Create the Position account on first use.
    let mut position = if position_account.owner == &system_program::ID
        && position_account.data_is_empty()
        && position_account.lamports() == 0
    {
        let rent = Rent::get()?;
        let position_signer_seeds: &[&[u8]] = &[
            b"position",
            market_account.key.as_ref(),
            user.key.as_ref(),
            &[position_bump],
        ];
        invoke_signed(
            &system_instruction::create_account(
                user.key,
                position_account.key,
                rent.minimum_balance(POSITION_SPACE),
                POSITION_SPACE as u64,
                program_id,
            ),
            &[
                user.clone(),
                position_account.clone(),
                system_program_info.clone(),
            ],
            &[position_signer_seeds],
        )?;
        Position {
            market: *market_account.key,
            user: *user.key,
            yes_amount: 0,
            no_amount: 0,
            claimed: false,
        }
    } else {
        check_program_owned(position_account, program_id)?;
        load_position(position_account)?
    };

    // Move the stake into the vault.
    invoke(
        &system_instruction::transfer(user.key, vault_account.key, lamports),
        &[
            user.clone(),
            vault_account.clone(),
            system_program_info.clone(),
        ],
    )?;

    // Update accounting.
    if side_yes {
        position.yes_amount = position
            .yes_amount
            .checked_add(lamports)
            .ok_or(CastPoolError::Overflow)?;
        market.total_yes = market
            .total_yes
            .checked_add(lamports)
            .ok_or(CastPoolError::Overflow)?;
    } else {
        position.no_amount = position
            .no_amount
            .checked_add(lamports)
            .ok_or(CastPoolError::Overflow)?;
        market.total_no = market
            .total_no
            .checked_add(lamports)
            .ok_or(CastPoolError::Overflow)?;
    }
    store_position(position_account, &position)?;
    store_market(market_account, &market)?;
    msg!(
        "CastPool: bet {} lamports on {}",
        lamports,
        if side_yes { "YES" } else { "NO" }
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// ResolveMarket
// ---------------------------------------------------------------------------

fn process_resolve_market(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    outcome_yes: bool,
) -> ProgramResult {
    let account_info_iter = &mut accounts.iter();
    let resolver = next_account_info(account_info_iter)?;
    let market_account = next_account_info(account_info_iter)?;

    if !resolver.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    check_program_owned(market_account, program_id)?;

    let mut market = load_market(market_account)?;
    if market.state != MarketState::Open {
        return Err(CastPoolError::AlreadyResolved.into());
    }
    if *resolver.key != market.creator {
        return Err(CastPoolError::UnauthorizedResolver.into());
    }
    let now = Clock::get()?.unix_timestamp;
    if now < market.end_ts {
        return Err(CastPoolError::MarketNotEnded.into());
    }

    market.state = if outcome_yes {
        MarketState::ResolvedYes
    } else {
        MarketState::ResolvedNo
    };
    store_market(market_account, &market)?;
    msg!(
        "CastPool: market resolved {}",
        if outcome_yes { "YES" } else { "NO" }
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// ClaimWinnings
// ---------------------------------------------------------------------------

fn process_claim_winnings(program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let account_info_iter = &mut accounts.iter();
    let user = next_account_info(account_info_iter)?;
    let market_account = next_account_info(account_info_iter)?;
    let vault_account = next_account_info(account_info_iter)?;
    let position_account = next_account_info(account_info_iter)?;

    if !user.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    check_program_owned(market_account, program_id)?;
    check_pda(
        vault_account,
        &[b"vault", market_account.key.as_ref()],
        program_id,
    )?;
    check_program_owned(vault_account, program_id)?;
    check_pda(
        position_account,
        &[b"position", market_account.key.as_ref(), user.key.as_ref()],
        program_id,
    )?;
    check_program_owned(position_account, program_id)?;

    let market = load_market(market_account)?;
    let winning_yes = match market.state {
        MarketState::Open => return Err(CastPoolError::MarketNotResolved.into()),
        MarketState::ResolvedYes => true,
        MarketState::ResolvedNo => false,
    };

    let mut position = load_position(position_account)?;
    if position.claimed {
        return Err(CastPoolError::AlreadyClaimed.into());
    }
    let winning_stake = if winning_yes {
        position.yes_amount
    } else {
        position.no_amount
    };
    if winning_stake == 0 {
        msg!("CastPool: claim rejected, no winning stake");
        return Err(CastPoolError::NoWinningStake.into());
    }
    let total_pool = (market.total_yes as u128)
        .checked_add(market.total_no as u128)
        .ok_or(CastPoolError::Overflow)?;
    let total_winning = if winning_yes {
        market.total_yes as u128
    } else {
        market.total_no as u128
    };
    // winning_stake > 0 implies total_winning >= winning_stake > 0, so no div-by-zero.
    let payout = (winning_stake as u128)
        .checked_mul(total_pool)
        .ok_or(CastPoolError::Overflow)?
        / total_winning;
    let payout = u64::try_from(payout).map_err(|_| CastPoolError::Overflow)?;
    if payout > vault_account.lamports() {
        return Err(CastPoolError::Overflow.into());
    }

    // Effects before interaction: mark claimed first, then pay out of the vault.
    // The vault is owned by this program, so its lamports move by direct debit.
    position.claimed = true;
    store_position(position_account, &position)?;

    **vault_account.try_borrow_mut_lamports()? -= payout;
    **user.try_borrow_mut_lamports()? += payout;
    msg!("CastPool: claimed {} lamports", payout);
    Ok(())
}
