# Kingsmerchant

## Live trade-site requests: stay under the rate limit

The limits are per IP, so test requests eat into the budget of the user's running app.

`POST /api/trade2/search` limits (`x-rate-limit-ip`, seen December 2026):

| Requests | Within | Lockout |
|---|---|---|
| 5 | 10 s | 1 min |
| 15 | 60 s | 5 min |
| 30 | 5 min | **30 min** |
| 600 | 6 h | 1 h |

Rules for manual and scripted searches (curl, examples, tests against the live site):

- Use at most half: **one search every 20 s, at most 15 in any 5 minutes**, counted across all commands. Never run them in parallel.
- Print the headers (`curl -i`) and read `x-rate-limit-ip-state` (`used:window:lockout left`). It includes the app's own searches. Stop when any window is half used.
- On a 429, stop and wait the full `Retry-After`. Never retry early.
- Plan first: check the cached definitions in `~/.cache/kingsmerchant/definitions/` and the preview's request body before searching live. Combine questions into few searches.
- Other endpoints (`fetch`, `exchange`) have their own limits: read their headers.
