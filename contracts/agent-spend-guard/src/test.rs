#![cfg(test)]
use super::*;
use soroban_sdk::{testutils::Address as _, token, Address, Env, String};

#[allow(dead_code)]
struct Setup {
    env: Env,
    client: AgentSpendGuardClient<'static>,
    token: token::Client<'static>,
    admin: Address,
    agent: Address,
    seller: Address,
    stranger: Address,
}

// Amounts in stroops-like units (7 decimals): 1_000_000 = 0.1 token.
fn setup() -> Setup {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let agent = Address::generate(&env);
    let seller = Address::generate(&env);
    let stranger = Address::generate(&env);

    let sac = env.register_stellar_asset_contract_v2(admin.clone());
    let token_id = sac.address();
    let contract_id = env.register(AgentSpendGuard, (admin.clone(), token_id.clone()));
    let client = AgentSpendGuardClient::new(&env, &contract_id);
    let token = token::Client::new(&env, &token_id);
    token::StellarAssetClient::new(&env, &token_id).mint(&contract_id, &10_000_000);

    // daily cap 1.0, per-tx cap 0.1, no expiry; seller allowlisted.
    client.set_policy(&agent, &10_000_000, &1_000_000, &0);
    client.set_allow(&agent, &seller, &true);

    Setup {
        env,
        client,
        token,
        admin,
        agent,
        seller,
        stranger,
    }
}

fn memo(env: &Env) -> String {
    String::from_str(env, "invoice-1")
}

#[test]
fn pay_within_policy_succeeds_and_moves_funds() {
    let s = setup();
    let receipt = s
        .client
        .pay(&s.agent, &s.seller, &100_000, &memo(&s.env));
    assert_eq!(receipt.spent_today, 100_000);
    assert_eq!(receipt.remaining_today, 10_000_000 - 100_000);
    assert_eq!(s.token.balance(&s.seller), 100_000);
    assert_eq!(s.client.vault_balance(), 10_000_000 - 100_000);
}

#[test]
fn pay_over_per_tx_cap_is_rejected() {
    let s = setup();
    let res = s
        .client
        .try_pay(&s.agent, &s.seller, &5_000_000, &memo(&s.env));
    assert_eq!(res, Err(Ok(Error::OverPerTxCap)));
    assert_eq!(s.token.balance(&s.seller), 0);
}

#[test]
fn pay_to_non_allowlisted_recipient_is_rejected() {
    let s = setup();
    let res = s
        .client
        .try_pay(&s.agent, &s.stranger, &100_000, &memo(&s.env));
    assert_eq!(res, Err(Ok(Error::RecipientNotAllowed)));
}

#[test]
fn daily_cap_cannot_be_beaten_with_small_payments() {
    let s = setup();
    // Lower the daily cap to 0.25; per-tx cap stays 0.1.
    s.client.set_policy(&s.agent, &2_500_000, &1_000_000, &0);
    for _ in 0..2 {
        s.client.pay(&s.agent, &s.seller, &1_000_000, &memo(&s.env));
    }
    let res = s
        .client
        .try_pay(&s.agent, &s.seller, &1_000_000, &memo(&s.env));
    assert_eq!(res, Err(Ok(Error::OverDailyCap)));
}

#[test]
fn kill_switch_and_agent_pause_block_payments() {
    let s = setup();
    s.client.set_agent_active(&s.agent, &false);
    let res = s
        .client
        .try_pay(&s.agent, &s.seller, &100_000, &memo(&s.env));
    assert_eq!(res, Err(Ok(Error::AgentInactive)));

    s.client.set_agent_active(&s.agent, &true);
    s.client.set_paused(&true);
    let res = s
        .client
        .try_pay(&s.agent, &s.seller, &100_000, &memo(&s.env));
    assert_eq!(res, Err(Ok(Error::Paused)));
}

#[test]
fn simulate_pay_matches_pay_checks_without_moving_funds() {
    let s = setup();
    let ok = s.client.simulate_pay(&s.agent, &s.seller, &100_000);
    assert_eq!(ok.remaining_today, 10_000_000 - 100_000);
    let res = s.client.try_simulate_pay(&s.agent, &s.stranger, &100_000);
    assert_eq!(res, Err(Ok(Error::RecipientNotAllowed)));
    assert_eq!(s.client.vault_balance(), 10_000_000);
    assert_eq!(s.client.get_policy(&s.agent).unwrap().spent_today, 0);
}

use soroban_sdk::testutils::Ledger as _;

#[test]
fn zero_and_negative_amounts_are_rejected() {
    let s = setup();
    for amount in [0_i128, -1, -1_000_000] {
        let res = s.client.try_pay(&s.agent, &s.seller, &amount, &memo(&s.env));
        assert_eq!(res, Err(Ok(Error::AmountNotPositive)));
    }
    assert_eq!(s.token.balance(&s.seller), 0);
}

#[test]
fn expired_policy_blocks_payments() {
    let s = setup();
    // Expire at t=1000; jump the ledger clock past it.
    s.client.set_policy(&s.agent, &10_000_000, &1_000_000, &1_000);
    s.env.ledger().with_mut(|l| l.timestamp = 999);
    s.client.pay(&s.agent, &s.seller, &100_000, &memo(&s.env));
    s.env.ledger().with_mut(|l| l.timestamp = 1_000);
    let res = s.client.try_pay(&s.agent, &s.seller, &100_000, &memo(&s.env));
    assert_eq!(res, Err(Ok(Error::PolicyExpired)));
}

#[test]
fn daily_cap_resets_on_a_new_day() {
    let s = setup();
    s.client.set_policy(&s.agent, &1_000_000, &1_000_000, &0);
    s.client.pay(&s.agent, &s.seller, &1_000_000, &memo(&s.env));
    let res = s.client.try_pay(&s.agent, &s.seller, &1, &memo(&s.env));
    assert_eq!(res, Err(Ok(Error::OverDailyCap)));
    // Next UTC day: quota is fresh, and get_policy reports it as such.
    s.env.ledger().with_mut(|l| l.timestamp += 86_400);
    assert_eq!(s.client.get_policy(&s.agent).unwrap().spent_today, 0);
    let receipt = s.client.pay(&s.agent, &s.seller, &500_000, &memo(&s.env));
    assert_eq!(receipt.spent_today, 500_000);
}

#[test]
fn policy_update_does_not_reset_spent_today() {
    let s = setup();
    s.client.pay(&s.agent, &s.seller, &400_000, &memo(&s.env));
    // Owner raises caps mid-day; the 0.04 already spent must still count.
    s.client.set_policy(&s.agent, &20_000_000, &2_000_000, &0);
    assert_eq!(s.client.get_policy(&s.agent).unwrap().spent_today, 400_000);
    // Owner lowers the daily cap below what was spent: no more payments.
    s.client.set_policy(&s.agent, &400_000, &2_000_000, &0);
    let res = s.client.try_pay(&s.agent, &s.seller, &1, &memo(&s.env));
    assert_eq!(res, Err(Ok(Error::OverDailyCap)));
}

#[test]
fn withdraw_is_admin_only_and_bounded_by_balance() {
    let s = setup();
    s.client.withdraw(&s.admin, &3_000_000);
    assert_eq!(s.token.balance(&s.admin), 3_000_000);
    assert_eq!(s.client.vault_balance(), 7_000_000);
    let res = s.client.try_withdraw(&s.admin, &7_000_001);
    assert_eq!(res, Err(Ok(Error::InsufficientVaultBalance)));
    let res = s.client.try_withdraw(&s.admin, &0);
    assert_eq!(res, Err(Ok(Error::AmountNotPositive)));
}

#[test]
fn unknown_agent_is_rejected() {
    let s = setup();
    let res = s.client.try_pay(&s.stranger, &s.seller, &100_000, &memo(&s.env));
    assert_eq!(res, Err(Ok(Error::AgentNotFound)));
    let res = s.client.try_simulate_pay(&s.stranger, &s.seller, &100_000);
    assert_eq!(res, Err(Ok(Error::AgentNotFound)));
    assert!(s.client.get_policy(&s.stranger).is_none());
}

#[test]
fn pay_beyond_vault_balance_is_rejected() {
    let s = setup();
    s.client.withdraw(&s.admin, &9_900_000); // vault left with 100_000
    let res = s.client.try_pay(&s.agent, &s.seller, &200_000, &memo(&s.env));
    assert_eq!(res, Err(Ok(Error::InsufficientVaultBalance)));
    assert_eq!(s.token.balance(&s.seller), 0);
}

#[test]
fn revoked_allowlist_entry_blocks_payments() {
    let s = setup();
    assert!(s.client.is_allowed(&s.agent, &s.seller));
    s.client.set_allow(&s.agent, &s.seller, &false);
    assert!(!s.client.is_allowed(&s.agent, &s.seller));
    let res = s.client.try_pay(&s.agent, &s.seller, &100_000, &memo(&s.env));
    assert_eq!(res, Err(Ok(Error::RecipientNotAllowed)));
}

#[test]
fn agents_have_isolated_policies_and_allowlists() {
    let s = setup();
    let agent2 = Address::generate(&s.env);
    // Second agent: smaller caps, no allowlist entry for the seller yet.
    s.client.set_policy(&agent2, &500_000, &100_000, &0);
    let res = s.client.try_pay(&agent2, &s.seller, &50_000, &memo(&s.env));
    assert_eq!(res, Err(Ok(Error::RecipientNotAllowed)));
    s.client.set_allow(&agent2, &s.seller, &true);
    s.client.pay(&agent2, &s.seller, &100_000, &memo(&s.env));
    // Agent 1's quota is untouched by agent 2's spend, and vice versa.
    assert_eq!(s.client.get_policy(&s.agent).unwrap().spent_today, 0);
    assert_eq!(s.client.get_policy(&agent2).unwrap().spent_today, 100_000);
    assert_eq!(s.client.get_agents().len(), 2);
    // Pausing agent 2 does not pause agent 1.
    s.client.set_agent_active(&agent2, &false);
    s.client.pay(&s.agent, &s.seller, &100_000, &memo(&s.env));
}

#[test]
fn getters_and_extend_ttl_smoke() {
    let s = setup();
    assert_eq!(s.client.get_admin(), s.admin);
    assert!(!s.client.is_paused());
    assert_eq!(s.client.get_agents().len(), 1);
    s.client.extend_ttl();
    let res = s.client.try_set_agent_active(&s.stranger, &false);
    assert_eq!(res, Err(Ok(Error::AgentNotFound)));
}

#[test]
fn admin_and_agent_auth_are_required() {
    let s = setup();
    // Drop all mocked authorizations: admin functions and pay must fail
    // at require_auth instead of succeeding for an unauthenticated caller.
    s.env.set_auths(&[]);
    assert!(s.client.try_set_policy(&s.agent, &1, &1, &0).is_err());
    assert!(s.client.try_set_paused(&true).is_err());
    assert!(s.client.try_withdraw(&s.stranger, &1).is_err());
    assert!(s.client.try_pay(&s.agent, &s.seller, &100_000, &memo(&s.env)).is_err());
    // Nothing moved and the policy is unchanged.
    assert_eq!(s.client.vault_balance(), 10_000_000);
    assert_eq!(s.client.get_policy(&s.agent).unwrap().daily_cap, 10_000_000);
}
