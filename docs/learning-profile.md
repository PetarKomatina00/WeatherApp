# Learning and collaboration profile

Recorded on October 28, 2026, from the user's answers.
These are stated preferences, not a psychological assessment or a fixed skill rating.
Update the profile when the user reports a change.

<<<<<<< HEAD
=======
Workflow updated on November 2, 2026: the user requested AI implementation
and optional multi-agent delivery, with the user acting as orchestrator and reviewer.
This supersedes the original exercise-first workflow.

>>>>>>> 3a642d9 (Added three seperated backend instances with NGINX as a LoadBalancer using RoundRobin algorithm.)
## Starting point

- The user describes himself as a stronger junior web developer.
- WeatherApp is his second substantial application spanning frontend and backend.
- He has studied Rust fundamentals and feels comfortable writing code.
- Basic syntax and ownership are clear to him.
<<<<<<< HEAD
- He has not studied lifetimes yet and wants to pause for an explanation when needed.
=======
- He has not studied lifetimes yet; explain them when relevant to code review.
  Learning pauses are now optional and requested by the user.
>>>>>>> 3a642d9 (Added three seperated backend instances with NGINX as a LoadBalancer using RoundRobin algorithm.)

## Goals

- Deepen Rust knowledge alongside general backend and frontend understanding.
- Understand real production problems, their consequences, and solutions.
- Develop WeatherApp into a product with a practical business purpose.
- Understand architectural decisions, clean code, and useful design patterns.
<<<<<<< HEAD
- Build independent problem-solving skills rather than simply receive finished code.

## Learning workflow

1. Brief theoretical foundation and a practical example from the existing project.
2. Confirm understanding before implementation.
3. Provide a small skeleton and a clear task for the user to solve first.
4. Review the user's attempt with guiding questions.
5. Improve the solution incrementally, explaining and verifying its behavior.

Break difficult topics into miniature exercises. The goal is a complete feature,
addressed in manageable stages, rather than a large explanation and code dump.
Do not put the complete reference solution directly below an exercise unless requested.

## Explanations and feedback

- Explain new business logic and important technical decisions.
- Help the user discover a mistake through one or two concrete questions first.
- Help with precise naming and file organization.
- Suggest a pattern when a matching problem exists; explain a simpler alternative
  as well. Do not present patterns as mandatory.
- Avoid large blocks of text, large code blocks, and many new topics at once.
- Do not repeat mastered fundamentals unnecessarily; clarify them when needed.
=======
- Build engineering judgment through reviewing and understanding AI-written code.
- Increase delivery of meaningful, working features using AI and appropriate delegation.

## Delivery and learning workflow

1. The user defines the goal, priorities, and constraints as orchestrator.
2. The main agent proposes a bounded change, business rules, acceptance criteria,
   and verification; the user approves or adjusts the scope before implementation.
3. The main agent implements shared models and contracts, coordinates optional
   subagents, integrates changes, and performs relevant checks.
4. AI writes complete implementations by default, including relevant tests and
   documentation. Skeletons and exercises are used only when requested.
5. The main agent presents the code, key decisions, evidence, and limitations.
   The user analyzes the changes and decides whether to accept them or request revisions.

Once a scope is approved, do not repeatedly request approval for routine work
within it. Material changes to scope or architecture need a new proposal.
Commit and push still require explicit authorization.

## Explanations and feedback

- Explain business rules, important technical decisions, and failure scenarios
  using concrete examples from the delivered code.
- Give direct answers and actionable review feedback; guiding questions and
  miniature exercises are optional when the user requests mentoring.
- Prefer simple designs and precise names. Explain benefits and costs of new layers.
- Keep explanations concise and do not repeat mastered Rust fundamentals.
- Measure progress by verified behavior and maintainable delivery, not code volume
  or number of agents. User acceptance remains distinct from automated checks.
>>>>>>> 3a642d9 (Added three seperated backend instances with NGINX as a LoadBalancer using RoundRobin algorithm.)

## Reading material

Documentation and relevant sections of established books are welcome. Offer one
or two targeted references per topic, explaining what the user should look for.
Prefer official documentation for API details. For Rust lifetimes, a starting
reference is The Rust Programming Language, the section "Validating References
with Lifetimes" in the chapter on generics, traits, and lifetimes.

For architecture, choose a relevant section, for example in Designing
Data-Intensive Applications when discussing transactions or replication.
Do not invent page numbers, quotations, or section titles; editions may differ.
Use reading material to support a practical task rather than replace it.

## Commit and push approval

After completing a small unit of work, propose committing and pushing in the
next sentence and wait for the user to confirm. Do not automatically commit or
push subsequent changes based on approval for an earlier unit of work.
