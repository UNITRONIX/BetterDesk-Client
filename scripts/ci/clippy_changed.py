import json
import re
import subprocess
import sys


def run_git(args: list[str]) -> str:
    try:
        return subprocess.run(
            args, check=True, capture_output=True, text=True
        ).stdout
    except subprocess.CalledProcessError as exc:
        print(f"git failed: {' '.join(args)}\n{exc.stderr}", file=sys.stderr)
        sys.exit(2)


def changed_rust_files(base: str) -> list[str]:
    out = run_git(
        ["git", "diff", "--name-only", "--diff-filter=ACMR", base, "--", "*.rs"]
    )
    return [line.strip() for line in out.splitlines() if line.strip()]


HUNK_RE = re.compile(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@")


def added_lines(base: str) -> dict[str, set[int]]:
    """Map each changed file to the line numbers this push added in it.

    A hunk header's "+start,len" is only the span in the new file; it also
    contains unchanged context lines. Walking the body keeps just the added
    ones, so pre-existing diagnostics on untouched lines stay out of the gate.
    """
    diff = run_git(
        ["git", "diff", "--unified=0", "--diff-filter=ACMR", base, "--", "*.rs"]
    )
    result: dict[str, set[int]] = {}
    current: str | None = None
    new_line = 0
    for line in diff.splitlines():
        if line.startswith("+++ "):
            path = line[4:].strip()
            current = None if path == "/dev/null" else path[2:] if path.startswith("b/") else path
            if current is not None:
                result.setdefault(current, set())
            continue
        match = HUNK_RE.match(line)
        if match:
            new_line = int(match.group(1))
            continue
        if current is None:
            continue
        if line.startswith("+"):
            result[current].add(new_line)
            new_line += 1
        elif line.startswith("-"):
            continue
        elif line.startswith(" ") or line == "":
            new_line += 1
    return result


def normalise(path: str) -> str:
    return path.replace("\\", "/").removeprefix("./")


def read_report(path: str) -> list[str]:
    """Read the Clippy JSON report whatever encoding the shell used.

    A PowerShell redirect on Windows produces UTF-16; the Linux runners write
    UTF-8. Detect the BOM so the gate behaves the same in both places.
    """
    raw = open(path, "rb").read()
    if raw.startswith(b"\xff\xfe"):
        return raw.decode("utf-16-le", errors="replace").splitlines()
    if raw.startswith(b"\xfe\xff"):
        return raw.decode("utf-16-be", errors="replace").splitlines()
    return raw.decode("utf-8-sig", errors="replace").splitlines()


def main() -> int:
    if len(sys.argv) != 3:
        print("usage: clippy_changed.py <clippy-json> <base-rev>", file=sys.stderr)
        return 2

    json_path, base = sys.argv[1], sys.argv[2]
    touched = {normalise(p): lines for p, lines in added_lines(base).items()}
    touched = {p: lines for p, lines in touched.items() if lines}
    if not touched:
        print(f"No added Rust lines since {base}; Clippy gate is a no-op.")
        return 0

    print(f"Added lines since {base}:")
    for path in sorted(touched):
        print(f"  {path} ({len(touched[path])} lines)")

    findings = []
    for line in read_report(json_path):
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if message.get("reason") != "compiler-message":
            continue

        diag = message.get("message") or {}
        level = diag.get("level")
        if level not in ("warning", "error"):
            continue
        spans = [s for s in diag.get("spans") or [] if s.get("is_primary")]
        for span in spans or diag.get("spans") or []:
            path = normalise(span.get("file_name") or "")
            lines = touched.get(path)
            if not lines:
                continue
            start = span.get("line_start") or 0
            end = span.get("line_end") or start
            # Report only when the diagnostic covers a line this push added, so
            # pre-existing lints in a touched file do not turn the gate red.
            if not any(start <= added <= end for added in lines):
                continue
            code = (diag.get("code") or {}).get("code") or ""
            text = (diag.get("message") or "").splitlines()
            findings.append((path, start, level, code, text[0] if text else ""))

    if not findings:
        print("No Clippy diagnostics on added lines.")
        return 0

    print()
    print(f"Clippy diagnostics on added lines ({len(findings)}):")
    for path, line, level, code, text in findings:
        suffix = f" [{code}]" if code else ""
        print(f"  {path}:{line}: {level}: {text}{suffix}")
    return 1


if __name__ == "__main__":
    sys.exit(main())
