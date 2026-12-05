//! End-to-end tests for the CastPool program, run against LiteSVM with the
//! compiled SBF binary (target/deploy/castpool.so).

use borsh::{BorshDeserialize, BorshSerialize};
use castpool::{CastPoolInstruction, Market, MarketState, Position};
use litesvm::LiteSVM;
use solana_sdk::{
    clock::Clock,
    instruction::{AccountMeta, Instruction, InstructionError},
    pubkey::Pubkey,
    signature::{Keypair, Signer},
    system_program,
    transaction::{Transaction, TransactionError},
};
use std::path::PathBuf;

const BASE_TS: i64 = 1_700_000_000;
const SOL: u64 = 1_000_000_000;
const FEE: u64 = 5_000; // per signature

fn program_id() -> Pubkey {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/deploy/castpool-keypair.json");
    solana_sdk::signature::read_keypair_file(&path)
        .expect("program keypair")
        .pubkey()
}

fn so_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/deploy/castpool.so")
}

fn set_clock(svm: &mut LiteSVM, unix_timestamp: i64) {
    svm.set_sysvar(&Clock {
        slot: 1,
        epoch_start_timestamp: BASE_TS,
        epoch: 0,
        leader_schedule_epoch: 1,
        unix_timestamp,
    });
}

fn setup() -> (LiteSVM, Pubkey) {
    let pid = program_id();
    let mut svm = LiteSVM::new();
    svm.add_program_from_file(pid, so_path()).expect("load program");
    set_clock(&mut svm, BASE_TS);
    (svm, pid)
}

fn funded(svm: &mut LiteSVM) -> Keypair {
    let kp = Keypair::new();
    svm.airdrop(&kp.pubkey(), 10 * SOL).expect("airdrop");
    kp
}

fn send(
    svm: &mut LiteSVM,
    ix: Instruction,
    payer: &Keypair,
    signers: &[&Keypair],
) -> Result<(), u32> {
    // LiteSVM deduplicates byte-identical transactions (AlreadyProcessed);
    // rotate the blockhash so repeated identical instructions stay distinct.
    svm.expire_blockhash();
    let tx = Transaction::new_signed_with_payer(
        &[ix],
        Some(&payer.pubkey()),
        signers,
        svm.latest_blockhash(),
    );
    match svm.send_transaction(tx) {
        Ok(_) => Ok(()),
        Err(failed) => match failed.err {
            TransactionError::InstructionError(_, InstructionError::Custom(code)) => Err(code),
            other => panic!("unexpected transaction error: {:?}", other),
        },
    }
}

fn market_pda(pid: &Pubkey, creator: &Pubkey, market_id: u64) -> Pubkey {
    Pubkey::find_program_address(
        &[b"market", creator.as_ref(), &market_id.to_le_bytes()],
        pid,
    )
    .0
}

fn vault_pda(pid: &Pubkey, market: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[b"vault", market.as_ref()], pid).0
}

fn position_pda(pid: &Pubkey, market: &Pubkey, user: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[b"position", market.as_ref(), user.as_ref()], pid).0
}

fn ix_create(pid: &Pubkey, creator: &Keypair, market_id: u64, end_ts: i64) -> (Instruction, Pubkey) {
    let market = market_pda(pid, &creator.pubkey(), market_id);
    let vault = vault_pda(pid, &market);
    let data = borsh::to_vec(&CastPoolInstruction::CreateMarket {
        question: "Will SOL close above $200 on Dec 31?".to_string(),
        end_ts,
        market_id,
    })
    .unwrap();
    (
        Instruction {
            program_id: *pid,
            accounts: vec![
                AccountMeta::new(creator.pubkey(), true),
                AccountMeta::new(market, false),
                AccountMeta::new(vault, false),
                AccountMeta::new_readonly(system_program::ID, false),
            ],
            data,
        },
        market,
    )
}

fn ix_bet(
    pid: &Pubkey,
    user: &Keypair,
    market: &Pubkey,
    side_yes: bool,
    lamports: u64,
) -> Instruction {
    let data = borsh::to_vec(&CastPoolInstruction::PlaceBet { side_yes, lamports }).unwrap();
    Instruction {
        program_id: *pid,
        accounts: vec![
            AccountMeta::new(user.pubkey(), true),
            AccountMeta::new(*market, false),
            AccountMeta::new(vault_pda(pid, market), false),
            AccountMeta::new(position_pda(pid, market, &user.pubkey()), false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data,
    }
}

fn ix_resolve(pid: &Pubkey, resolver: &Keypair, market: &Pubkey, outcome_yes: bool) -> Instruction {
    let data = borsh::to_vec(&CastPoolInstruction::ResolveMarket { outcome_yes }).unwrap();
    Instruction {
        program_id: *pid,
        accounts: vec![
            AccountMeta::new_readonly(resolver.pubkey(), true),
            AccountMeta::new(*market, false),
        ],
        data,
    }
}

fn ix_claim(pid: &Pubkey, user: &Keypair, market: &Pubkey) -> Instruction {
    let data = borsh::to_vec(&CastPoolInstruction::ClaimWinnings).unwrap();
    Instruction {
        program_id: *pid,
        accounts: vec![
            AccountMeta::new(user.pubkey(), true),
            AccountMeta::new(*market, false),
            AccountMeta::new(vault_pda(pid, market), false),
            AccountMeta::new(position_pda(pid, market, &user.pubkey()), false),
        ],
        data,
    }
}

fn get_market(svm: &LiteSVM, market: &Pubkey) -> Market {
    let acct = svm.get_account(market).expect("market account");
    Market::deserialize(&mut &acct.data[..]).expect("decode market")
}

fn get_position(svm: &LiteSVM, pid: &Pubkey, market: &Pubkey, user: &Pubkey) -> Position {
    let acct = svm
        .get_account(&position_pda(pid, market, user))
        .expect("position account");
    Position::deserialize(&mut &acct.data[..]).expect("decode position")
}

/// Create a market ending at BASE_TS + 3600 and return (creator, market).
fn make_market(svm: &mut LiteSVM, pid: &Pubkey) -> (Keypair, Pubkey) {
    let creator = funded(svm);
    let (ix, market) = ix_create(pid, &creator, 1, BASE_TS + 3600);
    send(svm, ix, &creator, &[&creator]).expect("create market");
    (creator, market)
}

// ---------------------------------------------------------------------------
// 1. Full demo flow
// ---------------------------------------------------------------------------

#[test]
fn full_demo_flow() {
    let (mut svm, pid) = setup();
    let (creator, market) = make_market(&mut svm, &pid);
    let alice = funded(&mut svm); // YES bettor
    let bob = funded(&mut svm); // NO bettor

    // Alice stakes 0.5 SOL on YES, Bob stakes 0.3 SOL on NO.
    send(&mut svm, ix_bet(&pid, &alice, &market, true, SOL / 2), &alice, &[&alice])
        .expect("alice bet");
    send(&mut svm, ix_bet(&pid, &bob, &market, false, 3 * SOL / 10), &bob, &[&bob])
        .expect("bob bet");

    let m = get_market(&svm, &market);
    assert_eq!(m.total_yes, SOL / 2);
    assert_eq!(m.total_no, 3 * SOL / 10);
    assert_eq!(m.state, MarketState::Open);
    assert_eq!(svm.get_balance(&vault_pda(&pid, &market)).unwrap(), {
        // stakes + vault rent-exempt deposit (890_880 for a 0-byte account)
        SOL / 2 + 3 * SOL / 10 + 890_880
    });

    // Deadline passes; creator resolves YES.
    set_clock(&mut svm, BASE_TS + 3601);
    send(&mut svm, ix_resolve(&pid, &creator, &market, true), &creator, &[&creator])
        .expect("resolve");
    assert_eq!(get_market(&svm, &market).state, MarketState::ResolvedYes);

    // Alice claims: 0.5 * (0.8 / 0.5) = 0.8 SOL — more than her 0.5 stake.
    let before = svm.get_balance(&alice.pubkey()).unwrap();
    send(&mut svm, ix_claim(&pid, &alice, &market), &alice, &[&alice]).expect("alice claim");
    let after = svm.get_balance(&alice.pubkey()).unwrap();
    assert_eq!(after - before, 8 * SOL / 10 - FEE, "winner payout minus fee");

    let pos = get_position(&svm, &pid, &market, &alice.pubkey());
    assert!(pos.claimed);
    assert_eq!(pos.yes_amount, SOL / 2);
}

// ---------------------------------------------------------------------------
// 2. Edge cases
// ---------------------------------------------------------------------------

#[test]
fn bet_after_close_rejected() {
    let (mut svm, pid) = setup();
    let (creator, market) = make_market(&mut svm, &pid);
    let alice = funded(&mut svm);
    send(&mut svm, ix_bet(&pid, &alice, &market, true, SOL / 10), &alice, &[&alice])
        .expect("bet while open");

    // After the deadline (still unresolved): Custom(2) MarketClosed.
    set_clock(&mut svm, BASE_TS + 3601);
    let err = send(&mut svm, ix_bet(&pid, &alice, &market, true, SOL / 10), &alice, &[&alice])
        .unwrap_err();
    assert_eq!(err, 2, "bet after deadline");

    // After resolution: also Custom(2).
    send(&mut svm, ix_resolve(&pid, &creator, &market, true), &creator, &[&creator])
        .expect("resolve");
    let err = send(&mut svm, ix_bet(&pid, &alice, &market, false, SOL / 10), &alice, &[&alice])
        .unwrap_err();
    assert_eq!(err, 2, "bet after resolution");
}

#[test]
fn claim_before_resolution_rejected() {
    let (mut svm, pid) = setup();
    let (_creator, market) = make_market(&mut svm, &pid);
    let alice = funded(&mut svm);
    send(&mut svm, ix_bet(&pid, &alice, &market, true, SOL / 10), &alice, &[&alice])
        .expect("bet");
    let err = send(&mut svm, ix_claim(&pid, &alice, &market), &alice, &[&alice]).unwrap_err();
    assert_eq!(err, 3, "MarketNotResolved");
}

#[test]
fn double_claim_rejected() {
    let (mut svm, pid) = setup();
    let (creator, market) = make_market(&mut svm, &pid);
    let alice = funded(&mut svm);
    let bob = funded(&mut svm);
    send(&mut svm, ix_bet(&pid, &alice, &market, true, SOL / 2), &alice, &[&alice]).unwrap();
    send(&mut svm, ix_bet(&pid, &bob, &market, false, SOL / 4), &bob, &[&bob]).unwrap();
    set_clock(&mut svm, BASE_TS + 3601);
    send(&mut svm, ix_resolve(&pid, &creator, &market, true), &creator, &[&creator]).unwrap();
    send(&mut svm, ix_claim(&pid, &alice, &market), &alice, &[&alice]).expect("first claim");
    let err = send(&mut svm, ix_claim(&pid, &alice, &market), &alice, &[&alice]).unwrap_err();
    assert_eq!(err, 4, "AlreadyClaimed");
}

#[test]
fn loser_claim_rejected() {
    let (mut svm, pid) = setup();
    let (creator, market) = make_market(&mut svm, &pid);
    let alice = funded(&mut svm);
    let bob = funded(&mut svm);
    send(&mut svm, ix_bet(&pid, &alice, &market, true, SOL / 2), &alice, &[&alice]).unwrap();
    send(&mut svm, ix_bet(&pid, &bob, &market, false, SOL / 4), &bob, &[&bob]).unwrap();
    set_clock(&mut svm, BASE_TS + 3601);
    send(&mut svm, ix_resolve(&pid, &creator, &market, true), &creator, &[&creator]).unwrap();
    // Bob backed NO, market resolved YES: Custom(5) NoWinningStake.
    let err = send(&mut svm, ix_claim(&pid, &bob, &market), &bob, &[&bob]).unwrap_err();
    assert_eq!(err, 5, "NoWinningStake");
}

#[test]
fn non_creator_resolve_rejected() {
    let (mut svm, pid) = setup();
    let (_creator, market) = make_market(&mut svm, &pid);
    let mallory = funded(&mut svm);
    set_clock(&mut svm, BASE_TS + 3601);
    let err = send(&mut svm, ix_resolve(&pid, &mallory, &market, true), &mallory, &[&mallory])
        .unwrap_err();
    assert_eq!(err, 6, "UnauthorizedResolver");
}

#[test]
fn resolve_before_end_rejected() {
    let (mut svm, pid) = setup();
    let (creator, market) = make_market(&mut svm, &pid);
    // Clock still at BASE_TS < end_ts: Custom(7) MarketNotEnded.
    let err = send(&mut svm, ix_resolve(&pid, &creator, &market, true), &creator, &[&creator])
        .unwrap_err();
    assert_eq!(err, 7, "MarketNotEnded");
}
