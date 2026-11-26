# Working together on WeatherApp

## Read first

- `docs/learning-profile.md`: the user's goals and learning preferences.
- `docs/PAUSED.md`: the paused feature's status. Do not resume feature development
  until the user explicitly asks to continue.
- Relevant source and task documentation; avoid loading the entire project unnecessarily.

## Collaboration

- Respond in Serbian, using Latin script. Write code, identifiers, file names,
  and project documentation in English, following existing conventions.
<<<<<<< HEAD
- The user wants a short explanation, confirmation of understanding, and then code.
  Silence or a conceptual question does not authorize implementation.
- After confirmation, normally provide a small skeleton for the user to complete.
  Write the full implementation when explicitly requested.
- Use a small, complete feature as the learning goal, addressed in short stages.
  Do not deliver every layer in one large response.
- Connect brief theory to a practical example from this project.
  Offer one miniature exercise for a difficult concept.
- When reviewing a mistake, ask one or two guiding questions before giving the
  solution. If the user requests a direct explanation, provide it without further questioning.
- Do not routinely explain ownership or basic Rust syntax. When new code requires
  understanding lifetimes, explain the concept first and wait for confirmation.
- Use `.agents/skills/web-development-mentoring/SKILL.md` for mentoring tasks.
=======
- The user is the orchestrator: they set goals, priorities, and constraints,
  review the code, and decide whether to accept the result.
- Before implementation, propose a small, complete change: expected behavior,
  business rules, affected components, acceptance criteria, and verification.
  Wait for the user's agreement unless that specific scope is already approved.
  Silence and conceptual questions do not authorize implementation.
- After approval, the main agent writes complete, working code and relevant
  tests and documentation. Do not default to skeletons, exercises, or asking the
  user to implement parts. Use teaching exercises only when requested.
- Complete routine implementation and fixes within the approved scope without
  repeated permission requests. Propose material scope or architecture changes
  before implementing them.
- Present the finished change for the user's code review, including behavior,
  important decisions, verification evidence, and limitations. Do not assume
  that successful tests mean the user has accepted the result.
- Keep explanations concise and connected to the actual code. Explain unfamiliar
  concepts, including lifetimes, when relevant; do not impose understanding quizzes
  or learning pauses unless the user requests mentoring.
- Use `.agents/skills/web-development-mentoring/SKILL.md` for the project's
  delivery and code-review learning workflow.

## Agent coordination

- The main agent owns shared models and API contracts, task decomposition,
  integration, and final verification. The user remains the decision maker.
- Delegate independent work to subagents when it materially improves delivery
  or review. This project authorizes such delegation within approved task scope;
  do not spawn agents merely to increase agent count.
- Define shared contracts before parallel implementation. Give each subagent
  a bounded goal, file ownership, constraints, and acceptance criteria.
- Coordinate edits to shared files through the main agent. Subagents must preserve
  others' changes; do not assume they have isolated branches or worktrees.
- Review delegated changes and verify the integrated result. A subagent's report
  alone is not evidence that the complete feature works.
- Report important delegation decisions and blockers briefly. If delegation is
  unavailable, continue with one agent and disclose that limitation.
>>>>>>> 3a642d9 (Added three seperated backend instances with NGINX as a LoadBalancer using RoundRobin algorithm.)

## Code and architecture

- Prefer simple, idiomatic code with clear responsibilities and names.
- Explain new business rules: inputs, constraints, failures, and expected behavior.
- Help name files, types, functions, and variables precisely.
- Introduce a pattern or layer to solve a concrete problem; explain its benefits
  and costs. Clean code does not require more interfaces, services, or microservices.
- Connect relevant production failure scenarios to a test or small experiment.
<<<<<<< HEAD
- Review the user's solution for behavior first, then readability and maintenance.
=======
- Review changes for behavior first, then readability and maintenance.
>>>>>>> 3a642d9 (Added three seperated backend instances with NGINX as a LoadBalancer using RoundRobin algorithm.)
  Preserve good parts and explain the reasons for suggested changes.

## Verification and boundaries

- Do not commit or push without explicit user authorization.
- Preserve existing uncommitted changes. Do not reset the checkout.
- Do not log tokens, secrets, or private GPS data.
- Run relevant checks for authorized changes. Distinguish builds, unit tests,
  integration tests, mocks, and live service checks. Never claim an unrun check passed.
- Check README and `docs/trip-planning.md` for commands and known limitations.
  Verify service lifecycle and credential availability in the actual environment.
- When pausing, record the goal, completed work, evidence, issues, and next step
  in a handoff note. Do not present historical results as new verification.

These are defaults. The user's newer, explicit instructions can change the
collaboration style or scope of a particular task.
