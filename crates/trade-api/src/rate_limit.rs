//! Rate-limit bucket tracking from `X-Rate-Limit-*` headers, one state per policy.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

const MAX_WAIT: Duration = Duration::from_hours(1);

/// One advertised limit: at most `max` requests per `window`, else `penalty` ban.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bucket {
    pub max: u32,
    pub window: Duration,
    pub penalty: Duration,
}

impl Bucket {
    // Spare requests for clock skew and the user's own browser.
    fn allowance(&self) -> u32 {
        self.max - self.max.div_ceil(10).min(self.max / 3)
    }

    fn half(&self) -> u32 {
        self.max / 2 + 1
    }

    fn half_afterwards(&self) -> u32 {
        (self.max / 2).max(1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    Full(Duration),
    Lockout(Duration),
}

#[derive(Debug)]
struct Tracked {
    rule: String,
    bucket: Bucket,
    unseen: VecDeque<(Instant, u32)>,
}

#[derive(Debug, Default)]
struct Policy {
    buckets: Vec<Tracked>,
    hits: VecDeque<Instant>,
    penalty_until: Option<Instant>,
}

/// Tracks request history per `X-Rate-Limit-Policy`, keyed by route until the policy is known.
#[derive(Debug, Default)]
pub struct RateLimiter {
    routes: HashMap<String, String>,
    policies: HashMap<String, Policy>,
    penalty_until: Option<Instant>,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn buckets(&self, key: &str) -> Vec<Bucket> {
        self.policies
            .get(self.target(key))
            .map_or_default(|p| p.buckets.iter().map(|t| t.bucket).collect())
    }

    pub fn policy(&self, key: &str) -> Option<&str> {
        self.routes.get(key).map(String::as_str)
    }

    /// Fold a response's rate-limit headers into the state of `key`'s policy.
    pub fn observe(&mut self, key: &str, headers: &[(String, String)], now: Instant) {
        if let Some(name) = header(headers, "x-rate-limit-policy")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            self.route(key, name);
        }
        let policy = self.policy_mut(key);

        let rules: Vec<String> = header(headers, "x-rate-limit-rules").map_or_default(|v| {
            v.split(',')
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .collect()
        });

        let mut buckets = Vec::new();
        let mut penalty = Duration::ZERO;
        for rule in rules {
            let states = header(headers, &format!("x-rate-limit-{rule}-state"))
                .map_or_default(parse_triples);
            for &(_, _, active) in &states {
                penalty = penalty.max(active);
            }
            let Some(spec) = header(headers, &format!("x-rate-limit-{rule}")) else {
                continue;
            };
            for bucket in parse_buckets(spec) {
                let unseen = policy
                    .buckets
                    .iter_mut()
                    .find(|t| t.rule == rule && t.bucket.window == bucket.window)
                    .map_or_default(|t| std::mem::take(&mut t.unseen));
                let mut tracked = Tracked {
                    rule: rule.clone(),
                    bucket,
                    unseen,
                };
                if let Some(&(count, _, _)) = states.iter().find(|s| s.1 == bucket.window) {
                    tracked.seed(&policy.hits, count, now);
                }
                buckets.push(tracked);
            }
        }
        if !buckets.is_empty() {
            policy.buckets = buckets;
        }

        if let Some(retry) = header(headers, "retry-after").and_then(parse_retry_after) {
            penalty = penalty.max(retry);
        }
        extend(&mut policy.penalty_until, now, penalty);
        policy.prune(now);
    }

    pub fn try_acquire(&mut self, key: &str, now: Instant) -> Result<(), Duration> {
        let wait = self.delay_for(key, now);
        if !wait.is_zero() {
            return Err(wait);
        }
        self.on_request(key, now);
        Ok(())
    }

    // Leaves half of every known bucket unused, those of `others` before the request.
    pub fn try_acquire_spare(
        &mut self,
        key: &str,
        others: &[&str],
        now: Instant,
    ) -> Result<(), Busy> {
        let lockouts = others.iter().map(|k| self.lockout(k, now));
        let lockout = lockouts.fold(self.lockout(key, now), Duration::max);
        if !lockout.is_zero() {
            return Err(Busy::Lockout(lockout));
        }
        let own = self.delay_within(key, now, Bucket::half_afterwards);
        let waits = others
            .iter()
            .map(|k| self.delay_within(k, now, Bucket::half));
        let wait = waits.fold(own, Duration::max);
        if !wait.is_zero() {
            return Err(Busy::Full(wait));
        }
        self.on_request(key, now);
        Ok(())
    }

    fn lockout(&self, key: &str, now: Instant) -> Duration {
        let own = self.policies.get(self.target(key));
        let until = own.and_then(|p| p.penalty_until).max(self.penalty_until);
        remaining(until, now)
    }

    pub fn on_request(&mut self, key: &str, now: Instant) {
        let policy = self.policy_mut(key);
        policy.hits.push_back(now);
        policy.prune(now);
    }

    pub fn release(&mut self, key: &str, at: Instant) {
        let hits = &mut self.policy_mut(key).hits;
        if let Some(i) = hits.iter().rposition(|&t| t == at) {
            hits.remove(i);
        }
    }

    /// Impose a hard cooldown on every route (e.g. after a Cloudflare bot-check).
    pub fn penalize(&mut self, now: Instant, cooldown: Duration) {
        extend(&mut self.penalty_until, now, cooldown);
    }

    pub fn back_off(&mut self, key: &str, now: Instant, cooldown: Duration) {
        extend(&mut self.policy_mut(key).penalty_until, now, cooldown);
    }

    /// How long to wait before the next `key` request is safe; `ZERO` means fire now.
    pub fn delay_for(&self, key: &str, now: Instant) -> Duration {
        self.delay_within(key, now, Bucket::allowance)
    }

    fn delay_within(&self, key: &str, now: Instant, most: fn(&Bucket) -> u32) -> Duration {
        let global = remaining(self.penalty_until, now);
        self.policies
            .get(self.target(key))
            .map_or(global, |p| global.max(p.delay(now, most)))
    }

    /// The longest wait any route currently faces.
    pub fn delay_before_next(&self, now: Instant) -> Duration {
        self.policies
            .values()
            .map(|p| p.delay(now, Bucket::allowance))
            .fold(remaining(self.penalty_until, now), Duration::max)
    }

    pub fn penalty_until(&self, now: Instant) -> Option<Instant> {
        self.policies
            .values()
            .map(|p| p.penalty_until)
            .fold(self.penalty_until, Option::max)
            .filter(|&t| t > now)
    }

    fn target<'a>(&'a self, key: &'a str) -> &'a str {
        self.routes.get(key).map_or(key, String::as_str)
    }

    fn policy_mut(&mut self, key: &str) -> &mut Policy {
        let name = self.target(key).to_string();
        self.policies.entry(name).or_default()
    }

    fn route(&mut self, key: &str, name: &str) {
        if self.routes.get(key).is_some_and(|n| n == name) {
            return;
        }
        let first = self
            .routes
            .insert(key.to_string(), name.to_string())
            .is_none();
        if first {
            if let Some(provisional) = self.policies.remove(key) {
                self.policies
                    .entry(name.to_string())
                    .or_default()
                    .absorb(provisional);
            }
        }
    }
}

impl Policy {
    fn delay(&self, now: Instant, most: fn(&Bucket) -> u32) -> Duration {
        self.buckets
            .iter()
            .map(|t| t.delay(&self.hits, now, most(&t.bucket)))
            .fold(remaining(self.penalty_until, now), Duration::max)
    }

    fn prune(&mut self, now: Instant) {
        let horizon = self
            .buckets
            .iter()
            .map(|t| t.bucket.window)
            .max()
            .unwrap_or(MAX_WAIT);
        if let Some(cutoff) = now.checked_sub(horizon) {
            while self.hits.front().is_some_and(|&t| t <= cutoff) {
                self.hits.pop_front();
            }
        }
        for tracked in &mut self.buckets {
            if let Some(cutoff) = now.checked_sub(tracked.bucket.window) {
                tracked.unseen.retain(|&(at, _)| at > cutoff);
            }
        }
    }

    fn absorb(&mut self, other: Policy) {
        for tracked in &mut self.buckets {
            for &hit in &other.hits {
                tracked.discount(hit);
            }
        }
        self.hits.extend(other.hits);
        self.hits.make_contiguous().sort_unstable();
        if self.buckets.is_empty() {
            self.buckets = other.buckets;
        }
        if let Some(until) = other.penalty_until {
            if self.penalty_until.is_none_or(|t| t < until) {
                self.penalty_until = Some(until);
            }
        }
    }
}

impl Tracked {
    fn live(&self, at: Instant, now: Instant) -> bool {
        now.checked_sub(self.bucket.window)
            .is_none_or(|start| at > start)
    }

    fn seed(&mut self, hits: &VecDeque<Instant>, server: u32, now: Instant) {
        let known = hits.iter().filter(|&&t| self.live(t, now)).count() as u64
            + self
                .unseen
                .iter()
                .filter(|&&(t, _)| self.live(t, now))
                .map(|&(_, n)| u64::from(n))
                .sum::<u64>();
        let missing = u64::from(server).saturating_sub(known);
        if missing > 0 {
            self.unseen
                .push_back((now, u32::try_from(missing).unwrap_or(u32::MAX)));
        }
    }

    // A seed taken after `hit` may already count it.
    fn discount(&mut self, hit: Instant) {
        let Some(i) = self
            .unseen
            .iter()
            .position(|&(at, _)| at >= hit && self.live(hit, at))
        else {
            return;
        };
        self.unseen[i].1 -= 1;
        if self.unseen[i].1 == 0 {
            self.unseen.remove(i);
        }
    }

    fn delay(&self, hits: &VecDeque<Instant>, now: Instant, most: u32) -> Duration {
        let mut events: Vec<(Instant, u64)> = hits
            .iter()
            .filter(|&&t| self.live(t, now))
            .map(|&t| (t, 1))
            .chain(
                self.unseen
                    .iter()
                    .filter(|&&(t, _)| self.live(t, now))
                    .map(|&(t, n)| (t, u64::from(n))),
            )
            .collect();
        let total: u64 = events.iter().map(|e| e.1).sum();
        let max = u64::from(most);
        if total < max {
            return Duration::ZERO;
        }
        events.sort_unstable_by_key(|e| e.0);
        let mut excess = total - max + 1;
        for (at, n) in events {
            if n >= excess {
                return at
                    .checked_add(self.bucket.window)
                    .map_or(MAX_WAIT, |ready| {
                        ready.saturating_duration_since(now).min(MAX_WAIT)
                    });
            }
            excess -= n;
        }
        Duration::ZERO
    }
}

fn remaining(until: Option<Instant>, now: Instant) -> Duration {
    until.map_or(Duration::ZERO, |t| t.saturating_duration_since(now))
}

fn extend(slot: &mut Option<Instant>, now: Instant, wait: Duration) {
    if wait.is_zero() {
        return;
    }
    let Some(until) = now.checked_add(wait.min(MAX_WAIT)) else {
        return;
    };
    if slot.is_none_or(|t| t < until) {
        *slot = Some(until);
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn parse_triples(spec: &str) -> Vec<(u32, Duration, Duration)> {
    spec.split(',')
        .filter_map(|part| {
            let mut it = part.split(':');
            let first = it.next()?.trim().parse().ok()?;
            let window = secs(it.next()?)?;
            let penalty = secs(it.next()?)?.min(MAX_WAIT);
            Some((first, window, penalty))
        })
        .collect()
}

fn parse_buckets(spec: &str) -> Vec<Bucket> {
    parse_triples(spec)
        .into_iter()
        .filter(|&(max, window, _)| max > 0 && !window.is_zero())
        .map(|(max, window, penalty)| Bucket {
            max,
            window,
            penalty,
        })
        .collect()
}

fn secs(value: &str) -> Option<Duration> {
    value.trim().parse().ok().map(Duration::from_secs)
}

fn parse_retry_after(value: &str) -> Option<Duration> {
    secs(value).map(|d| d.min(MAX_WAIT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowance_keeps_a_margin_but_never_hits_zero() {
        let allowance = |max| {
            Bucket {
                max,
                window: Duration::from_secs(10),
                penalty: Duration::ZERO,
            }
            .allowance()
        };
        assert_eq!(
            [1, 2, 3, 5, 10, 12, 15, 16, 30, 100].map(allowance),
            [1, 2, 2, 4, 9, 10, 13, 14, 27, 90]
        );
        assert!((1..500).all(|max| (1..=max).contains(&allowance(max))));
        assert_eq!(allowance(u32::MAX), u32::MAX - u32::MAX.div_ceil(10));
    }
}
