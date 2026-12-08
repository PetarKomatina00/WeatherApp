# Step 4: Bound external calls and harden Claude integration

Status: DEFERRED. Recorded December 8, 2026. No implementation in this step.

## Goal and current boundaries

A slow, failing or malformed external service must not occupy application
resources indefinitely, expose internal details or cause uncontrolled spending.

The Rust weather adapter and car router already have timeouts and response-size
limits. Audit and preserve them instead of implementing a second parallel path.
Claude-specific changes were explicitly excluded from browser hardening (step 3).
Python currently stores conversation state in process memory, calls a synchronous
Anthropic client from async methods, and has an unbounded tool loop. MCP weather
calls OpenWeather directly, bypassing Rust Redis coordination. These are remaining
issues, not completed work.

## Work packages

- [ ] Inventory Rust -> Python, Python -> Anthropic, Python -> MCP, MCP -> weather,
      Rust -> weather and Rust -> OSRM boundaries. Define connection, operation and
      overall deadlines, response-size limits, request-size limits and cancellation.
- [ ] Update `backend/src/repositories/claude_repository.rs`: reuse a configured HTTP
      client, bound connect/request duration and response bytes, handle non-2xx,
      malformed JSON and transport failures without exposing bodies or secrets.
- [ ] Update `backend/src/rocket_routes/claude_route.rs` and shared contracts: stable
      JSON errors and HTTP statuses. Avoid string-matching arbitrary error messages.
      Coordinate the frontend error behavior with any contract changes.
- [ ] Replace blocking Anthropic calls in `python_claude/src/claude_client.py` and
      `services/chat_service.py` with async calls. Bound SDK retries, total turn time,
      model output tokens, input context size, concurrent turns and tool iterations.
- [ ] Make tool-result parsing robust: handle multiple text blocks, tool errors,
      empty output, invalid arguments and partial/cancelled turns. Avoid leaving
      unmatched tool-use/result messages in conversation history after failure.
- [ ] Preserve MCP enable/disable behavior. Centralize weather fetching through the
      existing coordinated Rust weather path, with explicit internal authorization.
      Do not expose an unguarded internal endpoint just to connect the services.
- [ ] Use HTTPS for external provider calls, explicit timeouts and secret-safe errors.
      Align MCP's weather schema with required location and observation timestamps.
- [ ] Complete deferred Claude browser protection: CSRF policy for its authenticated
      write route and the matching frontend header, without breaking credentials or
      CORS. Reuse the step-3 policy rather than implementing a second mechanism.
- [ ] Remove prompt, token, tool payload, conversation and private-location logging
      in Rust, Python and `frontend/src/api/chat.rs`. Log sanitized operation IDs,
      statuses, durations and usage instead.
- [ ] Define retries carefully. Do not blindly retry a generation whose outcome is
      unknown; use idempotency/run state where supported to prevent duplicate work.
- [ ] Design conversation persistence as a separately approved work package:
      PostgreSQL conversations/messages/runs, server-enforced ownership, distinct
      conversation IDs, bounded context, concurrent-turn policy and deletion.
      Do not treat the current process-local dictionary as durable history.

## Proof before completion

- [ ] RED/GREEN adapter tests for slow, unreachable, oversized and invalid responses.
- [ ] Concurrent Python requests demonstrate that one slow model call does not
      block all unrelated work on the event loop.
- [ ] Repeated tool requests terminate at the configured limit/deadline.
- [ ] Cancellation and tool failures leave a recoverable conversation state.
- [ ] MCP enabled/disabled, correct-city lookup and stale/different-city context
      have explicit tests; no invented weather is reported as current data.
- [ ] MCP weather requests use the shared cache/single-flight path, with counted
      provider calls across multiple backend clients.
- [ ] Browser tests cover loading, failure/retry, CSRF headers and Markdown behavior.
- [ ] Captured logs exclude fixture secrets, prompts and location payloads.
- [ ] Document which checks use mocks and which actually contact services. Live
      Anthropic/OpenWeather checks require explicit controlled usage and budgets.

## Not part of this item by default

RAG, crawlers, model fine-tuning, route scoring and a new vector database require
separate proposals. Persistent history does not by itself require RAG. Network
permissions for a future MCP -> Rust path must be reconciled with step 6.
