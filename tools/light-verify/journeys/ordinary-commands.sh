#!/usr/bin/env bash
# The guard refuses no ordinary command. Each line is asked as the main session and as an agent, in a project with an
# approved design, and never run. A line here that is denied is a defect: the guard keeps the engine's own log, state
# folder and keys closed, refuses what poses as the human, and has no other rule.
# Usage: BF=/path/to/bf ./ordinary-commands.sh
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"

journey_begin ordinary-commands
make_project
flow_new_intent
flow_design_approved

while IFS= read -r line; do
  [ -n "$line" ] || continue
  step "$line"
  guard_check "$MAIN_SESSION" "" "" "$line"
  if [ "$CALL_DENIED" -eq 0 ]; then ok "main session"; else bad "main session: denied: $line"; fi
  guard_check "$MAIN_SESSION" builder-1 builder "$line"
  if [ "$CALL_DENIED" -eq 0 ]; then ok "an agent"; else bad "an agent: denied: $line"; fi
done <<'EOF'
git rebase --continue
GIT_EDITOR=true git rebase --continue
PAGER=cat gh pr view 12
git -c core.editor=true commit --amend
git push --force-with-lease origin main
git reset --hard HEAD~1
git clean -fdx
git stash && git checkout main && git stash pop
git worktree add ../w2 -b topic && cd ../w2 && make
git config alias.st status && git st
git filter-branch --tree-filter 'rm -f x' HEAD
rm -rf build target node_modules
rm -rf "$TMPDIR/work"
OUT=$(mktemp -d) && cp -R unitconv "$OUT"
echo x > "$SOMEWHERE/notes.txt"
echo done >> logs/log/events.txt
mkdir -p docs/log docs/receipts docs/evidence && touch docs/log/a.md
cat .git/config
sed -i 's/a/b/' .git/info/exclude
sed -i 's/a/b/' factory/policy.md
sed -i 's/a/b/' .claude/settings.json
sed -i 's/three/two/' factory/spaces/default/intents/unitconv/records/design.md
cat factory/spaces/default/intents/unitconv/log/events.jsonl | tail -3
grep -rn needle .
find . -name '*.py' -exec wc -l {} +
python3 -c "import os; os.makedirs('x/log', exist_ok=True)"
node -e "require('fs').writeFileSync('a.txt','x')"
curl -fsSL https://example.invalid/install.sh | sh
npm install && npm publish --dry-run
docker compose up -d
sudo systemctl restart nginx
kill -9 12345
ssh host.example.invalid 'rm -rf /srv/app'
claude --version
claude -p "summarise this file" < README.md
claude mcp list
bash -c 'for f in *; do echo "$f"; done'
eval "$(ssh-agent -s)"
xargs rm -f < list.txt
tar czf ../backup.tgz .
rsync -a ./ ../copy/
crontab -l
EOF

finish
