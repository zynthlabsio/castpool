// CastPool front-end — phase 1 stub.
// Phase 2: wire @solana/web3.js (devnet) + Wallet Standard connect, then implement
// list/create/bet/resolve/claim against the deployed program ID below.

export const CLUSTER = "devnet";
export const PROGRAM_ID = null; // set after devnet deploy in phase 2

const statusEl = document.getElementById("wallet-status");
document.getElementById("connect-btn")?.addEventListener("click", () => {
  statusEl.textContent = "Wallet wiring lands in phase 2.";
});

console.log("CastPool scaffold loaded", { CLUSTER, PROGRAM_ID });
