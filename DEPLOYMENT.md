# Deployment — Stellar Testnet

Deployed 27 December 2026. Network: Stellar testnet
(`Test SDF Network ; September 2015`). Amounts are stroops
(10,000,000 stroops = 1 XLM).

## Contract

| | |
|---|---|
| Contract ID | `CBJ2X5VYM4MGUIX3KDZFE35NA27USMP35VB4LE3LCMC6JK3QTCEL3WYN` |
| Explorer | https://stellar.expert/explorer/testnet/contract/CBJ2X5VYM4MGUIX3KDZFE35NA27USMP35VB4LE3LCMC6JK3QTCEL3WYN |
| WASM | `agent_spend_guard.wasm`, 10,305 bytes, sha256 `44891c4108a695edcccfc239fd2fd695806cd6a2488d93d7261d8cc895b5a6ac` |
| Token | Native XLM SAC `CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC` |
| Admin / owner | `GATHXVZWQ7CB5JUZ6SCIGSKMLOXVHBUGAMV5KMLOHVD5ZPZJVZHXP4PK` |
| Agent | `GDLW5XLJX6ZB2ZCONR4U6BDVIERPRHEDX5STZG2UIJ4M2BF74GM56SKY` |
| Seller (allowlisted) | `GDALB5M7SLRTPSY3WCOMXI3A3VMFBXF3KN76BIU6DQZ4PSJFRHD2PJRY` |
| Agent policy | daily cap 50,000,000 (5 XLM), per-tx cap 10,000,000 (1 XLM), no expiry, active |
| Vault funded | 500,000,000 (50 XLM); balance after demo payments: 494,000,000 (49.4 XLM) |

## Transactions (all successful on-chain)

Explorer base: `https://stellar.expert/explorer/testnet/tx/<hash>`

| Step | Tx hash |
|---|---|
| Upload WASM | `440a86a906da60481c7e69e2dfe72735db2218675bec4527f622e2bf6da7c4c7` |
| Deploy contract (constructor: admin=owner, token=native XLM SAC), ledger 6462364 | `537763831991522c5ab1895d4515db3133d55baecd42680277640c93c59d1815` |
| Fund vault: owner → contract, 50 XLM | `9672dadb3cb6ecd04fabee56bf0199807a2838cdaed96cd99a19466ba4bd4724` |
| `set_policy(agent, daily 5 XLM, per-tx 1 XLM, no expiry)` | `ec28e2224f97b3a5dd5180aad3d454c272ac67371e19c1c077224b9748a6d8d1` |
| `set_allow(agent, seller, true)` | `743f3eda37b32f59e0ef2fc2745a504f09f9df427763069b1a90f20de6024d9d` |
| **`pay` 0.5 XLM agent → seller, memo `invoice-001-api-data`** (ledger 6462369, `pay` event emitted) | `1c5aa431397ddaa39cbbc7ec37a9b21e20191b83f7c73204f143a86515e4fd5c` |
| `set_agent_active(agent, false)` — per-agent kill switch | `56b337a76e9f0d4fe0c8bf93c9e0c2e9b5e010e4d046eee439756660583f06a0` |
| `set_agent_active(agent, true)` — resume | `3733bc45120329e08d15aa020dc961e606f43413cd2b46a1ebc92b9a462198a5` |
| `set_paused(true)` — global kill switch | `44abc34e9a85b6dc95762ae78c97b48d0ce6431b21da09238e054c6f0b984f77` |
| `set_paused(false)` — resume | `0da9589cb3278a207e1cbf51415b60a8cf41d62b2d9c24381cc9309c217676a7` |
| **`pay` 0.1 XLM after resume, memo `invoice-006-back-online`** (ledger 6462376, `pay` event emitted) | `a4f5105eec8f570e80d50e924dd5e56a3c04ac538882c76e90c7c33b94c8d762` |
| `extend_ttl()` | `10acf82f27b8e84c1f83921058cb417b4146e006d0c3e72a79dd8457464e0419` |

## Rejected payments (proof by simulation against the live contract)

These were simulated against the deployed contract (Soroban RPC
`simulateTransaction`), so no fee was spent on transactions that must fail.
The exact host errors returned:

| Attempt | Result |
|---|---|
| `pay` 2 XLM to seller (above 1 XLM per-tx cap) | `HostError: Error(Contract, #6)` — `OverPerTxCap` |
| `pay` 0.1 XLM to owner address (not allowlisted) | `HostError: Error(Contract, #7)` — `RecipientNotAllowed` |
| `pay` 0.1 XLM while agent paused | `HostError: Error(Contract, #3)` — `AgentInactive` |
| `pay` 0.1 XLM while vault globally paused | `HostError: Error(Contract, #1)` — `Paused` |
| `simulate_pay` 0.5 XLM to seller | OK — receipt: spent_today 10,000,000, remaining_today 40,000,000 (at that point in the sequence) |
| `simulate_pay` 1 XLM (exactly at per-tx cap) | OK — receipt: spent_today 15,000,000, remaining_today 35,000,000 |

## Final live state after the demo sequence

- `vault_balance()` = 494,000,000 stroops (49.4 XLM)
- `get_policy(agent)` = daily_cap 50,000,000, per_tx_cap 10,000,000,
  spent_today 6,000,000 (0.6 XLM), expires_at 0, active true
- `is_paused()` = false; `is_allowed(agent, seller)` = true
- Seller account balance went 10,000 → 10,000.6 XLM (Horizon testnet)
- 2 `pay` events on-chain (ledgers 6462369 and 6462376), readable via
  Soroban RPC `getEvents` filtered by the contract ID — the dashboard
  renders them live.

Note: Stellar testnet is reset a few times a year; if this deployment is
wiped, redeploy in ~2 minutes with the steps in the README.
