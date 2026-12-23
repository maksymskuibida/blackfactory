# Design tokens

This folder holds the colours, type sizes, spacing and radii of the desktop panel and of the page of a gate, for the light and the dark theme.

```
views/
  tokens/tokens.json   the only place the values live
  dev/build.py         writes the two copies (--check for CI)
```

The copies are `harness/claude/panel/src/tokens.ts` and the block at the top of `harness/claude/page/template/system.css`. The rest of that stylesheet is edited by hand.

## Change the look

Edit `tokens/tokens.json`, then run:

```bash
python3 views/dev/build.py
```

`python3 views/dev/build.py --check` exits 1 if a copy is out of date.
