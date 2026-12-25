#!/usr/bin/env bash
# The promises that live in the installed instructions: is the sentence there, in every file that needs it?
# It shows that a text is there. It does not show that a session acts on it.
# Usage: record/texts.sh PROJECT      (a project into which the harness was installed)
set -u -o pipefail
P=${1:?name a project with the harness installed}
C=$P/.claude
MAIN=skills/factory/SKILL.md COND=skills/conductor/SKILL.md WAYS=skills/ways-to-build/SKILL.md
AGENTS="agents/implementer.md agents/judge.md agents/migrator.md agents/reviewer.md agents/verifier.md"
pass=0
fail=0
has() { # SUBJECT REGEX FILE...
  local p=$1 re=$2 f hit
  shift 2
  for f in "$@"; do
    hit=$(grep -noiE -m1 -- ".{0,30}($re).{0,60}" "$C/$f" 2>/dev/null | head -1)
    if [ -n "$hit" ]; then
      pass=$((pass + 1))
      printf '  ok    %-14s %s:%s\n' "$p" "$f" "$hit"
    else
      fail=$((fail + 1))
      printf '  FAIL  %-14s %s has nothing like /%s/\n' "$p" "$f" "$re"
    fi
  done
}
has free-design 'design steps and their order' $MAIN
has free-build 'how you split the job' $COND
has advisor 'ask the human, or go on' $MAIN
has away 'best guesses' $MAIN
has away 'cannot be undone or would be expensive to redo' $MAIN
has costly-turns 'your turns are the costly ones' $MAIN
has costly-turns 'long management to a conductor' $MAIN
has cleanup 'clean up after yourself' $MAIN
has cleanup 'nothing left behind' $COND
has ways-weighed 'show the person at the design gate what you chose and what the others cost in waiting' $WAYS
has ways-weighed 'when the job is small' $WAYS
has questions 'questions and usual options' $WAYS
has questions 'every list above is open' $WAYS
has way-agreed 'the way of building' $MAIN
has way-agreed 'give it to the conductor with the job' $MAIN
has watching 'at least every 15 minutes' $MAIN
has watching 'what numbers cannot show' $MAIN
has redirect 'stop it and give it a new direction' $MAIN
has redirect 'stop and redirect a worker' $COND
has what-first 'quality, then speed, then tokens' $WAYS
has one-conductor 'each piece of work to one conductor on a cheaper model' $MAIN
has one-conductor 'starts, routes and nudges the workers' $MAIN
has one-conductor 'do not answer routine messages' $MAIN
has one-conductor 'route between builders, reviewers and verifiers' $COND
has one-conductor 'workers report to you and not to the main session' $COND
has one-conductor 'workers land their own work' $COND
has one-conductor 'archive a worker.s session' $COND
has rule-lines 'writes or passes words as the human, and none takes up or resumes a session' rules/factory.md
has rule-lines 'runs .bf human-turn., .bf hook. or .bf guard.' rules/factory.md
has rule-lines 'only the main session, or a session it names, sets or takes off a rule' rules/factory.md
has rules-worth 'whenever you see something worth keeping' $MAIN
has rules-worth 'do it at any time' $MAIN
has rules-worth '--level (factory|space)' $MAIN
has rules-worth 'it has no effect yet' $MAIN
has rules-worth 'read the rules of the factory and of your space and the way of building again' $MAIN
has rules-worth 'propose it then with .bf rule propose' $COND
has rules-carried 'the move puts none of them in force' agents/migrator.md
has rules-carried 'propose each such rule and text that .bf oldrun check. names' agents/migrator.md
has rules-carried 'propose no other rule' agents/migrator.md
has words-kept 'keep the approved words' agents/migrator.md
has words-kept 'nothing is dropped silently' agents/migrator.md
has words-kept 'keep the words unless one of these holds' agents/migrator.md
has words-kept 'ends with the units of the old text it keeps' agents/migrator.md
has wake 'say with .--wake. what ends it' $MAIN
has wake 'prefer the scheduled task for the clock' $MAIN
has wake 'a watch does not last' $MAIN $COND
has wake 'end the task when the last job closes' $MAIN
has lead-rules 'you may set rules for the sessions and agents under you' $MAIN
has hand-back 'with its proof' $COND
has rules-drafted 'draft the rules' $MAIN
has rules-drafted 'do not set a rule just in case' $MAIN
has rules-drafted 'take a rule off when it has done its work' $MAIN
# shellcheck disable=SC2086  # the list of files is split on purpose
{
  has any-tool 'any installed skill, plugin or tool' $MAIN $COND
  has where-you-run 'a cloud machine is small' $MAIN $COND $AGENTS
  has where-you-run 'only a session gets its own' $MAIN $COND $AGENTS
  has where-you-run 'only what was pushed' $MAIN $COND $AGENTS
  has network 'network of the person.s machine is a limit' $MAIN $COND $AGENTS
  has model-named 'whoever creates a session names its model' $MAIN $COND $AGENTS
  has through-git 'through git' $MAIN $COND
  has through-git 'only a nudge' $MAIN $COND
}
# A model is a setting. Named only in the head of an agent file, and no text of a skill leans on one.
named=$(grep -rniE '\b(opus|sonnet|haiku|fable)\b' "$C/skills" "$C/agents" "$C/rules" --include='*.md' | grep -vE ':[0-9]+:model: ' || true)
if [ -z "$named" ]; then
  pass=$((pass + 1))
  echo "  ok    models         no instruction names a model outside the setting of an agent file"
else
  fail=$((fail + 1))
  echo "  FAIL  models         an instruction names a model:"
  printf '%s\n' "$named" | cut -c1-160 | sed 's/^/        | /'
fi
long=$(find "$C/skills" "$C/agents" -name '*.md' -exec wc -l {} + | awk '$1 > 200 && $2 != "total"')
if [ -z "$long" ]; then
  pass=$((pass + 1))
  echo "  ok    length         no skill or agent file is longer than 200 lines"
else
  fail=$((fail + 1))
  printf '  FAIL  length         longer than 200 lines: %s\n' "$long"
fi
echo "PASS $pass / FAIL $fail / NOT BUILT 0"
[ "$fail" -eq 0 ]
