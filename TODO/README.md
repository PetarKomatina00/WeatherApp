# Deferred production work

Updated December 8, 2026. This directory is the repository-wide backlog.
The numbering follows the six-step security/production plan, not its substeps.

- [04 - External-call reliability and Claude](04-external-calls-and-claude.md): deferred; implementation is not authorized yet.
- [05 - Distributed Redis quotas](05-distributed-rate-limiting.md): deferred; implementation is not authorized yet.

Browser/OAuth hardening from step 3 is documented in
[docs/browser-security.md](../docs/browser-security.md). Step 6 (production network
and container hardening) is currently a proposal awaiting approval. Recording
these items does not resume paused trip, crawler or RAG development.

Before starting an item, inspect current code, confirm its bounded scope and
configuration, write failing tests, implement, verify, explain, then commit and
push only that completed problem under the user's standing authorization.

## Combined campsite search and weather

- [Combined campsite search and weather](camping-weather-orchestration.md): agreed
  problems, proposed solutions and small delivery steps.
- [Interactive weather presentation options](previews/camping-weather-options.html):
  three standalone UI proposals using fictional demonstration data.
- Static illustrations: [daily cards](previews/weather-option-1.png),
  [stay calendar](previews/weather-option-2.png),
  [weather timeline](previews/weather-option-3.png).

The user selected option 1; the daily-card application implementation and its
verification are recorded in the task document. These original previews do not
call providers, change application behavior, or represent live weather.

The PNGs are drawn UI illustrations, not browser screenshots. Browser execution
for screenshot/interaction checks was declined. The HTML script received syntax
checking, but browser interactions have not been verified in this step.
Regenerate PNGs with `python3 TODO/previews/render_options.py` (Pillow required).
