# CastPool

Permissionless **binary parimutuel prediction markets** on Solana.

Anyone creates a YES/NO market on a public question with a deadline. Users stake SOL into
the YES or NO pool. When the market resolves, the winning side splits the entire pool
pro-rata to stake. No order book, no AMM curve, no leverage — odds are simply the pool
ratio, and settlement is a single claim transaction. Solana's sub-second finality and
near-zero fees are what make small-stakes pools like this economical.

Built for the **Solana Perps & Prediction Markets Hackathon** (submissions close
8 Dec 2026, 4:00 PM ET). Everything in this repo was built during the hackathon.

## Status

Phase 3 — program implemented and tested locally; front-end wired and live.
Devnet deployment of the program lands as soon as the deployer wallet is funded
(see the demo section below).

- **Program ID (devnet):** `EYXckmeQ76aSpyuYyMxrEMRxxwJYRayHkXRWQSSttDwE` —
  [view on Solana Explorer](https://explorer.solana.com/address/EYXckmeQ76aSpyuYyMxrEMRxxwJYRayHkXRWQSSttDwE?cluster=devnet)
- **Live demo:** https://zynthlabsio.github.io/castpool/ (static front-end in `app/`,
  published from the `gh-pages` branch)

- `program/` — native Rust Solana program (no Anchor): CreateMarket, PlaceBet,
  ResolveMarket, ClaimWinnings. PDAs: Market, Vault, Position. Parimutuel accounting:
  the winning side splits the whole pool pro-rata to stake. Guards: no bets after the
  deadline or after resolution, no claim before resolution, no double-claim, losing-side
  claims rejected, only the market creator can resolve.
- `program/tests/` — LiteSVM end-to-end tests (7 passing): the full demo flow
  (create → opposite bets → resolve → winner claims more than staked) plus every guard
  above.
- `app/` — static web front-end (no build step): list markets, create a market, bet
  YES/NO, resolve, claim. Devnet.

## Development

```sh
cd program
cargo-build-sbf --arch v1   # build target/deploy/castpool.so
cargo test                  # LiteSVM test suite (needs the .so built first)
```

## Demo flow (devnet)

1. Connect a wallet on devnet and fund it from the faucet.
2. Create a market, e.g. "Will SOL close above $200 on Dec 31?"
3. Two wallets stake on opposite sides; the odds bar moves with the pools.
4. After the deadline the market's creator resolves it; winners claim their pro-rata
   share of the total pool.

## Try it yourself

1. Open the live demo: https://zynthlabsio.github.io/castpool/
2. Install [Phantom](https://phantom.app) or [Solflare](https://solflare.com) and switch
   the wallet network to **Devnet**.
3. Fund the wallet with free devnet SOL at https://faucet.solana.com (choose *Devnet*).
4. Connect the wallet on the demo page, create a market, and bet YES or NO. After the
   deadline, the market's creator resolves it and winners claim from the same page —
   every action is a real devnet transaction against the program above.

## Resolution note

In this hackathon build the market creator is the resolver. The production design is
optimistic resolution with a dispute window (and price feeds such as Switchboard/Pyth for
price questions); see the design notes in the repo.

## License

MIT — see [LICENSE](LICENSE).
