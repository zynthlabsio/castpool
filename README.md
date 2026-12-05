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

Phase 1 — scaffold. Program + front-end land per the schedule in
[DESIGN.md](https://github.com/zynthlabsio/castpool) (repo copy in `docs/` once published).

- `program/` — native Rust Solana program (no Anchor): CreateMarket, PlaceBet,
  ResolveMarket, ClaimWinnings. PDAs: Market, Vault, Position.
- `app/` — static web front-end (no build step): list markets, create a market, bet
  YES/NO, resolve, claim. Devnet.

## Demo flow (devnet)

1. Connect a wallet on devnet and fund it from the faucet.
2. Create a market, e.g. "Will SOL close above $200 on Dec 31?"
3. Two wallets stake on opposite sides; the odds bar moves with the pools.
4. After the deadline the market's creator resolves it; winners claim their pro-rata
   share of the total pool.

## Resolution note

In this hackathon build the market creator is the resolver. The production design is
optimistic resolution with a dispute window (and price feeds such as Switchboard/Pyth for
price questions); see the design notes in the repo.

## License

MIT — see [LICENSE](LICENSE).
