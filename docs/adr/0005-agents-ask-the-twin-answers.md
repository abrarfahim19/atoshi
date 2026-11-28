# Agents Ask; the Twin answers; consent happens only in Atoshi's own prompt

Agents use the Twin mainly by **Asking**: they send a question with options, or items to rank, and Atoshi answers locally with the Decision Model, so the Agent gets an answer instead of the profile behind it. **Reading** a summary of the Twin needs a stronger Grant (coarse summary, then detailed summary), and lists stay forbidden (ADR 0002). Consent is shown only in Atoshi's own native prompt, never through the Agent's UI or MCP elicitation, because an Agent could fake or auto-accept it there. The prompt names the verified program, the purpose it gives, where the answer will go, and the exact answer.

## Consequences

- Each Grant has a daily question budget, at most 16 options per question, and rounded answers, so many small answers cannot add up to forbidden detail.
- Atoshi returns only fixed-vocabulary labels and numbers, never text from the web, so it cannot carry prompt injection into an Agent.
- Every answer goes into a hash-chained Ledger. Revoking stops future answers; it cannot recall past ones.
- v0 serves local MCP clients only; web-only bots wait for the Card.
