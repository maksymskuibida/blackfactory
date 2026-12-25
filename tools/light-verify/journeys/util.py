"""Small helpers for the journey scripts. Standard library only; run it as `python3 -I util.py <verb> ...`.

Verbs that build the JSON a Claude Code hook sends (so a script can speak as a session):
  prompt SESSION CWD TEXT [AGENT_ID AGENT_TYPE]    UserPromptSubmit
  ask SESSION CWD QUESTION ANSWER                  PostToolUse of the question box
  pretool SESSION CWD COMMAND [AGENT_ID AGENT_TYPE]  PreToolUse of a Bash call
  event SESSION CWD NAME [AGENT_ID]                a bare event such as Stop or SessionStart
Verbs that read the installed harness and the engine's answers:
  hook-args SETTINGS PROJECT EVENT [FILTER]        the words after `bf` of an installed hook command, one per line
  get FILE PATH                                    one value of a JSON file (FILE `-` is stdin), dotted path
  token OUT ALL                                    the one-use token an engine command printed
  receipt OUT ALL                                  the receipt id an engine command printed
  extract ALL REGEX                                group 1 of the first match of REGEX in a file
Verbs that edit a record file the way Claude would (an item is `- ID | kind | One sentence.`):
  sentence FILE ID                                 print the sentence of an item
  edit FILE ID TEXT                                replace the sentence, keep the parts
  remove FILE ID                                   remove the item with its parts
  add FILE ID KIND TEXT                            add an item at the end of the first section
  first-section FILE                               print the first `## ` section of a page data file
  first-heading FILE                               print the heading of that section
"""

import json
import re
import shlex
import sys


def out(obj):
    sys.stdout.write(json.dumps(obj) + "\n")


def payload(session, cwd, event, **more):
    base = {
        "session_id": session,
        "cwd": cwd,
        "permission_mode": "default",
        "hook_event_name": event,
    }
    base.update({k: v for k, v in more.items() if v})
    return base


def agent_fields(args):
    if len(args) >= 2 and args[0]:
        return {"agent_id": args[0], "agent_type": args[1]}
    return {}


def read(path):
    if path == "-":
        return sys.stdin.read()
    with open(path, encoding="utf-8") as f:
        return f.read()


def item_re(item_id):
    return re.compile(r"^- " + re.escape(item_id) + r" \| ([^|]*) \| (.*)$")


def edit_lines(text, item_id, fn):
    """Apply fn(index, lines) -> lines to the file text. Returns (new text, found)."""
    lines = text.split("\n")
    rx = item_re(item_id)
    for i, line in enumerate(lines):
        if rx.match(line):
            return "\n".join(fn(i, lines)), True
    return text, False


def item_end(lines, i):
    j = i + 1
    while j < len(lines) and lines[j].startswith((" ", "\t")):
        j += 1
    return j


def sections(text):
    """Split page data into (heading, body lines) for each `## ` section."""
    found, cur = [], None
    for line in text.split("\n"):
        if line.startswith("## "):
            cur = [line, []]
            found.append(cur)
        elif cur is not None:
            cur[1].append(line)
    return found


def find_token(out_path, all_path):
    try:
        data = json.loads(read(out_path))

        def walk(x):
            if isinstance(x, dict):
                for k, v in x.items():
                    if "token" in k.lower() and isinstance(v, str) and v:
                        return v
                    r = walk(v)
                    if r:
                        return r
            elif isinstance(x, list):
                for v in x:
                    r = walk(v)
                    if r:
                        return r
            return None

        found = walk(data)
        if found:
            return found
    except (ValueError, OSError):
        pass
    m = re.search(r"token[^A-Za-z0-9\n]{1,8}([A-Za-z0-9_-]{8,})", read(all_path), re.I)
    return m.group(1) if m else None


def find_receipt(out_path, all_path):
    try:
        data = json.loads(read(out_path))
        if isinstance(data, dict):
            for key in ("receipt", "receipt_id", "id"):
                if isinstance(data.get(key), str) and data[key]:
                    return data[key]
    except (ValueError, OSError):
        pass
    text = read(all_path)
    m = re.search(r"receipt[^A-Za-z0-9\n]{1,8}([A-Za-z0-9._-]+)", text, re.I)
    if m:
        return m.group(1)
    m = re.search(r"\b(rc-[0-9]+)\b", text)
    return m.group(1) if m else None


def main(argv):
    if not argv:
        sys.stderr.write(__doc__)
        return 2
    verb, a = argv[0], argv[1:]
    if verb == "prompt":
        out(payload(a[0], a[1], "UserPromptSubmit", prompt=a[2], **agent_fields(a[3:])))
    elif verb == "ask":
        q = a[2]
        out(
            payload(
                a[0],
                a[1],
                "PostToolUse",
                tool_name="AskUserQuestion",
                tool_input={"questions": [{"question": q, "options": [{"label": a[3]}]}]},
                tool_response={"answers": {q: a[3]}},
            )
        )
    elif verb == "pretool":
        out(
            payload(
                a[0],
                a[1],
                "PreToolUse",
                tool_name="Bash",
                tool_input={"command": a[2]},
                **agent_fields(a[3:]),
            )
        )
    elif verb == "event":
        more = {"agent_id": a[3]} if len(a) > 3 and a[3] else {}
        out(payload(a[0], a[1], a[2], **more))
    elif verb == "hook-args":
        settings, project, event = a[0], a[1], a[2]
        want = a[3] if len(a) > 3 else ""
        with open(settings, encoding="utf-8") as f:
            hooks = json.load(f).get("hooks", {}).get(event, [])
        for entry in hooks:
            for h in entry.get("hooks", []):
                words = shlex.split(h.get("command", ""))
                if words[:1] == ["bf"] and want in " ".join(words):
                    for w in words[1:]:
                        sys.stdout.write(w.replace("$CLAUDE_PROJECT_DIR", project) + "\n")
                    return 0
        return 1
    elif verb == "get":
        try:
            node = json.loads(read(a[0]))
            for part in a[1].split("."):
                node = node[int(part)] if isinstance(node, list) else node[part]
        except (ValueError, KeyError, IndexError, TypeError):
            return 1
        sys.stdout.write((node if isinstance(node, str) else json.dumps(node)) + "\n")
    elif verb == "token":
        t = find_token(a[0], a[1])
        if not t:
            return 1
        print(t)
    elif verb == "receipt":
        t = find_receipt(a[0], a[1])
        if not t:
            return 1
        print(t)
    elif verb == "extract":
        m = re.search(a[1], read(a[0]))
        if not m:
            return 1
        print(m.group(1))
    elif verb == "sentence":
        m = [item_re(a[1]).match(line) for line in read(a[0]).split("\n")]
        m = [x for x in m if x]
        if not m:
            return 3
        print(m[0].group(2))
    elif verb in ("edit", "remove", "add"):
        text = read(a[0])
        if verb == "edit":
            rx = item_re(a[1])

            def fn(i, lines):
                kind = rx.match(lines[i]).group(1)
                lines[i] = "- " + a[1] + " | " + kind + " | " + a[2]
                return lines

            text, found = edit_lines(text, a[1], fn)
        elif verb == "remove":

            def fn(i, lines):
                return lines[:i] + lines[item_end(lines, i):]

            text, found = edit_lines(text, a[1], fn)
        else:
            lines = text.split("\n")
            heads = [i for i, line in enumerate(lines) if line.startswith("## ")]
            at = heads[1] if len(heads) > 1 else len(lines)
            while at > 0 and not lines[at - 1].strip():
                at -= 1
            lines.insert(at, "- " + a[1] + " | " + a[2] + " | " + a[3])
            text, found = "\n".join(lines), True
        if not found:
            return 3
        with open(a[0], "w", encoding="utf-8") as f:
            f.write(text)
    elif verb in ("first-section", "first-heading"):
        found = sections(read(a[0]))
        if not found:
            return 1
        head, body = found[0]
        print(head if verb == "first-heading" else "\n".join([head] + body))
    else:
        sys.stderr.write("util.py: no verb " + verb + "\n")
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
