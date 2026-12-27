# AgentSpend Guard

**An AI agent that pays for APIs on its own — inside hard on-chain limits set by its owner.**

Give an AI agent a normal wallet key and a prompt injection (or a buggy loop)
can drain the whole balance. AgentSpend Guard is a Soroban vault contract on
Stellar: the owner funds the vault and sets, **per agent**, a daily spending
cap, a per-transaction cap, a recipient allowlist and an expiry. The agent
calls `pay()`; the contract checks every rule on-chain, transfers the token,
and emits an auditable receipt event. The agent never holds funds — a leaked
agent key can spend at most the daily cap, and only to allowlisted recipients.

Built for **Stellar Hacks: Full Orbit** (DoraHacks). Live on Stellar **testnet**.

## Live deployment (testnet)

| | |
|---|---|
| Contract | `CBJ2X5VYM4MGUIX3KDZFE35NA27USMP35VB4LE3LCMC6JK3QTCEL3WYN` ([stellar.expert](https://stellar.expert/explorer/testnet/contract/CBJ2X5VYM4MGUIX3KDZFE35NA27USMP35VB4LE3LCMC6JK3QTCEL3WYN)) |
| Token | Native XLM SAC `CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC` (contract is token-agnostic) |
| Owner / admin | `GATHXVZWQ7CB5JUZ6SCIGSKMLOXVHBUGAMV5KMLOHVD5ZPZJVZHXP4PK` |
| Agent | `GDLW5XLJX6ZB2ZCONR4U6BDVIERPRHEDX5STZG2UIJ4M2BF74GM56SKY` — daily cap 5 XLM, per-tx cap 1 XLM |
| Seller (allowlisted) | `GDALB5M7SLRTPSY3WCOMXI3A3VMFBXF3KN76BIU6DQZ4PSJFRHD2PJRY` |
| Example payment | [`1c5aa431397ddaa39cbbc7ec37a9b21e20191b83f7c73204f143a86515e4fd5c`](https://stellar.expert/explorer/testnet/tx/1c5aa431397ddaa39cbbc7ec37a9b21e20191b83f7c73204f143a86515e4fd5c) — 0.5 XLM, memo `invoice-001-api-data` |

Full transaction list, including rejected-payment proofs and kill-switch
tests: [DEPLOYMENT.md](DEPLOYMENT.md).

**Dashboard:** open [`dashboard/index.html`](dashboard/index.html) in a browser
(static, no backend). It reads the live vault balance, agent policy and
`pay` receipt events from Horizon + Soroban RPC testnet.

## How it works

```
 Owner ──set_policy / set_allow / pause──► ┌────────────────────────────┐
                                           │  AgentSpendGuard (Soroban) │
 Agent ──pay(recipient, amount, memo)────► │  vault balance (SAC token) │
                                           │  per-agent policy+allowlist│
 Seller ◄──────── token transfer ───────── │  pay event = audit receipt │
                                           └────────────────────────────┘
 Anyone ──simulate_pay(...)──────────────►  read-only: would it pass? why not?
```

`pay(agent, recipient, amount, memo)` requires the agent's own authorization
(`agent.require_auth()` — agent A cannot spend agent B's quota), then checks
in order, each with a specific contract error:

1. Vault not globally paused → `Paused` (#1)
2. Policy exists → `AgentNotFound` (#2); agent active → `AgentInactive` (#3)
3. Policy not expired → `PolicyExpired` (#4)
4. `amount > 0` → `AmountNotPositive` (#5); `amount ≤ per_tx_cap` → `OverPerTxCap` (#6)
5. Recipient on the agent's allowlist → `RecipientNotAllowed` (#7)
6. Daily cap (UTC day, `checked_add`) → `OverDailyCap` (#8)
7. Vault balance covers it → `InsufficientVaultBalance` (#9)

On success it transfers the token vault → recipient, updates `spent_today`,
emits a `pay` event (agent, recipient, amount, memo, spent today, daily cap)
and returns a receipt with the remaining daily quota.

Owner-only functions: `set_policy` (updating caps mid-day never resets what
was already spent), `set_allow`, `set_agent_active` (pause one agent),
`set_paused` (global kill switch), `withdraw`. `extend_ttl` keeps the
contract and policies from being archived. Read-only: `get_policy`,
`get_agents`, `is_allowed`, `vault_balance`, `is_paused`, `get_admin`,
`get_token`, and `simulate_pay` — the policy simulator: *"if the agent tried
to pay X to Y, would it pass, and if not, why?"* with no transaction.

## Why not just use an existing agent wallet?

Honest prior art: **LumenBro Agents** already offers a Stellar smart wallet
with a daily spend limit and x402 support, so "agent wallet with a limit" is
not new by itself. AgentSpend Guard's differentiators, all implemented and
demonstrated on testnet:

1. **Multi-agent, one vault, per-agent policy** — each agent has its own
   daily cap, per-tx cap, allowlist, expiry and pause state.
2. **Recipient allowlist per agent** — not just amount caps; the agent can
   only pay services the owner approved.
3. **Per-agent kill switch** — freeze one misbehaving agent in one
   transaction without touching the others (plus a global switch).
4. **Audit receipts** — a `pay` event per payment, rendered by the dashboard
   straight from Soroban RPC `getEvents`, each linked to the explorer.
5. **Policy simulator** — `simulate_pay` pre-checks any hypothetical payment
   read-only, so owners (and agents) can test rules before money moves.

## Honest limits

- **x402-style, not full x402.** Standard x402 on Stellar settles a signed
  token `transfer` auth entry via a facilitator; here the vault contract is
  the payer, so the flow is: agent pays via `pay()`, then presents the tx
  hash / receipt event to the seller API as proof of payment. We do not
  claim facilitator compatibility.
- **Testnet XLM demo.** The contract takes any SAC token address in its
  constructor (e.g. USDC on mainnet); the demo uses native testnet XLM so
  anyone can reproduce it free via Friendbot.
- One admin key owns the vault; no multisig or timelock in this version.
- Daily cap resets on the UTC day boundary (ledger timestamp / 86400).

## Run it yourself (<10 minutes)

Prerequisites: Rust 1.84+ with the `wasm32v1-none` target, and the
[Stellar CLI](https://developers.stellar.org/docs/tools/cli).

```sh
git clone <this-repo> && cd agentspend-guard

# 1. Unit tests (17 tests: caps, allowlist, auth, expiry, daily reset,
#    kill switches, withdraw, multi-agent isolation, simulator)
cargo test

# 2. Build the contract WASM
stellar contract build
#    -> target/wasm32v1-none/release/agent_spend_guard.wasm
```

### Demo against the deployed contract

```sh
./scripts/demo.sh
```

Shows the live vault/policy, a `simulate_pay` that would pass, two payments
the contract rejects (over per-tx cap; non-allowlisted recipient), and one
real payment. It needs a local Stellar CLI identity named `agent` that holds
a policy on the contract — for the public demo deployment that is the
project's own agent key, so to run the *paying* step yourself, deploy your
own instance (next section, ~2 minutes, free testnet XLM).

### Deploy your own (testnet)

```sh
# Identities (funded by Friendbot on testnet)
stellar keys generate owner  --network testnet --fund
stellar keys generate agent  --network testnet --fund
stellar keys generate seller --network testnet --fund

# Deploy: admin = owner, token = native XLM SAC on testnet
stellar contract deploy \
  --wasm target/wasm32v1-none/release/agent_spend_guard.wasm \
  --source-account owner --network testnet --alias agentspend-guard \
  -- --admin "$(stellar keys public-key owner)" \
     --token CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC

# Fund the vault with 50 XLM (amounts are stroops: 10,000,000 = 1 XLM)
stellar contract invoke --source-account owner --network testnet \
  --id CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC \
  -- transfer --from "$(stellar keys public-key owner)" \
     --to <CONTRACT_ID> --amount 500000000

# Policy: agent may spend 5 XLM/day, max 1 XLM per payment, no expiry
stellar contract invoke --id agentspend-guard --source-account owner --network testnet \
  -- set_policy --agent "$(stellar keys public-key agent)" \
     --daily-cap 50000000 --per-tx-cap 10000000 --expires-at 0

# Allowlist the seller for this agent
stellar contract invoke --id agentspend-guard --source-account owner --network testnet \
  -- set_allow --agent "$(stellar keys public-key agent)" \
     --recipient "$(stellar keys public-key seller)" --allowed true

# Agent pays 0.5 XLM for an API call
stellar contract invoke --id agentspend-guard --source-account agent --network testnet \
  -- pay --agent "$(stellar keys public-key agent)" \
     --recipient "$(stellar keys public-key seller)" \
     --amount 5000000 --memo invoice-001-api-data

# Agent tries 2 XLM -> rejected: Error(Contract, #6) OverPerTxCap
stellar contract invoke --id agentspend-guard --source-account agent --network testnet --send=no \
  -- pay --agent "$(stellar keys public-key agent)" \
     --recipient "$(stellar keys public-key seller)" \
     --amount 20000000 --memo invoice-002-too-big
```

Then open `dashboard/index.html` (edit the `CONTRACT`/address constants at
the top of the script if you deployed your own) to watch balances, quota and
receipt events update live.

## Repository layout

```
contracts/agent-spend-guard/src/lib.rs   Soroban contract (vault, policy, pay)
contracts/agent-spend-guard/src/test.rs  17 host-side unit tests
dashboard/index.html                     Static live dashboard (no backend)
scripts/demo.sh                          One-command demo scenario
DEPLOYMENT.md                            Testnet contract ID + every proof tx
```

## License

MIT — see [LICENSE](LICENSE).
