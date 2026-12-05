// CastPool front-end — static site, no build step.
// Talks to the CastPool native program on Solana devnet via @solana/web3.js
// (loaded as a global from CDN) and connects wallets through the Wallet
// Standard (Phantom, Solflare, Backpack, …) with a legacy injected-provider
// fallback (window.solana / window.solflare).
"use strict";

/* ------------------------------------------------------------------ */
/* Config                                                              */
/* ------------------------------------------------------------------ */

const CLUSTER = "devnet";
const RPC_ENDPOINT = "https://api.devnet.solana.com";
const PROGRAM_ID_STR = "EYXckmeQ76aSpyuYyMxrEMRxxwJYRayHkXRWQSSttDwE";
const EXPLORER_BASE = "https://explorer.solana.com";
const MARKET_SPACE = 256; // must match MARKET_SPACE in the program

const { Connection, PublicKey, Transaction, TransactionInstruction, SystemProgram } =
  window.solanaWeb3;
const PROGRAM_ID = new PublicKey(PROGRAM_ID_STR);
const connection = new Connection(RPC_ENDPOINT, "confirmed");

/* ------------------------------------------------------------------ */
/* Small helpers                                                       */
/* ------------------------------------------------------------------ */

const $ = (id) => document.getElementById(id);
const LAMPORTS_PER_SOL = 1_000_000_000n;

function sol(lamports) {
  const v = Number(BigInt(lamports)) / 1e9;
  return v.toLocaleString("en-US", { maximumFractionDigits: 6 }) + " SOL";
}
function shortKey(pk) {
  const s = pk.toString();
  return s.slice(0, 4) + "…" + s.slice(-4);
}
function explorerTx(sig) {
  return `${EXPLORER_BASE}/tx/${sig}?cluster=${CLUSTER}`;
}
function explorerAddr(addr) {
  return `${EXPLORER_BASE}/address/${addr}?cluster=${CLUSTER}`;
}
function log(msg, isError) {
  const li = document.createElement("li");
  if (isError) li.className = "err";
  li.textContent = `${new Date().toLocaleTimeString()} — ${msg}`;
  $("log").prepend(li);
}
function logTx(label, sig) {
  const li = document.createElement("li");
  const a = document.createElement("a");
  a.href = explorerTx(sig);
  a.target = "_blank";
  a.rel = "noopener";
  a.textContent = sig;
  li.append(`${new Date().toLocaleTimeString()} — ${label}: `, a);
  $("log").prepend(li);
}

// base58 encode (for wallet-standard signature bytes)
const B58_ALPHABET = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
function base58Encode(bytes) {
  let zeros = 0;
  while (zeros < bytes.length && bytes[zeros] === 0) zeros++;
  const digits = [0];
  for (let i = zeros; i < bytes.length; i++) {
    let carry = bytes[i];
    for (let j = 0; j < digits.length; j++) {
      carry += digits[j] << 8;
      digits[j] = carry % 58;
      carry = (carry / 58) | 0;
    }
    while (carry) {
      digits.push(carry % 58);
      carry = (carry / 58) | 0;
    }
  }
  let out = "1".repeat(zeros);
  for (let i = digits.length - 1; i >= 0; i--) out += B58_ALPHABET[digits[i]];
  return out;
}

/* ------------------------------------------------------------------ */
/* Borsh-compatible encoding (matches program/src/lib.rs)              */
/* ------------------------------------------------------------------ */

function u32le(n) {
  const b = new Uint8Array(4);
  new DataView(b.buffer).setUint32(0, n, true);
  return b;
}
function u64le(v) {
  const b = new Uint8Array(8);
  new DataView(b.buffer).setBigUint64(0, BigInt(v), true);
  return b;
}
function i64le(v) {
  const b = new Uint8Array(8);
  new DataView(b.buffer).setBigInt64(0, BigInt(v), true);
  return b;
}
function concatBytes(...arrs) {
  const total = arrs.reduce((n, a) => n + a.length, 0);
  const out = new Uint8Array(total);
  let off = 0;
  for (const a of arrs) {
    out.set(a, off);
    off += a.length;
  }
  return out;
}
function borshString(s) {
  const bytes = new TextEncoder().encode(s);
  return concatBytes(u32le(bytes.length), bytes);
}

const utf8 = (s) => new TextEncoder().encode(s);

function marketPda(creator, marketId) {
  return PublicKey.findProgramAddressSync(
    [utf8("market"), creator.toBuffer(), u64le(marketId)],
    PROGRAM_ID
  )[0];
}
function vaultPda(market) {
  return PublicKey.findProgramAddressSync([utf8("vault"), market.toBuffer()], PROGRAM_ID)[0];
}
function positionPda(market, user) {
  return PublicKey.findProgramAddressSync(
    [utf8("position"), market.toBuffer(), user.toBuffer()],
    PROGRAM_ID
  )[0];
}

/* Instruction builders (discriminant = first byte, Borsh enum order) */

function createMarketIx(creator, question, endTs, marketId) {
  const market = marketPda(creator, marketId);
  const vault = vaultPda(market);
  const data = concatBytes(new Uint8Array([0]), borshString(question), i64le(endTs), u64le(marketId));
  return {
    market,
    ix: new TransactionInstruction({
      programId: PROGRAM_ID,
      keys: [
        { pubkey: creator, isSigner: true, isWritable: true },
        { pubkey: market, isSigner: false, isWritable: true },
        { pubkey: vault, isSigner: false, isWritable: true },
        { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
      ],
      data,
    }),
  };
}

function placeBetIx(user, market, sideYes, lamports) {
  const vault = vaultPda(market);
  const position = positionPda(market, user);
  const data = concatBytes(new Uint8Array([1, sideYes ? 1 : 0]), u64le(lamports));
  return new TransactionInstruction({
    programId: PROGRAM_ID,
    keys: [
      { pubkey: user, isSigner: true, isWritable: true },
      { pubkey: market, isSigner: false, isWritable: true },
      { pubkey: vault, isSigner: false, isWritable: true },
      { pubkey: position, isSigner: false, isWritable: true },
      { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
    ],
    data,
  });
}

function resolveMarketIx(resolver, market, outcomeYes) {
  const data = new Uint8Array([2, outcomeYes ? 1 : 0]);
  return new TransactionInstruction({
    programId: PROGRAM_ID,
    keys: [
      { pubkey: resolver, isSigner: true, isWritable: false },
      { pubkey: market, isSigner: false, isWritable: true },
    ],
    data,
  });
}

function claimWinningsIx(user, market) {
  const vault = vaultPda(market);
  const position = positionPda(market, user);
  return new TransactionInstruction({
    programId: PROGRAM_ID,
    keys: [
      { pubkey: user, isSigner: true, isWritable: true },
      { pubkey: market, isSigner: false, isWritable: true },
      { pubkey: vault, isSigner: false, isWritable: true },
      { pubkey: position, isSigner: false, isWritable: true },
    ],
    data: new Uint8Array([3]),
  });
}

/* Account decoders */

const MARKET_STATE = ["Open", "ResolvedYes", "ResolvedNo"];

function decodeMarket(data) {
  const dv = new DataView(data.buffer, data.byteOffset, data.byteLength);
  const creator = new PublicKey(data.slice(0, 32));
  const qlen = dv.getUint32(32, true);
  const question = new TextDecoder().decode(data.slice(36, 36 + qlen));
  let off = 36 + qlen;
  const endTs = Number(dv.getBigInt64(off, true));
  off += 8;
  const state = dv.getUint8(off);
  off += 1;
  const totalYes = dv.getBigUint64(off, true);
  off += 8;
  const totalNo = dv.getBigUint64(off, true);
  return { creator, question, endTs, state, stateName: MARKET_STATE[state], totalYes, totalNo };
}

function decodePosition(data) {
  const dv = new DataView(data.buffer, data.byteOffset, data.byteLength);
  return {
    yesAmount: dv.getBigUint64(64, true),
    noAmount: dv.getBigUint64(72, true),
    claimed: dv.getUint8(80) !== 0,
  };
}

/* ------------------------------------------------------------------ */
/* Wallet: Wallet Standard discovery + legacy fallback                 */
/* ------------------------------------------------------------------ */

const standardWallets = [];
let activeWallet = null; // {kind, name, wallet?, account?, provider?, address}

function refreshWalletOptions() {
  const select = $("wallet-select");
  const prev = select.value;
  select.innerHTML = "";
  const add = (value, label) => {
    const opt = document.createElement("option");
    opt.value = value;
    opt.textContent = label;
    select.appendChild(opt);
  };
  standardWallets.forEach((w, i) => add("std:" + i, w.name));
  if (window.solana) add("legacy:solana", (window.solana.isPhantom ? "Phantom" : "Injected wallet") + " (legacy)");
  if (window.solflare && window.solflare !== window.solana) add("legacy:solflare", "Solflare (legacy)");
  if (!select.options.length) add("", "No wallet found — install Phantom or Solflare");
  if (prev) select.value = prev;
}

function registerWallet(wallet) {
  if (!wallet || !wallet.features) return;
  if (!wallet.features["standard:connect"]) return;
  if (!wallet.features["solana:signAndSendTransaction"] && !wallet.features["solana:signTransaction"]) return;
  if (standardWallets.some((w) => w.name === wallet.name)) return;
  standardWallets.push(wallet);
  refreshWalletOptions();
}

window.addEventListener("wallet-standard:register-wallet", (event) => {
  try {
    event.detail(registerWallet);
  } catch (e) {
    /* ignore malformed registrations */
  }
});
window.dispatchEvent(
  new CustomEvent("wallet-standard:app-ready", {
    detail: Object.freeze({ registerWallet }),
  })
);
window.addEventListener("load", refreshWalletOptions);

async function connectWallet() {
  const choice = $("wallet-select").value;
  try {
    if (choice.startsWith("std:")) {
      const wallet = standardWallets[Number(choice.slice(4))];
      const { accounts } = await wallet.features["standard:connect"].connect();
      if (!accounts || !accounts.length) throw new Error("Wallet returned no accounts");
      activeWallet = {
        kind: "standard",
        name: wallet.name,
        wallet,
        account: accounts[0],
        address: new PublicKey(accounts[0].address),
      };
    } else if (choice.startsWith("legacy:")) {
      const provider = choice.endsWith("solflare") ? window.solflare : window.solana;
      if (!provider) throw new Error("Provider not available");
      const resp = await provider.connect();
      const pubkey = resp && resp.publicKey ? resp.publicKey : provider.publicKey;
      activeWallet = {
        kind: "legacy",
        name: provider.isPhantom ? "Phantom" : "Injected wallet",
        provider,
        address: new PublicKey(pubkey.toString()),
      };
    } else {
      throw new Error("No wallet available. Install Phantom or Solflare, then reload.");
    }
    $("wallet-status").textContent = `Connected: ${activeWallet.address.toString()} (${activeWallet.name})`;
    $("connect-btn").textContent = "Connected ✓";
    log(`Wallet connected: ${activeWallet.address.toString()}`);
    await loadMarkets();
  } catch (e) {
    log("Connect failed: " + (e.message || e), true);
  }
}
$("connect-btn").addEventListener("click", connectWallet);

/* Send a transaction through the active wallet and confirm it. */
async function sendTx(ix) {
  if (!activeWallet) throw new Error("Connect a wallet first");
  const { blockhash, lastValidBlockHeight } = await connection.getLatestBlockhash("confirmed");
  const tx = new Transaction({ feePayer: activeWallet.address, blockhash, lastValidBlockHeight });
  tx.add(ix);
  let signature;
  if (activeWallet.kind === "standard") {
    const feature = activeWallet.wallet.features["solana:signAndSendTransaction"];
    if (feature) {
      const serialized = tx.serialize({ requireAllSignatures: false, verifySignatures: false });
      const [result] = await feature.signAndSendTransaction({
        account: activeWallet.account,
        transaction: serialized,
      });
      signature = base58Encode(result.signature);
    } else {
      const signFeature = activeWallet.wallet.features["solana:signTransaction"];
      const serialized = tx.serialize({ requireAllSignatures: false, verifySignatures: false });
      const [signed] = await signFeature.signTransaction({
        account: activeWallet.account,
        transaction: serialized,
      });
      signature = await connection.sendRawTransaction(signed.signedTransaction, {
        preflightCommitment: "confirmed",
      });
    }
  } else {
    const provider = activeWallet.provider;
    if (provider.signAndSendTransaction) {
      const result = await provider.signAndSendTransaction(tx);
      signature = result.signature;
    } else {
      const signed = await provider.signTransaction(tx);
      signature = await connection.sendRawTransaction(signed.serialize(), {
        preflightCommitment: "confirmed",
      });
    }
  }
  await connection.confirmTransaction({ signature, blockhash, lastValidBlockHeight }, "confirmed");
  return signature;
}

/* ------------------------------------------------------------------ */
/* Markets: load + render                                              */
/* ------------------------------------------------------------------ */

async function fetchPosition(marketAddr, userAddr) {
  const info = await connection.getAccountInfo(positionPda(marketAddr, userAddr), "confirmed");
  if (!info) return null;
  return decodePosition(info.data);
}

async function loadMarkets() {
  const list = $("market-list");
  try {
    const accounts = await connection.getProgramAccounts(PROGRAM_ID, {
      commitment: "confirmed",
      filters: [{ dataSize: MARKET_SPACE }],
    });
    const markets = accounts
      .map(({ pubkey, account }) => ({ address: pubkey, ...decodeMarket(account.data) }))
      .sort((a, b) => a.endTs - b.endTs);
    if (!markets.length) {
      list.innerHTML = "<p>No markets yet. Create the first one above.</p>";
      return;
    }
    list.innerHTML = "";
    for (const m of markets) {
      list.appendChild(await renderMarket(m));
    }
  } catch (e) {
    list.innerHTML = "";
    log("Failed to load markets: " + (e.message || e), true);
  }
}

async function renderMarket(m) {
  const card = document.createElement("article");
  card.className = "market-card";
  const total = m.totalYes + m.totalNo;
  const yesPct = total > 0n ? Number((m.totalYes * 10000n) / total) / 100 : null;
  const now = Math.floor(Date.now() / 1000);
  const ended = now >= m.endTs;
  const isCreator =
    activeWallet && activeWallet.address.toString() === m.creator.toString();

  const title = document.createElement("h3");
  title.textContent = m.question + " ";
  const badge = document.createElement("span");
  if (m.state === 0) {
    badge.className = "badge open";
    badge.textContent = ended ? "Open · awaiting resolution" : "Open";
  } else if (m.state === 1) {
    badge.className = "badge resolved-yes";
    badge.textContent = "Resolved YES";
  } else {
    badge.className = "badge resolved-no";
    badge.textContent = "Resolved NO";
  }
  title.appendChild(badge);
  card.appendChild(title);

  const sub = document.createElement("p");
  sub.className = "sub";
  sub.innerHTML =
    `Market <a href="${explorerAddr(m.address.toString())}" target="_blank" rel="noopener">${shortKey(m.address)}</a>` +
    ` · Creator/resolver <a href="${explorerAddr(m.creator.toString())}" target="_blank" rel="noopener">${shortKey(m.creator)}</a>` +
    ` · Ends ${new Date(m.endTs * 1000).toLocaleString()}${m.state === 0 ? (ended ? " (ended)" : "") : ""}` +
    ` · Pool ${sol(total)}`;
  card.appendChild(sub);

  const bar = document.createElement("div");
  bar.className = "pool-bar";
  if (total === 0n) {
    bar.innerHTML = `<div class="seg-empty">No stakes yet — be the first</div>`;
  } else {
    bar.innerHTML =
      `<div class="seg-yes" style="width:${yesPct}%">YES ${sol(m.totalYes)} · ${yesPct.toFixed(1)}%</div>` +
      `<div class="seg-no" style="width:${100 - yesPct}%">${(100 - yesPct).toFixed(1)}% · ${sol(m.totalNo)} NO</div>`;
  }
  card.appendChild(bar);

  /* Bet controls (open markets) */
  if (m.state === 0 && !ended) {
    const controls = document.createElement("div");
    controls.className = "controls";
    const amount = document.createElement("input");
    amount.type = "number";
    amount.min = "0.001";
    amount.step = "0.05";
    amount.value = "0.1";
    amount.title = "Stake amount in SOL";
    const betYes = document.createElement("button");
    betYes.className = "yes";
    betYes.textContent = "Bet YES";
    const betNo = document.createElement("button");
    betNo.className = "no";
    betNo.textContent = "Bet NO";
    const placeBet = async (sideYes) => {
      try {
        if (!activeWallet) throw new Error("Connect a wallet first");
        const lamports = Math.round(parseFloat(amount.value) * 1e9);
        if (!lamports || lamports <= 0) throw new Error("Enter a stake amount");
        const sig = await sendTx(placeBetIx(activeWallet.address, m.address, sideYes, lamports));
        logTx(`Bet ${sol(lamports)} on ${sideYes ? "YES" : "NO"}`, sig);
        await loadMarkets();
      } catch (e) {
        log("Bet failed: " + (e.message || e), true);
      }
    };
    betYes.addEventListener("click", () => placeBet(true));
    betNo.addEventListener("click", () => placeBet(false));
    controls.append(amount, betYes, betNo);
    card.appendChild(controls);
  }

  /* Resolve controls (creator only, open markets) */
  if (m.state === 0 && isCreator) {
    const controls = document.createElement("div");
    controls.className = "controls";
    const label = document.createElement("span");
    label.className = "group-label";
    label.textContent = ended ? "You are the resolver:" : "You are the resolver (available after the deadline):";
    const resYes = document.createElement("button");
    resYes.className = "yes";
    resYes.textContent = "Resolve YES";
    resYes.disabled = !ended;
    const resNo = document.createElement("button");
    resNo.className = "no";
    resNo.textContent = "Resolve NO";
    resNo.disabled = !ended;
    const resolve = async (outcomeYes) => {
      try {
        const sig = await sendTx(resolveMarketIx(activeWallet.address, m.address, outcomeYes));
        logTx(`Resolved ${outcomeYes ? "YES" : "NO"}`, sig);
        await loadMarkets();
      } catch (e) {
        log("Resolve failed: " + (e.message || e), true);
      }
    };
    resYes.addEventListener("click", () => resolve(true));
    resNo.addEventListener("click", () => resolve(false));
    controls.append(label, resYes, resNo);
    card.appendChild(controls);
  }

  /* Claim area (resolved markets, connected wallet) */
  if (m.state !== 0 && activeWallet) {
    const area = document.createElement("div");
    area.className = "controls";
    try {
      const pos = await fetchPosition(m.address, activeWallet.address);
      if (!pos) {
        area.innerHTML = `<span class="group-label">You did not stake in this market.</span>`;
      } else {
        const winningStake = m.state === 1 ? pos.yesAmount : pos.noAmount;
        const winningTotal = m.state === 1 ? m.totalYes : m.totalNo;
        const payout =
          winningStake > 0n && winningTotal > 0n
            ? (winningStake * total) / winningTotal
            : 0n;
        const info = document.createElement("span");
        info.className = "group-label";
        info.textContent =
          `Your stake: ${sol(pos.yesAmount)} YES / ${sol(pos.noAmount)} NO` +
          (pos.claimed
            ? " · Winnings claimed ✓"
            : winningStake > 0n
              ? ` · Claimable: ${sol(payout)}`
              : " · No winning stake");
        area.appendChild(info);
        if (!pos.claimed && winningStake > 0n) {
          const claimBtn = document.createElement("button");
          claimBtn.textContent = `Claim ${sol(payout)}`;
          claimBtn.addEventListener("click", async () => {
            try {
              const sig = await sendTx(claimWinningsIx(activeWallet.address, m.address));
              logTx("Claimed winnings", sig);
              await loadMarkets();
            } catch (e) {
              log("Claim failed: " + (e.message || e), true);
            }
          });
          area.appendChild(claimBtn);
        }
      }
    } catch (e) {
      area.innerHTML = `<span class="group-label">Could not load your position.</span>`;
    }
    card.appendChild(area);
  }

  return card;
}

/* ------------------------------------------------------------------ */
/* Create market                                                       */
/* ------------------------------------------------------------------ */

$("create-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  try {
    if (!activeWallet) throw new Error("Connect a wallet first");
    const question = $("create-question").value.trim();
    if (!question) throw new Error("Enter a question");
    if (new TextEncoder().encode(question).length > 128)
      throw new Error("Question is over the 128-byte on-chain limit");
    const minutes = parseInt($("create-minutes").value, 10);
    if (!minutes || minutes < 1) throw new Error("Duration must be at least 1 minute");
    const endTs = Math.floor(Date.now() / 1000) + minutes * 60;
    const marketId = Date.now(); // unique per creator in practice
    const { market, ix } = createMarketIx(activeWallet.address, question, endTs, marketId);
    const sig = await sendTx(ix);
    logTx(`Market created (${market.toString()})`, sig);
    await loadMarkets();
  } catch (e) {
    log("Create failed: " + (e.message || e), true);
  }
});

$("refresh-btn").addEventListener("click", loadMarkets);

/* ------------------------------------------------------------------ */
/* Init                                                                */
/* ------------------------------------------------------------------ */

$("program-id").textContent = PROGRAM_ID_STR;
$("program-link").href = explorerAddr(PROGRAM_ID_STR);
refreshWalletOptions();
loadMarkets();
