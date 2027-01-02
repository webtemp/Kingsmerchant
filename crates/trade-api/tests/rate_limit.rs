//! Rate-limit bucket tests: header sequences and request patterns → expected wait times.

use std::time::{Duration, Instant};

use trade_api::rate_limit::{Busy, RateLimiter};

const S: &str = "trade2/search";
const F: &str = "trade2/fetch";

fn ip_headers(limit: &str, state: &str) -> Vec<(String, String)> {
    policy_headers("trade-search-request-limit", limit, state)
}

fn policy_headers(policy: &str, limit: &str, state: &str) -> Vec<(String, String)> {
    vec![
        ("X-Rate-Limit-Policy".into(), policy.into()),
        ("X-Rate-Limit-Rules".into(), "Ip".into()),
        ("X-Rate-Limit-Ip".into(), limit.into()),
        ("X-Rate-Limit-Ip-State".into(), state.into()),
    ]
}

#[test]
fn parses_the_real_captured_limit_header() {
    let mut rl = RateLimiter::new();
    rl.observe(
        S,
        &ip_headers("5:10:60,15:60:300,30:300:1800", "1:10:0,1:60:0,1:300:0"),
        Instant::now(),
    );

    let buckets = rl.buckets(S);
    assert_eq!(buckets.len(), 3);
    assert_eq!(buckets[0].max, 5);
    assert_eq!(buckets[0].window, Duration::from_secs(10));
    assert_eq!(buckets[0].penalty, Duration::from_mins(1));
    assert_eq!(buckets[2].max, 30);
    assert_eq!(buckets[2].window, Duration::from_mins(5));
    assert_eq!(rl.policy(S), Some("trade-search-request-limit"));
}

#[test]
fn under_the_limit_never_waits() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    rl.observe(S, &ip_headers("5:10:60", "0:10:0"), t0);

    for i in 0..3 {
        rl.on_request(S, t0 + Duration::from_secs(i));
    }
    assert_eq!(rl.delay_for(S, t0 + Duration::from_secs(3)), Duration::ZERO);
}

#[test]
fn fifth_request_in_window_waits_for_the_oldest_to_age_out() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    rl.observe(S, &ip_headers("5:10:60", "0:10:0"), t0);

    for _ in 0..4 {
        rl.on_request(S, t0);
    }
    assert_eq!(rl.delay_for(S, t0), Duration::from_secs(10));
    assert_eq!(
        rl.delay_for(S, t0 + Duration::from_secs(3)),
        Duration::from_secs(7)
    );
    assert_eq!(
        rl.delay_for(S, t0 + Duration::from_secs(10)),
        Duration::ZERO
    );
}

#[test]
fn spread_requests_wait_only_until_the_oldest_relevant_one_expires() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    rl.observe(S, &ip_headers("5:10:60", "0:10:0"), t0);

    for i in 0..4 {
        rl.on_request(S, t0 + Duration::from_secs(i));
    }
    assert_eq!(
        rl.delay_for(S, t0 + Duration::from_secs(4)),
        Duration::from_secs(6)
    );
}

#[test]
fn the_tightest_bucket_dominates() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    rl.observe(S, &ip_headers("2:10:60,10:60:300", "0:10:0,0:60:0"), t0);

    rl.on_request(S, t0);
    rl.on_request(S, t0);
    assert_eq!(rl.delay_for(S, t0), Duration::from_secs(10));
}

#[test]
fn active_server_penalty_forces_a_wait() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    rl.observe(S, &ip_headers("5:10:60", "5:10:30"), t0);
    assert_eq!(rl.delay_for(S, t0), Duration::from_secs(30));
    assert_eq!(
        rl.delay_for(S, t0 + Duration::from_secs(12)),
        Duration::from_secs(18)
    );
}

#[test]
fn retry_after_header_on_429_is_honoured() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    let headers = vec![("Retry-After".to_string(), "8".to_string())];
    rl.observe(S, &headers, t0);
    assert_eq!(rl.delay_for(S, t0), Duration::from_secs(8));
}

#[test]
fn header_lookup_is_case_insensitive() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    let headers = vec![
        ("x-rate-limit-rules".to_string(), "ip".to_string()),
        ("x-rate-limit-ip".to_string(), "3:10:60".to_string()),
    ];
    rl.observe(S, &headers, t0);
    assert_eq!(rl.buckets(S).len(), 1);
    assert_eq!(rl.buckets(S)[0].max, 3);
}

#[test]
fn fetch_responses_do_not_erase_search_history() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    for i in 0..30 {
        let at = t0 + Duration::from_secs(i * 9);
        rl.on_request(S, at);
        rl.observe(
            S,
            &ip_headers("5:10:60,15:60:300,30:300:1800", "0:10:0,0:60:0,0:300:0"),
            at,
        );
        rl.on_request(F, at);
        rl.observe(
            F,
            &policy_headers(
                "trade-fetch-request-limit",
                "12:4:10,16:12:300",
                "0:4:0,0:12:0",
            ),
            at,
        );
    }
    let now = t0 + Duration::from_secs(29 * 9 + 1);
    assert_eq!(rl.policy(S), Some("trade-search-request-limit"));
    assert_eq!(rl.policy(F), Some("trade-fetch-request-limit"));
    assert!(rl.delay_for(S, now) > Duration::ZERO);
    assert_eq!(rl.delay_for(F, now), Duration::ZERO);
}

#[test]
fn routes_sharing_a_policy_share_hits() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    rl.on_request(S, t0);
    rl.on_request(F, t0);
    rl.observe(S, &ip_headers("3:10:60", "0:10:0"), t0);
    rl.observe(F, &ip_headers("3:10:60", "0:10:0"), t0);
    rl.on_request(S, t0);
    assert_eq!(rl.delay_for(F, t0), Duration::from_secs(10));
}

#[test]
fn hits_before_any_limit_is_known_are_kept() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    for _ in 0..5 {
        rl.on_request(S, t0);
    }
    rl.observe(S, &ip_headers("5:10:60", "0:10:0"), t0);
    assert_eq!(rl.delay_for(S, t0), Duration::from_secs(10));
}

#[test]
fn server_state_seeds_hits_we_did_not_send() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    rl.on_request(S, t0);
    rl.observe(S, &ip_headers("5:10:60,30:300:1800", "5:10:0,30:300:0"), t0);
    assert_eq!(rl.delay_for(S, t0), Duration::from_mins(5));

    let later = t0 + Duration::from_secs(4);
    rl.observe(
        S,
        &ip_headers("5:10:60,30:300:1800", "5:10:0,30:300:0"),
        later,
    );
    assert_eq!(rl.delay_for(S, later), Duration::from_secs(296));
}

#[test]
fn zero_max_bucket_is_ignored() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    rl.observe(S, &ip_headers("0:10:60,5:10:60", "0:10:0"), t0);
    assert_eq!(rl.buckets(S).len(), 1);
    rl.on_request(S, t0);
    assert_eq!(rl.delay_for(S, t0), Duration::ZERO);
}

#[test]
fn huge_header_values_are_capped_not_panicking() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    let mut headers = ip_headers(
        "1:18446744073709551615:18446744073709551615",
        "4294967295:18446744073709551615:18446744073709551615",
    );
    headers.push(("Retry-After".into(), "18446744073709551615".into()));
    rl.observe(S, &headers, t0);
    rl.on_request(S, t0);
    let cap = Duration::from_hours(1);
    assert_eq!(rl.delay_for(S, t0), cap);
    assert_eq!(rl.delay_before_next(t0), cap);
    rl.penalize(t0, Duration::MAX);
    rl.back_off(S, t0, Duration::MAX);
    assert_eq!(rl.delay_for(F, t0), cap);
}

#[test]
fn try_acquire_reserves_the_slot_it_grants() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    rl.observe(S, &ip_headers("2:10:60", "0:10:0"), t0);
    assert_eq!(rl.try_acquire(S, t0), Ok(()));
    assert_eq!(rl.try_acquire(S, t0), Ok(()));
    assert_eq!(rl.try_acquire(S, t0), Err(Duration::from_secs(10)));
    let after = t0 + Duration::from_secs(10);
    assert_eq!(rl.try_acquire(S, after), Ok(()));
    assert_eq!(rl.try_acquire(S, after), Ok(()));
    assert!(rl.try_acquire(S, after).is_err());
}

#[test]
fn a_burst_stops_short_of_the_advertised_limit() {
    let t0 = Instant::now();
    for (limit, expected) in [("1", 1), ("2", 2), ("5", 4), ("15", 13), ("30", 27)] {
        let mut rl = RateLimiter::new();
        rl.observe(S, &ip_headers(&format!("{limit}:10:60"), "0:10:0"), t0);
        let granted = (0..60).filter(|_| rl.try_acquire(S, t0).is_ok()).count();
        assert_eq!(granted, expected, "limit {limit}");
    }
}

#[test]
fn penalty_expiry_admits_only_what_the_bucket_allows() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    rl.observe(S, &ip_headers("2:10:60", "0:10:30"), t0);
    let expired = t0 + Duration::from_secs(30);
    let granted = (0..6)
        .filter(|_| rl.try_acquire(S, expired).is_ok())
        .count();
    assert_eq!(granted, 2);
}

#[test]
fn global_penalty_and_backoff_feed_the_overall_delay() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    rl.back_off(S, t0, Duration::from_secs(4));
    assert_eq!(rl.delay_for(S, t0), Duration::from_secs(4));
    assert_eq!(rl.delay_for(F, t0), Duration::ZERO);
    assert_eq!(rl.delay_before_next(t0), Duration::from_secs(4));
    assert_eq!(rl.penalty_until(t0), Some(t0 + Duration::from_secs(4)));

    rl.penalize(t0, Duration::from_secs(30));
    assert_eq!(rl.delay_for(F, t0), Duration::from_secs(30));
    assert_eq!(rl.penalty_until(t0), Some(t0 + Duration::from_secs(30)));
    assert_eq!(rl.penalty_until(t0 + Duration::from_secs(30)), None);
}

#[test]
fn a_full_bucket_is_not_a_penalty() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    rl.observe(S, &ip_headers("1:10:60", "0:10:0"), t0);
    rl.try_acquire(S, t0).unwrap();
    assert_eq!(rl.delay_for(S, t0), Duration::from_secs(10));
    assert_eq!(rl.penalty_until(t0), None);
}

#[test]
fn windows_longer_than_an_hour_are_not_clamped() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    rl.observe(S, &ip_headers("2:7200:60", "0:7200:0"), t0);
    assert_eq!(rl.buckets(S)[0].window, Duration::from_hours(2));
    rl.on_request(S, t0);
    rl.on_request(S, t0);
    assert_eq!(rl.delay_for(S, t0), Duration::from_hours(1));
    assert_eq!(
        rl.delay_for(S, t0 + Duration::from_secs(3601)),
        Duration::from_secs(3599)
    );
    assert_eq!(
        rl.delay_for(S, t0 + Duration::from_hours(2)),
        Duration::ZERO
    );
}

#[test]
fn first_response_of_a_shared_policy_does_not_double_count_in_flight_hits() {
    let t0 = Instant::now();
    let t1 = t0 + Duration::from_secs(1);
    let mut rl = RateLimiter::new();
    rl.on_request(S, t0);
    rl.on_request(F, t0);
    rl.observe(S, &ip_headers("4:10:60", "2:10:0"), t1);
    rl.observe(F, &ip_headers("4:10:60", "2:10:0"), t1);
    assert_eq!(rl.delay_for(F, t1), Duration::ZERO);
    rl.on_request(S, t1);
    assert_eq!(rl.delay_for(F, t1), Duration::from_secs(9));
}

#[test]
fn absorbed_hits_sent_after_the_seed_still_count() {
    let t0 = Instant::now();
    let t1 = t0 + Duration::from_secs(1);
    let mut rl = RateLimiter::new();
    rl.on_request(S, t0);
    rl.on_request(F, t0);
    rl.observe(S, &ip_headers("3:10:60", "2:10:0"), t1);
    rl.on_request(F, t1);
    rl.observe(F, &ip_headers("3:10:60", "3:10:0"), t1);
    assert_eq!(rl.delay_for(F, t1), Duration::from_secs(9));
}

#[test]
fn release_frees_the_reserved_slot() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    rl.observe(S, &ip_headers("1:10:60", "0:10:0"), t0);
    rl.try_acquire(S, t0).unwrap();
    rl.release(S, t0);
    assert_eq!(rl.try_acquire(S, t0), Ok(()));
    assert!(rl.try_acquire(S, t0).is_err());
}

#[test]
fn background_work_leaves_half_of_every_bucket_free() {
    let t0 = Instant::now();
    for (limit, expected) in [
        ("1", 1),
        ("2", 1),
        ("3", 1),
        ("4", 2),
        ("5", 2),
        ("15", 7),
        ("30", 15),
    ] {
        let mut rl = RateLimiter::new();
        rl.observe(S, &ip_headers(&format!("{limit}:10:60"), "0:10:0"), t0);
        let granted = |_: &i32| rl.try_acquire_spare(S, &[F], t0).is_ok();
        assert_eq!((0..60).filter(granted).count(), expected, "limit {limit}");
    }
}

#[test]
fn background_work_looks_at_every_bucket_and_the_other_policies() {
    let t0 = Instant::now();
    let mut rl = RateLimiter::new();
    assert_eq!(rl.try_acquire_spare(S, &[F], t0), Ok(()), "none known");
    rl.observe(S, &ip_headers("50:10:60,8:60:60", "1:10:0,1:60:0"), t0);
    let fetches = policy_headers("trade-fetch-request-limit", "4:20:60", "3:20:0");
    rl.observe(F, &fetches, t0);
    let full = Err(Busy::Full(Duration::from_secs(20)));
    assert_eq!(rl.try_acquire_spare(S, &[F], t0), full, "fetches");

    let t1 = t0 + Duration::from_secs(20);
    for _ in 0..3 {
        assert_eq!(rl.try_acquire_spare(S, &[F], t1), Ok(()));
    }
    let full = Err(Busy::Full(Duration::from_secs(40)));
    assert_eq!(rl.try_acquire_spare(S, &[F], t1), full, "the longer window");
    assert_eq!(rl.try_acquire_spare(F, &[], t1), Ok(()), "only its own");
    assert_eq!(rl.try_acquire(S, t1), Ok(()), "the user still may");
}

#[test]
fn background_work_tells_a_lockout_from_a_full_bucket() {
    let t0 = Instant::now();
    let lockout = Err(Busy::Lockout(Duration::from_secs(30)));
    let mut rl = RateLimiter::new();
    rl.penalize(t0, Duration::from_secs(30));
    assert_eq!(rl.try_acquire_spare(S, &[F], t0), lockout);
    for locked in [S, F] {
        let mut rl = RateLimiter::new();
        rl.back_off(locked, t0, Duration::from_secs(30));
        assert_eq!(rl.try_acquire_spare(S, &[F], t0), lockout, "{locked}");
    }
}
