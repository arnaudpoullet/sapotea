# Why

Use this for design rationale, history, trade-offs, and "where did this number come from". Use [how](how.md) for behavior.

Be precise about what you know and what you infer. Read [epistemics](why/epistemics.md) first.

## Investigate

1. **Identify the target and question.** If it is vague, state your interpretation and continue.
2. **Search the history.** Always search git, and PRs when `gh` is available:

	```bash
	git blame -L <start>,<end> <file>
	git log --follow --oneline -- <file>
	git log -S '<exact text>' -- <file>
	git show <hash>
	gh pr view <number> --json title,body,comments,reviews
	```

3. **Search the repository.** Look at YADR comments, `plans/` (including deleted plans in git history), nearby comments, tests, and files changed in the same commits.
4. **Search connected tools.** If an issue tracker, documents, chat, or error tracking is available and relevant, search it. Use subagents only if the user has asked for them.
5. **Record empty searches.** They are findings.

Trace back past the latest commit. A commit that changes `50` to `100` shows the change, not the reason. Quote sources with their exact location.

## Answer

Match the length to the question. Keep these separate:

- **What we found.** Cited claims, marked Direct or Supported.
- **What we can infer.** Hedged claims, with the reasoning visible.
- **Competing hypotheses.** Only if the evidence fits several stories.
- **What we don't know.** What you searched for and did not find.
- **Sources consulted.** Including those that were empty or unavailable.

If the user guessed a reason, test the guess instead of confirming it. Never cite code as evidence of its own intent. Show contradictions rather than choosing one.

If the question precedes a change, finish with what to preserve, change, avoid, and watch for.
