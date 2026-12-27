#!/usr/bin/env bash
# AgentSpend Guard — one-command demo against the deployed testnet contract.
#
# What it shows, in order:
#   1. Live vault balance + agent policy (read-only)
#   2. simulate_pay for a normal payment        -> WOULD PASS
#   3. pay above the per-transaction cap         -> REJECTED by the contract
#   4. pay a non-allowlisted recipient           -> REJECTED by the contract
#   5. A real payment inside the policy          -> succeeds, receipt printed
#
# Requirements: Stellar CLI (https://developers.stellar.org/docs/tools/cli)
# and a local CLI identity for the agent that holds the policy:
#   stellar keys generate agent --network testnet --fund
# The contract owner must have set a policy for that agent and allowlisted
# the seller first (see README "Deploy your own"). No secrets live in this
# repo; identities stay in your local Stellar CLI config.
#
# Overrides (env): CONTRACT_ID, AGENT_IDENTITY, AGENT_ADDRESS,
#                  SELLER_ADDRESS, STRANGER_ADDRESS, NETWORK
set -u

CONTRACT_ID="${CONTRACT_ID:-CBJ2X5VYM4MGUIX3KDZFE35NA27USMP35VB4LE3LCMC6JK3QTCEL3WYN}"
AGENT_IDENTITY="${AGENT_IDENTITY:-agent}"
AGENT_ADDRESS="${AGENT_ADDRESS:-GDLW5XLJX6ZB2ZCONR4U6BDVIERPRHEDX5STZG2UIJ4M2BF74GM56SKY}"
SELLER_ADDRESS="${SELLER_ADDRESS:-GDALB5M7SLRTPSY3WCOMXI3A3VMFBXF3KN76BIU6DQZ4PSJFRHD2PJRY}"
STRANGER_ADDRESS="${STRANGER_ADDRESS:-GATHXVZWQ7CB5JUZ6SCIGSKMLOXVHBUGAMV5KMLOHVD5ZPZJVZHXP4PK}"
NETWORK="${NETWORK:-testnet}"

invoke() { # invoke <send:yes|no> <fn> [args...]
  local send="$1"; shift
  stellar contract invoke --id "$CONTRACT_ID" --source-account "$AGENT_IDENTITY" \
    --network "$NETWORK" --send="$send" -- "$@"
}

echo "== AgentSpend Guard demo (testnet) =="
echo "Contract: $CONTRACT_ID"
echo "Agent:    $AGENT_ADDRESS"
echo "Seller:   $SELLER_ADDRESS (allowlisted)"
echo
echo "-- 1. Vault balance (stroops; 10,000,000 = 1 XLM) --"
invoke no vault_balance
echo "-- Agent policy --"
invoke no get_policy --agent "$AGENT_ADDRESS"
echo
echo "-- 2. simulate_pay 0.5 XLM to seller (read-only) --"
invoke no simulate_pay --agent "$AGENT_ADDRESS" --recipient "$SELLER_ADDRESS" --amount 5000000
echo
echo "-- 3. pay 2 XLM: above the 1 XLM per-tx cap, expect REJECTED (OverPerTxCap, contract error #6) --"
invoke no pay --agent "$AGENT_ADDRESS" --recipient "$SELLER_ADDRESS" --amount 20000000 --memo demo-too-big \
  || echo ">> Rejected as expected."
echo
echo "-- 4. pay 0.1 XLM to a non-allowlisted address, expect REJECTED (RecipientNotAllowed, contract error #7) --"
invoke no pay --agent "$AGENT_ADDRESS" --recipient "$STRANGER_ADDRESS" --amount 1000000 --memo demo-stranger \
  || echo ">> Rejected as expected."
echo
echo "-- 5. Real payment: 0.1 XLM to the allowlisted seller --"
invoke yes pay --agent "$AGENT_ADDRESS" --recipient "$SELLER_ADDRESS" --amount 1000000 --memo "demo-$(date +%s)"
echo
echo "Done. Receipt event + tx: https://stellar.expert/explorer/testnet/contract/$CONTRACT_ID"
