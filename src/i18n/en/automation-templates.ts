import type { automationTemplates } from '../../../shared/automation-templates.ts';

export const templates: Parameters<typeof automationTemplates>[0] = {
  errors: {
    name: 'Overnight errors', about: 'Sorts what broke, finds the cause and drafts the fix.', when: '', needs: 'Sentry',
    prompt: `Triage the new errors from last night.

1. In Sentry, list the unresolved errors that appeared or came back since the last working day, for the projects in this folder. Leave out the noise: bots, browser extensions, network drops on the user's side.
2. Rank the rest by how many people they hit. For the top three, read the trace, find the code at fault and the commit that brought it in.
3. If the cause is clear, write the smallest fix you can, with a test that fails without it, then run the tests of that module. If it isn't, say what you're missing instead of guessing.
4. Don't resolve anything in Sentry, and don't push without my go.

End with a summary of ten lines at most: for each error, how many people, the cause, and either a fix ready or an open question. Nothing new? Say so in one line. If you can't reach Sentry, stop and tell me.`,
  },
  checks: {
    name: 'Broken check', about: 'Reads the log of a failed check and repairs the PR.', when: 'On every failed check', needs: 'GitHub',
    prompt: `A check just failed on a pull request. The call you received says which one: repository, branch, name of the check. If it reports anything but a failure, or a branch with no open pull request, stop here.

1. Get the pull request's branch and read the whole log of the check, not just its last line.
2. Reproduce the failure here with the same command.
3. Work out where it comes from: the code in the PR, a flaky test, or the CI environment.
4. If it's the code, fix the cause. Never skip, weaken or delete a test to get the check to pass. Run the command again, then the tests around it.
5. If it's a flaky test or the CI, leave the PR's code alone and explain what proves it.

Show me the fix before you push. End with three lines: the cause, what you changed, and the command that proves it.`,
  },
  review: {
    name: 'PR review', about: 'Reads every new PR and only reports real problems.', when: 'On every PR opened', needs: 'GitHub',
    prompt: `A pull request was just opened or updated. The call you received says which one. If it's a draft, or already closed, stop here.

1. Read its description, the linked ticket if there is one, then the whole diff. Open the files that call the changed code too.
2. Look for what would really break: missed cases, swallowed errors, unchecked access, queries in a loop, lost data, a migration that can't be undone.
3. Check every suspicion: a test, a call, or the exact line that proves it. Ask anything you can't prove as a question.
4. See whether the change is tested, and whether those tests would fail without it.

Don't comment on style: that's the linter's job. Give me the list of problems, worst first, with the file, the line and a suggested fix. No problems? Say so in one sentence. Don't post anything on the pull request without my go.`,
  },
  packages: {
    name: 'Fresh packages', about: 'Updates, runs the tests, keeps what passes.', when: '', needs: '',
    prompt: `Update this project's packages.

1. List the outdated ones with the project's own package manager. Its lock file tells you which one that is.
2. Take all the patch and minor versions first, then run the build, the type check, the linter and the tests.
3. Then take the major versions one at a time. Read their release notes, adapt the code they touch and run everything again. If a major version needs more than a small change, roll it back and write it down.
4. Make one commit per major update, and a single one for all the others.
5. Don't add any package, and don't weaken any test to make it pass.

End with a short table: package, before, after, and what the change brings or breaks. List the ones you left out separately, with the reason. Suggest the pull request, but don't open it without my go.`,
  },
  vulnerabilities: {
    name: 'Known vulnerabilities', about: 'Finds vulnerable packages and fixes the ones that affect us.', when: '', needs: '',
    prompt: `Look for known vulnerabilities in this project's packages.

1. Run the audit of the project's own tool (npm audit, pip-audit, cargo audit, composer audit or its equivalent), keeping development packages apart.
2. For each one, check whether the vulnerable code is really called here, and whether data from outside can reach it.
3. Fix the ones that affect us with the smallest version bump that works. If the package comes in through another one, update that one, or pin the version and say why.
4. Run the build and the tests after each fix.

End with three lists: fixed, needs a person and why, no effect here and the proof. If nothing changed since yesterday, say so in one line. Don't push without my go.`,
  },
  tickets: {
    name: 'Half-written tickets', about: 'Reads every new ticket and asks the missing question.', when: 'On every new ticket', needs: 'Linear',
    prompt: `A ticket was just created. The call you received says which one. Read all of it, with its attachments and linked tickets.

1. Check that someone could pick it up without asking: the problem, who has it, how to reproduce it if it's a bug, and how we'll know it's done.
2. Find where it happens in the code. Note the files involved and what already exists.
3. Look for a duplicate among the open tickets.
4. Write a completed version: a clear title, the context, what done means, the files, and a size (small, medium, large). Don't invent needs: anything you don't know becomes a question.

Give me the completed version and, separately, the questions for its author, three at most. Wait for my go before you edit the ticket or comment on it. If it's already complete, say so in one line.`,
  },
  week: {
    name: 'Friday update', about: 'Tells what shipped, in five lines.', when: '', needs: 'Slack',
    prompt: `Write this project's weekly update, for people who haven't been following.

1. Read what was merged into the main branch since last Friday: commits, pull requests and linked tickets.
2. Group it by what it gives the user, not by file or by person. Leave out internal cleanup, unless it changes something for the team.
3. Look at what is open and stuck, and for how long.

Write five lines at most, in plain words: what shipped, what comes next week, what is stuck and who can unblock it. No commit hashes, no jargon. Only say what you have seen.

Show me the message, then send it on Slack once I give my go, to the channel I tell you. If you can't reach Slack, just give me the text.`,
  },
  notes: {
    name: 'Release notes', about: 'Writes what changed for users since the last release.', when: '', needs: '',
    prompt: `Draft the notes of the next release.

1. Find the last published version: a Git tag, or the changelog. Read everything merged since then.
2. Only keep what a user can see: new things, improvements, fixes. When you're unsure what a change really does, read the code, not just the commit title.
3. Write one line per point, starting with what people can do now. Three groups at most, the most useful first.
4. List separately anything that calls for action: a migration, a renamed setting, a feature removed.

Follow the language, the tone and the format of the earlier notes. Add your text to the changelog if there is one, without changing the version number and without committing. Nothing visible since the last release? Say so and write nothing.`,
  },
  flaky: {
    name: 'Flaky tests', about: 'Runs the tests again, spots the ones that vary and fixes the cause.', when: '', needs: '',
    prompt: `Find this project's flaky tests.

1. Run the test suite three times without changing anything in between, in a different order if the tool allows it. Write down every test that doesn't always end the same way.
2. Take the most frequent one. Run it alone, then with its neighbours, until you know what makes it vary: the clock, the order, shared data, the network, a wait that is too short.
3. Fix the cause. Don't add a sleep or an automatic retry, and don't skip it.
4. Prove it: twenty runs in a row without a failure.
5. Move on to the next one, three tests a night at most.

End with the list of flaky tests, the cause of each, and whether it's fixed. If everything is stable, say so in one line. Don't push without my go.`,
  },
  docs: {
    name: 'Docs that drifted', about: 'Checks the docs against the code and fixes what is no longer true.', when: '', needs: '',
    prompt: `Check that this project's documentation still tells the truth.

1. Read what changed in the code over the past week, then find everything that mentions it in the docs, the README and the examples.
2. Try the commands and examples you can run safely. Compare the others with the code: names, options, defaults, paths.
3. Fix what is wrong, in the same place and in the same tone. Remove what describes a feature that is gone.
4. Note what is missing: a feature users can see that isn't described anywhere.

Don't rewrite what is right. End with the list of corrections, with what was wrong and the line of code that shows it, then what is missing. Don't push without my go.`,
  },
  translations: {
    name: 'Missing translations', about: 'Fills in every language and leaves nothing hard-coded.', when: '', needs: '',
    prompt: `Fill in this project's translations.

1. Find the reference language and the files that hold the texts. Compare the keys: missing ones, ones left identical to the reference, ones nothing uses any more.
2. Look for visible text hard-coded in the code added over the past week too.
3. Translate what is missing after checking where the text shows up: a button stays short, and the tone is that of the texts around it. Keep variables, plurals and product names as they are.
4. Run the project's own check on its texts if it has one, then the build.

Leave existing translations alone unless they are wrong. End with the number of texts added per language, and the three you are least sure about. All up to date? Say so in one line. Don't push without my go.`,
  },
  secrets: {
    name: 'Leaked secrets', about: 'Looks for a key or a password left in the repository.', when: '', needs: '',
    prompt: `Look for secrets left in this repository: API keys, passwords, tokens, private keys, database addresses that include their password.

1. Check the files Git tracks and the commits of the last 24 hours, on every branch. If a detection tool is already installed here, use it.
2. Rule out the false ones: examples, test values, public keys.
3. For each real secret, give the file, the line, the commit and the service it belongs to. Never show its value, not even part of it, and don't try it.

Don't delete anything and don't rewrite history: a published secret is replaced at its provider first. End with the list, most dangerous first, and what to do about each one. Found nothing? One line is enough.`,
  },
  stalled: {
    name: 'Sleeping PRs', about: 'Says what blocks each open PR, and who can act.', when: '', needs: 'GitHub',
    prompt: `Go through this repository's open pull requests, drafts aside.

1. Keep the ones that haven't moved for two working days.
2. For each, find what blocks it: a review to come, comments without an answer, a failed check, a conflict, or a decision to make.
3. Say who can unblock it, and the next step in one sentence.
4. If it's a simple conflict or an easy check to repair, offer to take care of it.

Give me one line per pull request, oldest first: title, age, what blocks it, who, what to do. Don't comment or nudge anyone without my go. Nothing asleep? Say so in one line.`,
  },
  deploy: {
    name: 'After a deploy', about: 'Checks that all is well once the version is live.', when: 'On every deploy', needs: '',
    prompt: `A new version was just deployed. The call you received says which one and where. If it reports a failure, or a deploy still under way, say so and stop.

1. List what this version changes compared with the one before.
2. Check, read-only, that the service answers: home page, health endpoint, and the flow the changes touch most.
3. With the tools you can reach (logs, errors, metrics), compare the fifteen minutes after the deploy with the hour before: new errors, slowness, a drop in traffic.
4. If something breaks, tie it to a precise change and give the rollback command, without running it.

Don't change anything in production. Start your answer with a single verdict: good, watch it or roll back. Then three lines of evidence, and what you couldn't check.`,
  },
};
