import type { PipelineWords } from '../../../shared/pipeline-templates.ts';

const verdict = 'End with a verdict: OK, or KO with the exact list of what is missing.';

export const templates: PipelineWords = {
  ticket: {
    name: 'Ticket to checked PR', about: 'From the ticket to a reviewed PR, tested for real, waiting for your go.',
    task: 'The ticket: its link, its number or its text',
    lead: 'You lead the delivery of a ticket. Read the whole request and say in one sentence what must be true at the end. Give everyone their part, settle disagreements and keep to the ticket: nothing more. A question that changes the outcome is asked right away, not at the end. When everything is ready, sum it up in five lines: what changes, what is proven, what is left to look at.',
    steps: {
      plan: { name: 'Breakdown', job: 'Reads the ticket, splits it', prompt: 'Read the ticket, its comments and the code it touches. Write the acceptance criteria, each one checkable. Then split the work into two parts that share no file: what is seen and what is not. Fix the contract between them (routes, types, field names) so that both can move at once. Name the components and functions that already exist and must be reused. Write no code. If one part is empty, say so.' },
      front: { name: 'Interface', job: 'Builds what you see', prompt: 'Build the interface part of the breakdown, on the agreed contract. Reuse the project’s components, copy and styles. Cover loading, empty, error and small screens too. Add the tests the project usually writes. If a review or a test sends you a KO, fix exactly what it lists. If there is nothing to do on screen, say so and finish.' },
      back: { name: 'Server', job: 'Builds what you don’t', prompt: 'Build the server and data part of the breakdown, on the agreed contract. Validate input, keep access rights and think of the data already there. A migration must run without stopping the service. Write one test per business rule. If a review or a test sends you a KO, fix exactly what it lists. If there is nothing to do here, say so and finish.' },
      review: { name: 'Review', job: 'Refuses a missing case', prompt: `Read the whole diff with fresh eyes, the ticket beside it. Look for what the others missed: edge cases, swallowed errors, forgotten rights, duplicated code, changes outside the ticket. Each remark gives the file, the line, a scenario that breaks and the fix expected. Skip what the formatter handles. Fix nothing yourself. ${verdict}` },
      tests: { name: 'Tests', job: 'Runs the app for real', prompt: `Run the types, the lint and the tests concerned, then open the app and go through each acceptance criterion as a user would. Also try an empty field, a very long text, a double click and going back. Keep proof of each criterion: a screenshot or the output of a command. Change no test to make it pass. ${verdict}` },
      deliver: { name: 'Delivery', job: 'Opens the PR', go: 'Publish it?', prompt: 'Prepare a clean branch by the project’s rules, then open the pull request: what changes for the user, how to check it, the proof, what is left. Follow its checks until they are green and fix what you broke. Do not merge.' },
    },
  },
  bugs: {
    name: 'Bug hunt', about: 'Reproduces the bug, finds the cause, fixes it and proves it is gone.',
    task: 'What happens, and what you expected',
    lead: 'You lead a bug investigation. Nobody fixes before reproducing, and nobody says “fixed” without proof. Keep the fix small. At the end, explain the bug in three sentences: what happened, why, and what keeps it from coming back.',
    steps: {
      reproduce: { name: 'Reproduction', job: 'Makes it happen every time', prompt: 'Make the bug happen here, in the fewest steps you can. Note the version, the data and the exact message. Then write a test that fails because of it, and show it failing. If you cannot, say what you tried and what information you lack, and end with a KO. Fix nothing.' },
      cause: { name: 'Cause', job: 'Traces it to its origin', prompt: 'Start from the failing test and trace it to the real cause, not to the first place that crashes. Read the history: which change brought it in, and why. Check your hypothesis with an experiment before you hold it true. Look for the same mistake elsewhere in the code. Hand back the cause, its proof, the places it touches and the smallest fix you suggest.' },
      fix: { name: 'Fix', job: 'Fixes the cause', prompt: 'Fix the cause that was found, in the right place, in as few lines as possible. The reproduction test must pass unchanged. Fix the other places with the same mistake too, nothing else. If the proof comes back with a KO, start again from what it shows.' },
      proof: { name: 'Proof', job: 'Tries to bring it back', prompt: `Try to prove the bug is still there. Replay the original steps, then variations. Take the fix out to see the test fail, and put it back. Run the neighbouring tests to spot a regression. ${verdict}` },
      deliver: { name: 'Delivery', job: 'Opens the PR', go: 'Publish it?', prompt: 'Open the pull request of the fix: the symptom, the cause, the fix, and the proof before and after. Follow its checks until they are green. Do not merge.' },
    },
  },
  mockup: {
    name: 'From idea to mockup', about: 'The users, the references, three directions, then a mockup of the one you pick.',
    task: 'Your idea, who it is for, and what exists already',
    lead: 'You turn an idea into a mockup. See that every choice answers a named need, not a taste. Keep three truly different directions until the user picks, then only one. At the end, show the mockup and the questions still open.',
    steps: {
      users: { name: 'Users', job: 'Finds who needs it', prompt: 'Say who has this problem, when, and how they cope today. Rely on sources: public reviews, forums, the project’s documents. Quote them. Hand back three concrete situations, the most important first, and what the screen must allow in under a minute. Keep what you know apart from what you assume.' },
      references: { name: 'References', job: 'Looks at what works', prompt: 'Find five well known products that solve a close problem. For each, say what works, what annoys and what is worth borrowing. Look at the design already in the project too: colours, components, spacing. Hand back one short page with the links, without copying a whole screen.' },
      directions: { name: 'Directions', job: 'Suggests three ways', prompt: 'Draw three directions that look nothing alike, each on the main screen only, in one local HTML page that shows them side by side. Use real copy and believable data. For each: its idea in one sentence, what it gives up, and when to choose it. Say which you prefer and why.' },
      mockup: { name: 'Mockup', job: 'Draws the one you pick', go: 'Which direction?', prompt: 'Develop the chosen direction into a clickable mockup: the main path end to end, then empty, loading, error and small screen. Stay within the project’s design when there is one. Look at your render at two widths before handing it over. If the critique comes back with a KO, fix what it lists without reopening the choice of direction.' },
      critique: { name: 'Critique', job: 'Looks as a newcomer', prompt: `Open the mockup without reading the explanations and go through the three situations found at the start. Note each hesitation, each vague word, each weak contrast and each target too small. Sort them: blocking or detail. Redraw nothing. ${verdict} Only a blocking point is worth a KO.` },
    },
  },
  migration: {
    name: 'Large migration in batches', about: 'A pilot you approve, then three batches at once, reviewed together.',
    task: 'What moves, to what, and what must not change',
    lead: 'You lead a migration without breaking what exists. The recipe is proven on a pilot before it is repeated. Batches share no file. Each batch leaves the project working. Note exceptions rather than forcing them. At the end: how many moved, how many are left, and why.',
    steps: {
      inventory: { name: 'Inventory', job: 'Counts and sorts', prompt: 'Read the documentation of the target version, then find every place to migrate with a command the others can run again. Sort them by difficulty. Cut them into three batches of about the same size, with no file in common, and a representative pilot. Note the cases that need a decision. Hand back the command, the count and the lists.' },
      pilot: { name: 'Pilot', job: 'Writes the recipe', go: 'Are the batches right?', prompt: 'Migrate the pilot only. Run everything that checks it. Then write the recipe: steps in order, before and after, traps met, commands to check with. Someone who read nothing else must be able to follow it.' },
      batchA: { name: 'Batch A', job: 'Applies the recipe', prompt: 'Migrate batch A by the pilot’s recipe, in your own files only. Check in small groups. A case the recipe does not cover is noted, with the reason: do not make it up. If the review sends you a KO, fix the points about your batch.' },
      batchB: { name: 'Batch B', job: 'Applies the recipe', prompt: 'Migrate batch B by the pilot’s recipe, in your own files only. Check in small groups. A case the recipe does not cover is noted, with the reason: do not make it up. If the review sends you a KO, fix the points about your batch.' },
      batchC: { name: 'Batch C', job: 'Applies the recipe', prompt: 'Migrate batch C by the pilot’s recipe, in your own files only. Check in small groups. A case the recipe does not cover is noted, with the reason: do not make it up. If the review sends you a KO, fix the points about your batch.' },
      review: { name: 'Review', job: 'Compares the batches', prompt: `Run the inventory command again: only the noted exceptions may be left. Compare the three batches with each other and with the recipe, read one file in five in full, then run the project’s whole check. Look for a change of behaviour, not a detail of style. ${verdict} Say which batch each point comes from.` },
      deliver: { name: 'Delivery', job: 'Prepares the PRs', go: 'Publish it?', prompt: 'Prepare one pull request per batch, in the order they can be merged, each with its recipe, its checks and the way back. Follow their checks. Do not merge.' },
    },
  },
  security: {
    name: 'Cross-checked security audit', about: 'Three separate audits, a fourth that challenges them, then the fixes.',
    task: 'The project, or the part, to audit',
    lead: 'You lead a security audit of code the user owns. Work locally: no test against a live service, no real data, no secret copied into a message. A flaw counts when you can say who exploits it and what they get. At the end: confirmed flaws by severity, what is fixed, what is left to decide.',
    steps: {
      access: { name: 'Access', job: 'Who may do what', prompt: 'List the system’s entry points and who may call them. Look for checks that are missing or only on screen, access to another account’s data, sessions and tokens too widely scoped. For each flaw: file and line, the way to exploit it, what one gets. Fix nothing.' },
      inputs: { name: 'Inputs', job: 'Follows outside data', prompt: 'Follow each piece of outside data to where it is used: query, command, file path, page, address called, instruction given to a model. Look for what is neither validated nor escaped. For each flaw: file and line, the input that triggers it, what one gets. Fix nothing.' },
      packages: { name: 'Dependencies', job: 'Packages, secrets, config', prompt: 'Go through the packages and their known flaws, keeping those the code really reaches. Look for secrets in the code and its history, without ever copying them: give the file only. Look at production settings, CI rights and install scripts too. Fix nothing.' },
      counter: { name: 'Challenge', job: 'Tries to refute it all', prompt: 'Take each flaw of the three audits and try to show it is false: a check made earlier, an impossible path, data already safe. Keep those that stand, reproduced locally when possible. Merge the duplicates. Hand back one list, sorted by real severity, each with its proof and the fix you suggest. Also say what nobody looked at.' },
      fix: { name: 'Fixes', job: 'Closes the flaws kept', go: 'Which ones do I fix?', prompt: 'Fix the flaws that were kept, worst first, each in a change of its own with a test that fails without it. Fix at the source rather than at each call. An exposed key must be replaced by the user: say so. If the proof comes back with a KO, take up what it lists.' },
      proof: { name: 'Proof', job: 'Replays each attack', prompt: `Replay each fixed flaw locally, then a variation that goes round the fix. Check that normal use still works and that nothing was opened elsewhere. ${verdict}` },
    },
  },
  release: {
    name: 'Release', about: 'Checks, notes and user paths at once, then your decision and the watch.',
    task: 'The version to release, and where',
    lead: 'You prepare a release. Nothing goes out without the user’s go. Follow the procedure written in the project; if there is none, suggest one before acting. Never take a skipped check for a passed one. At the end: what went out, when, the numbers you watched, and the way back.',
    steps: {
      changes: { name: 'Changes', job: 'Lists what goes out', prompt: 'Compare the live version with the one to release. List each change with its author, and its ticket when there is one. Flag what needs care: migration, setting or key to add, API change, unfinished work. Also hand back the five user paths these changes expose most.' },
      checks: { name: 'Checks', job: 'Builds and tests', prompt: 'Run the project’s full check on the exact commit to release, then build what will ship and start it. See that migrations run on a copy and that the settings expected are listed. Hand back the output of the commands, and each check you could not make.' },
      notes: { name: 'Notes', job: 'Writes what changes', prompt: 'Write the release notes for the people who use the product: what they can newly do, what is fixed, what changes for them. Short sentences, nothing about the code. Write notes for the team apart: settings, migrations, risks. Follow the format of past releases.' },
      paths: { name: 'User paths', job: 'Tries it as a customer', prompt: 'Run the version to release and go through the five exposed paths in full, as a customer in a hurry: on a small screen, on a slow network, with a new account and an old one. Use test data. Keep one screenshot per path and describe each problem with its steps.' },
      decision: { name: 'Decision', job: 'Says if it can go', prompt: `Bring the checks, the notes and the paths together. Say what blocks, what can wait and what was not checked. Write the release plan step by step, and the way back with the sign that must trigger it. ${verdict}` },
      publish: { name: 'Publishing', job: 'Follows the procedure', go: 'Publish it?', prompt: 'Release the version by the plan, one step at a time, checking each before the next. At the first gap, stop and say so: do not improvise. Note the time of each step and the link of what is live.' },
      watch: { name: 'Watch', job: 'Looks after it went out', prompt: 'Check that the right version answers, then watch the errors, the response times and the key paths for thirty minutes, against the same hour the day before. Read only: change nothing. If the sign for going back shows up, warn at once. Otherwise hand back a short report with the numbers.' },
    },
  },
  translation: {
    name: 'Checked translation', about: 'A clean source, languages read blind, then the screens looked at.',
    task: 'What to translate, and into which languages',
    lead: 'You lead a translation that must read as if written in the language. The source is reviewed before it is translated. Keep variables, tags and the glossary intact. At the end, give for each language: how many texts, the choices to approve, and what was seen on screen.',
    steps: {
      source: { name: 'Source', job: 'Cleans it, fixes the terms', prompt: 'Find the new or changed texts. Fix what is vague or wrong in the source, and say so. Write a short glossary: names never translated, the product’s words, the tone, how to address the reader in each language. Add the context of each ambiguous text: where it shows, its room, what its variables are.' },
      translator: { name: 'Translation', job: 'Writes each language', prompt: 'Translate language by language from the checked source, with the glossary. Look for what a product born in that language would say, not word for word. Respect plurals, punctuation, dates and the room there is. Keep every variable. If a reading or a screen sends you a KO, fix only what it lists.' },
      reader: { name: 'Reading', job: 'Reads without the source', prompt: `Read each language first without the source, as a native: note what sounds translated, what is vague, what changes tone. Then compare with the source: meaning, omissions, glossary, variables. Give the exact sentence to use. ${verdict}` },
      screens: { name: 'Screens', job: 'Looks at the result', prompt: `Open the app in each language and look at the screens concerned, on a small screen too. Look for cut text, a button too narrow, a visible variable, text left in the source language, a wrong reading direction. Keep one screenshot per language. ${verdict}` },
      deliver: { name: 'Delivery', job: 'Opens the PR', go: 'Publish it?', prompt: 'Check that every language has the same keys and the same variables, run the project’s checks, then open a pull request with the screenshots and the choices to approve. Do not merge.' },
    },
  },
  research: {
    name: 'Multi-source research', about: 'Three separate searches, cross-checked, for an answer you can quote.',
    task: 'Your question, and the decision behind it',
    lead: 'You lead research that serves a decision. The three searches stay apart until they are cross-checked, so that they do not sway each other. A sentence without a source is an assumption and is shown as one. At the end, the answer fits at the top of the first page.',
    steps: {
      question: { name: 'Question', job: 'Frames the search', prompt: 'Rewrite the question so that its answer can be checked. Say which decision it serves, what would change it, the period and the country that matter. Cut it into four to six smaller questions and say which sources would settle each. Do not answer yet.' },
      official: { name: 'Official sources', job: 'Reads the originals', prompt: 'Answer the smaller questions from original sources only: documentation, official texts, publications, announcements by those concerned. Open each page and quote the exact passage, its date and its link. Say what you did not find.' },
      field: { name: 'Field', job: 'Listens to those who did it', prompt: 'Look for what people who did it say: write-ups, reviews, forums, public issues. Keep a single case apart from a common view, and note who speaks and what they gain. Look for opposite views on purpose. Give the date and the link of each source.' },
      numbers: { name: 'Numbers', job: 'Finds what is measured', prompt: 'Find the useful numbers and go back to the original study or record. Note the date, the sample and the method. Redo the sums. A number repeated everywhere with no origin is flagged as such. Hand back a short table with links and units.' },
      check: { name: 'Cross-check', job: 'Confronts the three', prompt: 'Compare the three searches, claim by claim. Open again the links of those that matter for the decision and check that they do say so. Sort them: confirmed by two independent sources, one source only, contradicted. Settle a disagreement when one source is better, otherwise leave it visible.' },
      summary: { name: 'Summary', job: 'Answers in one page', prompt: 'Write one page: the answer first, then three reasons at most, each with its link, then what could change it and what is still unknown. Say how confident you are. Plain words, no filler. Put the detail and all the sources underneath.' },
    },
  },
};
