#![no_std]

//! Saturn BlackHole Contract — 100% Immutable Permanent Token Sink.
//!
//! By design, this contract contains ZERO `upgrade()`, withdraw, transfer, approve,
//! or burn entrypoints. Tokens transferred to this contract remain in fixed `total_supply()`
//! forever while provably locked out of circulation.

use saturn_math::{INSTANCE_BUMP_AMOUNT, INSTANCE_LIFETIME_THRESHOLD};
use soroban_sdk::{contract, contractimpl, token, Address, Env};

#[contract]
pub struct BlackHole;

#[contractimpl]
impl BlackHole {
    /// Returns the permanently locked balance of `token` inside BlackHole.
    pub fn balance_of(env: Env, token: Address) -> i128 {
        env.storage()
            .instance()
            .extend_ttl(INSTANCE_LIFETIME_THRESHOLD, INSTANCE_BUMP_AMOUNT);
        let client = token::Client::new(&env, &token);
        client.balance(&env.current_contract_address())
    }

    /// Permanently returns `true` — this vault has zero upgrade or withdrawal paths.
    pub fn is_immutable(env: Env) -> bool {
        env.storage()
            .instance()
            .extend_ttl(INSTANCE_LIFETIME_THRESHOLD, INSTANCE_BUMP_AMOUNT);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_black_hole_is_immutable() {
        let env = Env::default();
        let id = env.register(BlackHole, ());
        let client = BlackHoleClient::new(&env, &id);
        assert!(client.is_immutable());
    }
}
