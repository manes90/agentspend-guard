#![no_std]
//! AgentSpend Guard — a Soroban vault that lets an AI agent pay for
//! services on its own, inside hard on-chain limits set by the owner:
//! per-agent daily cap, per-transaction cap, recipient allowlist,
//! expiry, per-agent pause and a global kill switch. Every payment
//! emits an auditable `pay` event (the receipt).
//!
//! The agent never holds funds. A leaked agent key can spend at most
//! the daily cap, and only to allowlisted recipients.

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, token, Address, Env,
    String, Vec,
};

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    Paused = 1,
    AgentNotFound = 2,
    AgentInactive = 3,
    PolicyExpired = 4,
    AmountNotPositive = 5,
    OverPerTxCap = 6,
    RecipientNotAllowed = 7,
    OverDailyCap = 8,
    InsufficientVaultBalance = 9,
    Unauthorized = 10,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Policy {
    pub daily_cap: i128,
    pub per_tx_cap: i128,
    pub spent_today: i128,
    pub day_index: u64,
    pub expires_at: u64, // unix seconds; 0 = never expires
    pub active: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Receipt {
    pub agent: Address,
    pub recipient: Address,
    pub amount: i128,
    pub spent_today: i128,
    pub daily_cap: i128,
    pub remaining_today: i128,
}

/// Auditable payment receipt event.
#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pay {
    #[topic]
    pub agent: Address,
    pub recipient: Address,
    pub amount: i128,
    pub memo: String,
    pub spent_today: i128,
    pub daily_cap: i128,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Token,
    Paused,
    Policy(Address),
    Allow(Address, Address),
    AgentList,
}

const DAY_SECONDS: u64 = 86_400;
// ~5s ledgers: extend instance TTL to roughly 29 days when below ~6 days.
const TTL_THRESHOLD: u32 = 100_000;
const TTL_EXTEND_TO: u32 = 500_000;

#[contract]
pub struct AgentSpendGuard;

#[contractimpl]
impl AgentSpendGuard {
    pub fn __constructor(env: Env, admin: Address, token: Address) {
        env.storage().instance().set(&DataKey::Admin, &admin);
        env.storage().instance().set(&DataKey::Token, &token);
        env.storage().instance().set(&DataKey::Paused, &false);
        env.storage()
            .instance()
            .set(&DataKey::AgentList, &Vec::<Address>::new(&env));
    }

    // ---------- owner (admin) ----------

    /// Create or update an agent policy. Updating mid-day never resets
    /// what the agent already spent today.
    pub fn set_policy(
        env: Env,
        agent: Address,
        daily_cap: i128,
        per_tx_cap: i128,
        expires_at: u64,
    ) {
        Self::require_admin(&env);
        let key = DataKey::Policy(agent.clone());
        let existing: Option<Policy> = env.storage().persistent().get(&key);
        let (spent_today, day_index, active) = match &existing {
            Some(p) => (p.spent_today, p.day_index, p.active),
            None => (0, Self::today(&env), true),
        };
        if existing.is_none() {
            let mut agents = Self::get_agents(env.clone());
            agents.push_back(agent.clone());
            env.storage().instance().set(&DataKey::AgentList, &agents);
        }
        let policy = Policy {
            daily_cap,
            per_tx_cap,
            spent_today,
            day_index,
            expires_at,
            active,
        };
        env.storage().persistent().set(&key, &policy);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
    }

    pub fn set_allow(env: Env, agent: Address, recipient: Address, allowed: bool) {
        Self::require_admin(&env);
        let key = DataKey::Allow(agent, recipient);
        env.storage().persistent().set(&key, &allowed);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
    }

    /// Pause or resume a single agent without touching the others.
    pub fn set_agent_active(env: Env, agent: Address, active: bool) -> Result<(), Error> {
        Self::require_admin(&env);
        let key = DataKey::Policy(agent);
        let mut policy: Policy = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(Error::AgentNotFound)?;
        policy.active = active;
        env.storage().persistent().set(&key, &policy);
        Ok(())
    }

    /// Global kill switch.
    pub fn set_paused(env: Env, paused: bool) {
        Self::require_admin(&env);
        env.storage().instance().set(&DataKey::Paused, &paused);
    }

    pub fn withdraw(env: Env, to: Address, amount: i128) -> Result<(), Error> {
        Self::require_admin(&env);
        if amount <= 0 {
            return Err(Error::AmountNotPositive);
        }
        if Self::vault_balance(env.clone()) < amount {
            return Err(Error::InsufficientVaultBalance);
        }
        Self::token_client(&env).transfer(&env.current_contract_address(), &to, &amount);
        Ok(())
    }

    /// Keep the contract (and its policies) from being archived.
    pub fn extend_ttl(env: Env) {
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);
        for agent in Self::get_agents(env.clone()).iter() {
            let key = DataKey::Policy(agent);
            if env.storage().persistent().has(&key) {
                env.storage()
                    .persistent()
                    .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
            }
        }
    }

    // ---------- agent ----------

    /// Pay `recipient` from the vault, if the agent's policy allows it.
    /// Only the agent itself may spend its quota.
    pub fn pay(
        env: Env,
        agent: Address,
        recipient: Address,
        amount: i128,
        memo: String,
    ) -> Result<Receipt, Error> {
        agent.require_auth();
        let (mut policy, receipt) = Self::validate(&env, &agent, &recipient, amount)?;
        Self::token_client(&env).transfer(
            &env.current_contract_address(),
            &recipient,
            &amount,
        );
        policy.spent_today = receipt.spent_today;
        policy.day_index = Self::today(&env);
        env.storage()
            .persistent()
            .set(&DataKey::Policy(agent.clone()), &policy);
        Pay {
            agent,
            recipient,
            amount,
            memo,
            spent_today: receipt.spent_today,
            daily_cap: receipt.daily_cap,
        }
        .publish(&env);
        Ok(receipt)
    }

    // ---------- read-only (dashboard + policy simulator) ----------

    /// Same checks as `pay`, no transfer. Answers "would this pass,
    /// and if not, why" before an agent ever runs.
    pub fn simulate_pay(
        env: Env,
        agent: Address,
        recipient: Address,
        amount: i128,
    ) -> Result<Receipt, Error> {
        let (_policy, receipt) = Self::validate(&env, &agent, &recipient, amount)?;
        Ok(receipt)
    }

    pub fn get_policy(env: Env, agent: Address) -> Option<Policy> {
        let mut policy: Policy = env.storage().persistent().get(&DataKey::Policy(agent))?;
        // Report today's effective spend, not a stale day's.
        if policy.day_index != Self::today(&env) {
            policy.spent_today = 0;
            policy.day_index = Self::today(&env);
        }
        Some(policy)
    }

    pub fn get_agents(env: Env) -> Vec<Address> {
        env.storage()
            .instance()
            .get(&DataKey::AgentList)
            .unwrap_or_else(|| Vec::new(&env))
    }

    pub fn is_allowed(env: Env, agent: Address, recipient: Address) -> bool {
        env.storage()
            .persistent()
            .get(&DataKey::Allow(agent, recipient))
            .unwrap_or(false)
    }

    pub fn vault_balance(env: Env) -> i128 {
        Self::token_client(&env).balance(&env.current_contract_address())
    }

    pub fn is_paused(env: Env) -> bool {
        env.storage()
            .instance()
            .get(&DataKey::Paused)
            .unwrap_or(false)
    }

    pub fn get_admin(env: Env) -> Address {
        env.storage().instance().get(&DataKey::Admin).unwrap()
    }

    pub fn get_token(env: Env) -> Address {
        env.storage().instance().get(&DataKey::Token).unwrap()
    }
}

impl AgentSpendGuard {
    fn today(env: &Env) -> u64 {
        env.ledger().timestamp() / DAY_SECONDS
    }

    fn require_admin(env: &Env) {
        let admin: Address = env.storage().instance().get(&DataKey::Admin).unwrap();
        admin.require_auth();
    }

    fn token_client(env: &Env) -> token::Client<'_> {
        let token: Address = env.storage().instance().get(&DataKey::Token).unwrap();
        token::Client::new(env, &token)
    }

    /// All policy checks, in order. Returns the (day-reset) policy and
    /// the receipt the payment would produce.
    fn validate(
        env: &Env,
        agent: &Address,
        recipient: &Address,
        amount: i128,
    ) -> Result<(Policy, Receipt), Error> {
        if Self::is_paused(env.clone()) {
            return Err(Error::Paused);
        }
        let mut policy: Policy = env
            .storage()
            .persistent()
            .get(&DataKey::Policy(agent.clone()))
            .ok_or(Error::AgentNotFound)?;
        if !policy.active {
            return Err(Error::AgentInactive);
        }
        if policy.expires_at != 0 && env.ledger().timestamp() >= policy.expires_at {
            return Err(Error::PolicyExpired);
        }
        if amount <= 0 {
            return Err(Error::AmountNotPositive);
        }
        if amount > policy.per_tx_cap {
            return Err(Error::OverPerTxCap);
        }
        if !Self::is_allowed(env.clone(), agent.clone(), recipient.clone()) {
            return Err(Error::RecipientNotAllowed);
        }
        if policy.day_index != Self::today(env) {
            policy.spent_today = 0;
            policy.day_index = Self::today(env);
        }
        let new_spent = policy
            .spent_today
            .checked_add(amount)
            .ok_or(Error::OverDailyCap)?;
        if new_spent > policy.daily_cap {
            return Err(Error::OverDailyCap);
        }
        if Self::vault_balance(env.clone()) < amount {
            return Err(Error::InsufficientVaultBalance);
        }
        let receipt = Receipt {
            agent: agent.clone(),
            recipient: recipient.clone(),
            amount,
            spent_today: new_spent,
            daily_cap: policy.daily_cap,
            remaining_today: policy.daily_cap - new_spent,
        };
        Ok((policy, receipt))
    }
}

mod test;
