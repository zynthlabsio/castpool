# CastPool — Design (Solana Perps & Prediction Markets Hackathon)

## Product in one paragraph

CastPool is a permissionless **binary parimutuel prediction market** on Solana devnet:
anyone creates a YES/NO market on a public question with a deadline; users stake SOL into
the YES or NO pool; when the market resolves, the winning side splits the **entire** pool
pro-rata to stake. No order book, no AMM curve, no leverage — the simplest market design
that is still a real product: odds are just the pool ratio, settlement is one claim
transaction, and Solana's sub-second finality and ~$0.001 fees are exactly what make
small-stakes pools economical. Wedge chosen (per the rules' own list): *prediction markets —
new market designs + tools for creating markets*.

## Why this shape (fits our tools and the clock)

- **No Anchor, no Solana CLI on this machine** (checked 2026-12-05: Rust 1.97.1 via
  ~/workspace/tools rustup home, Node 24, gh — nothing Solana-specific). A **native Rust
  program** (solana-program + cargo-build-sbf) is dramatically lighter to build and test
  than an Anchor workspace, and the parimutuel design keeps it to ~4 instructions.
- Parimutuel over AMM/order-book: no price curve math, no liquidity provisioning, no
  liquidation engine — the pool split is the whole mechanic, so the demo can be genuinely
  end-to-end inside the deadline.

## On-chain pieces (native Rust program, devnet)

State (PDAs, Borsh-serialized):

- `Market` PDA (seeds: ["market", creator, market_id]) — creator/resolver pubkey, question
  text (short, stored on-chain; longer metadata by hash/URI), end timestamp, state
  (Open / ResolvedYes / ResolvedNo), total YES lamports, total NO lamports.
- `Vault` PDA (seeds: ["vault", market]) — system-account-style PDA holding all staked SOL.
- `Position` PDA (seeds: ["position", market, user]) — user's YES stake, NO stake,
  claimed flag.

Instructions:

1. `CreateMarket(question, end_ts)` — creates Market + Vault; creator is the resolver.
2. `PlaceBet(side, lamports)` — transfers SOL to the Vault, updates pool totals + Position.
   Rejected after end_ts or once resolved.
3. `ResolveMarket(outcome)` — resolver only, after end_ts; freezes the pools.
4. `ClaimWinnings` — after resolution: pays `user_winning_stake × total_pool /
   total_winning_pool` from the Vault, once per position (claimed flag).

Resolution honesty note (goes in the README): for the hackathon demo the market creator is
the resolver; the design doc/readme names the production path (optimistic resolution with a
dispute window, or a Switchboard/Pyth-style feed for price questions). Judges score the
demo; the note shows the design is thought through.

## Front-end pieces (static site, GitHub Pages)

- Plain static app (HTML + ES modules, `@solana/web3.js` via CDN, Wallet Standard for
  Phantom/Solflare connect) — no build step, deploys to GitHub Pages like our other demos.
- Pages/views: market list (read all Market accounts), create-market form, market detail
  (pool bars = live implied odds, bet YES/NO with amount), resolve button (visible to the
  creator wallet), claim button (visible when resolved and unclaimed).
- Cluster: devnet; the page shows a "get devnet SOL" faucet hint for the demo flow.

## Demo flow (what judges will do)

1. Connect wallet on devnet → create market "Will SOL close above $200 on Dec 31?"
2. Wallet A stakes 0.5 SOL on YES; wallet B stakes 0.3 SOL on NO (odds bar moves live).
3. Deadline passes → creator resolves YES.
4. Wallet A claims: receives stake × (0.8 / 0.5) = 0.8 SOL total pool share. Wallet B's
   claim is rejected (losing side). Every step is a real devnet transaction.

## Build schedule (deadline Wed 9 Dec 04:00 WIB; submittable ≥12h early)

- **Sat 5 Dec (evening):** phase 1 — rules, design, repo scaffold. Registration on
  hackathons.solana.com (browser step, see phase-1 report).
- **Sun 6 Dec:** install Agave/Solana CLI prebuilt tarball (timeboxed 1h — includes
  cargo-build-sbf + solana-test-validator); write the program; local tests
  (solana-program-test / LiteSVM) covering create → bet → resolve → claim + edge cases
  (double claim, early resolve, bet after close).
- **Mon 7 Dec:** deploy to devnet; build the front-end against the deployed program ID;
  full demo flow with two wallets; fix what's broken.
- **Mon 8 Dec, by 16:00 WIB (12h before close):** SUBMIT — repo + live demo links in the
  form, description states everything was built during the hackathon.
- **Tue 8 Dec (buffer):** polish README, optional short demo video, final edits before
  Wed 04:00 WIB close.

## Risks / fallbacks

- CLI install fails or is too slow → deploy through Solana Playground in a browser session
  (organizer-recommended, zero local setup) and keep the same program source.
- Low RAM on this VM (~1.2 GB free at check time) → native program only, release profile,
  no Anchor workspace; front-end has no build step at all.
- Devnet faucet limits → Helius free Developer plan (hackathon freebie) + public faucet.
