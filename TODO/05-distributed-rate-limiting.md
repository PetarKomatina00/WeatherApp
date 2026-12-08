# Step 5: Shared Redis quotas

Status: DEFERRED. Recorded December 8, 2026. No implementation in this step.

## Goal

All backend replicas obey one provider budget and independent caller limits.
Single-flight prevents duplicate concurrent fetches for the same city; it does
not limit requests for many different cities or control total API-key usage.

## Decide before implementation

- [ ] Confirm actual provider/account quotas and billing constraints. Keep values
      configurable; do not assume a universal OpenWeather requests/minute limit.
- [ ] Define per-user, anonymous, route and provider policies independently. Select
      an anonymous identity only after defining trusted proxies; never trust an
      arbitrary client-supplied X-Forwarded-For header.
- [ ] Preserve the Lab's intentional 10/20/40/60 request experiment behavior. Separate
      experiment-creation quotas from its accepted request budget.
- [ ] Define status, retry behavior and failure policy: 429 + Retry-After for exhausted
      budgets; controlled 503 if a required Redis budget check cannot be performed.
- [ ] Document the accounting boundary. Caller quotas count incoming requests;
      provider quotas count actual outbound attempts, including failed attempts.
      Cache hits and followers do not spend provider quota.

## Proposed bounded implementation order

1. Redis primitive and real concurrent-client tests.
2. Global OpenWeather budget at the actual outbound adapter boundary.
3. HTTP error propagation and Lab/provider-denial integration.
4. Caller quotas once identity and exact limits are approved.
5. Claude/MCP budgets only after those paths are included in approved scope.

## Files and responsibilities

- [ ] Add `backend/src/redis_utility/rate_limit.rs`, register in its `mod.rs`.
      Use a sliding-window sorted set and Lua for atomic pruning, admission,
      insertion, TTL and retry-time calculation. Use Redis TIME, unique attempt IDs,
      namespaced/versioned keys and bounded operation timeouts.
- [ ] Add `backend/src/tests/rate_limit_test.rs` and register in `tests/mod.rs`.
- [ ] Integrate with `repositories/weather_repository.rs` and
      `redis_utility/distributed_weather.rs`: check only after cache recheck and
      leadership acquisition, immediately before the provider attempt.
- [ ] Never refund an already-sent attempt merely because the client timed out;
      provider processing may already have occurred.
- [ ] On quota rejection, release ownership safely and share a typed, bounded
      outcome with followers. Carry retry timing across Redis publication and HTTP
      mapping; do not disguise a quota failure as a generic provider outage.
      Review compatibility with existing cached error strings before changing format.
- [ ] Add `backend/src/request_limits.rs` for Rocket/caller identity and HTTP mapping.
      Keep Redis mechanics independent of Rocket and of lease ownership logic.
- [ ] Define configuration validation, quota key identity, retention and cardinality
      limits. Do not include raw provider API keys in Redis key names or logs.
- [ ] Add sanitized metrics for admits, denials, Redis failures and provider attempts.
      Define an explicit bounded fail-closed policy for expensive operations.

## Required proof

- [ ] First N attempts pass; additional concurrent attempts do not exceed N across
      three independent Redis clients/backend instances.
- [ ] Different callers are independent; different callers still share provider quota.
- [ ] Window expiry restores capacity, rejected requests do not extend denial
      forever, Redis keys expire, and unique IDs avoid sorted-set collisions.
- [ ] Retry-After is positive, correctly rounded and represents the relevant budget.
- [ ] Redis failure returns bounded errors and does not permit uncoordinated calls.
- [ ] A warm cache uses no provider quota; one cold-city leader spends one attempt;
      other cities still obey the same global budget.
- [ ] Quota rejection leaves no stuck lease and does not cause follower retry storms.
- [ ] Counted local HTTP provider verifies actual calls, not just limiter counters.
- [ ] HTTP tests cover status/body/Retry-After and document client retry behavior.
- [ ] Use isolated Redis and unique keys; never FLUSHDB/FLUSHALL on application data.

## Important limits and later learning

A Lua decision is atomic on its Redis primary, but failover/data loss can weaken
strict budget guarantees. Document that operational limitation. A sliding log has
memory cost proportional to accepted events; compare with token bucket/GCRA only
when requirements justify a different burst policy. Configure memory/eviction so
coordination and quota keys cannot silently disappear under cache pressure.

MCP currently bypasses Rust weather fetching. Until that path shares the same
budget, do not claim complete API-key protection. Three unrelated caller limits
are not a substitute for a global account-level budget. Redis Cluster, Streams,
and geospatial features remain separately approved learning tasks.
