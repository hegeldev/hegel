"""Regenerate the Antithesis bank workload excerpts from the runnable examples."""

import argparse
import ast
import io
import re
import sys
import tokenize
from pathlib import Path
from textwrap import dedent

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / "website/src/content/docs/antithesis"
FRONTENDS = ROOT / "frontends"


def strip_python_comments(source):
    lines = source.splitlines()
    doc_lines = set()
    for node in ast.walk(ast.parse(source)):
        if (
            isinstance(node, ast.Expr)
            and isinstance(node.value, ast.Constant)
            and isinstance(node.value.value, str)
        ):
            doc_lines.update(range(node.lineno, node.end_lineno + 1))
    for token in tokenize.generate_tokens(io.StringIO(source).readline):
        if token.type == tokenize.COMMENT:
            line, column = token.start
            lines[line - 1] = lines[line - 1][:column].rstrip()
            if not lines[line - 1]:
                doc_lines.add(line)
    return "\n".join(line for i, line in enumerate(lines, 1) if i not in doc_lines)


def strip_comments(source, language):
    if language == "python":
        return strip_python_comments(source)
    comment = r"\(\*.*?\*\)" if language == "ocaml" else r"//[^\n]*|/\*.*?\*/"
    strings = r'"(?:\\.|[^"\\])*"|`[^`]*`' if language == "go" else r'"(?:\\.|[^"\\])*"'
    pattern = re.compile(
        rf"^[ \t]*(?:{comment})[ \t]*\n"
        rf"|(?P<string>{strings})"
        rf"|[ \t]*(?:{comment})",
        re.MULTILINE | re.DOTALL,
    )
    return pattern.sub(lambda match: match["string"] or "", source)


class Source:
    def __init__(self, path, language):
        self.path = FRONTENDS / path
        self.lines = strip_comments(self.path.read_text(encoding="utf-8"), language).splitlines()

    def find(self, anchor, start=0, *, unique=False):
        exact = anchor.strip() in {"}", "};", ";;", "end"}
        matches = [
            index for index in range(start, len(self.lines))
            if (self.lines[index] == anchor if exact else self.lines[index].startswith(anchor))
        ]
        if not matches or (unique and len(matches) != 1):
            raise ValueError(f"{self.path}: could not locate {'unique ' if unique else ''}anchor {anchor!r}")
        return matches[0]

    def line(self, prefix):
        return self.lines[self.find(prefix, unique=True)].strip()

    def span(self, first, last=None, *, before=False, keep_indent=False, annotations=False):
        start = self.find(first, unique=True)
        end = len(self.lines) if last is None else self.find(last, start + 1) + (not before)
        while annotations and start > 0 and self.lines[start - 1].lstrip().startswith("@"):
            start -= 1
        text = "\n".join(self.lines[start:end]).strip("\n")
        return text if keep_indent else dedent(text)


def substitute(text, old, new):
    if text.count(old) != 1:
        raise ValueError(f"expected exactly one occurrence of {old!r} in excerpt")
    return text.replace(old, new)


def cpp():
    source = Source("cpp/examples/sqlite_bank/bank.cpp", "cpp")
    run = source.span("    void run(", "        tc.note(", before=True, keep_indent=True)
    run += "\n" + source.span("        Bank bank(", "    }", keep_indent=True)
    run = substitute(dedent(run), "steps_from_env()", "std::numeric_limits<int64_t>::max()")
    return {
        "Bank state": "\n\n".join((
            source.span("    constexpr int busy_timeout_ms", "    struct Workload {", before=True),
            source.span("    struct Workload {", "    };"),
            source.span("    enum class Outcome {", "    };"),
            source.span("        Config config_;", "    };", before=True),
        )),
        "Database helpers": "\n\n".join((
            source.span("    SQLite::Database open(", "    }"),
            source.span("        int64_t query_int(", "        }"),
        )),
        "Setup": source.span("        explicit Bank(", "        Bank(const Bank&)", before=True),
        "Transfers": source.span("        Outcome transfer(", "        }"),
        "Properties": source.span(
            "        void verify_total_balance()", "        std::vector<hegel::stateful::ConcurrentRule", before=True
        ),
        "Rules and invariants": source.span(
            "        std::vector<hegel::stateful::ConcurrentRule", "      private:", before=True
        ),
        "Running the workload": "\n\n".join(("#include <limits>", run, source.line("HEGEL_MAIN("))),
    }


def go():
    source = Source("go/examples/bank/main.go", "go")
    run = source.span("func main()", "\t\tdefer func()", before=True)
    run += "\n" + source.span("\t\thegel.RunStateful(", "}", keep_indent=True)
    run = substitute(
        run, "\t\t\thegel.WithConcurrency(),",
        "\t\t\thegel.WithConcurrency(),\n"
        "\t\t\thegel.WithStatefulStepCount(math.MaxInt),\n"
        '\t\t\thegel.WithAlwaysCheckInvariants("InvariantQuery"),',
    )
    return {
        "Bank state": source.span("const (", "func main()", before=True),
        "Database helpers": source.span("func transaction(", "}"),
        "Setup": source.span("\t\tcount := hegel.Draw", "\t\thegel.RunStateful(", before=True),
        "Properties": source.span("func checkBank(", "}"),
        "Rules and invariants": (
            source.span("func (m *bank) RuleTransfer(", "}"),
            source.span("func (m *bank) RuleAdd(", "func (m *bank) InvariantQuery(", before=True),
            source.span("func (m *bank) InvariantQuery(", "}"),
        ),
        "Running the workload": 'import "math"\n\n' + run,
    }


def java():
    package = Path("java/examples/sqlite_bank/src/main/java/dev/hegel/examples/sqlitebank")
    source = Source(package / "Bank.java", "java")
    workload = Source(package / "BankWorkload.java", "java")
    return {
        "Bank state": "\n\n".join((
            source.span("    private static final int BUSY_TIMEOUT_MILLIS", "    @FunctionalInterface", before=True),
            source.span("    private final Config config;", "    Bank(Config", before=True),
        )),
        "Database helpers": source.span("    private <T> T withConnection(", "    }"),
        "Setup": source.span("    Bank(Config", "    Outcome transfer(", before=True),
        "Transfers": source.span("    Outcome transfer(", "    }"),
        "Properties": "\n\n".join((
            source.span("    void verifyOpsNotLost(", "    }", annotations=True),
            source.span("    void verifyNoNegative(", "    }", annotations=True),
        )),
        "Rules and invariants": "\n\n".join((
            source.span("    void transferRule(", "    }", annotations=True),
            source.span("    void verifyTotalBalance(", "    }", annotations=True),
        )),
        "Running the workload": substitute(
            workload.span("    static void run(", "}", before=True),
            ".stepCount(workload.steps())", ".stepCount(Integer.MAX_VALUE)",
        ),
    }


def ocaml():
    source = Source("ocaml/examples/sqlite_bank/bank.ml", "ocaml")
    main = Source("ocaml/examples/sqlite_bank/main.ml", "ocaml")
    helpers = source.span("let step ", "let init ", before=True)
    for declaration in ("let step ", "let open_db "):
        body = source.span(declaration, ";;")
        helpers = substitute(helpers, body, body.splitlines()[0] + " ...")
    run = source.span("  with_bank workload.bank", ";;", keep_indent=True)
    run = substitute(run, "workload.bank", "{ accounts = 16; initial_balance = 1_000; max_amount = 10_000 }")
    run = substitute(run, "~step_count:workload.steps", "~step_count:Int.max_int")
    run = substitute(run, "~min_concurrency:workload.min_concurrency", "~min_concurrency:2")
    run = substitute(run, "~max_concurrency:workload.max_concurrency", "~max_concurrency:8")
    entry = substitute(
        main.line("let%hegel_main "),
        " = Bank.run tc (Bank.workload_from_env_or_draw tc)",
        " =\n" + run,
    )
    return {
        "Bank state": "\n\n".join((
            source.span("open Hegel", "type config =", before=True),
            source.span("type config =", "type workload =", before=True),
            source.span("type transfer_outcome =", "let step ", before=True),
        )),
        "Database helpers": helpers,
        "Setup": source.span("let init ", "let with_conn ", before=True)
        + "\n\n" + source.line("let with_conn ") + " ...\n;;",
        "Transfers": source.span("let transfer t ", ";;"),
        "Properties": source.span("let verify_total_balance ", "module%hegel_concurrent_state_machine", before=True),
        "Rules and invariants": source.span("module%hegel_concurrent_state_machine", "end"),
        "Running the workload": entry + "\n\n" + main.line("let ()"),
    }


def python():
    source = Source("python/examples/sqlite_bank/bank.py", "python")
    run = source.line("def run(") + "\n" + source.span("    with Bank(workload.bank)", keep_indent=True)
    return {
        "Bank state": "\n\n".join((
            source.span("import hegel", "def env_int(", before=True),
            source.span("class Outcome(", "class Bank:", before=True),
        )),
        "Database helpers": source.span("    def _connect(", "    def transfer(self, *,", before=True),
        "Setup": source.span("class Bank:", "    def _connect(", before=True),
        "Transfers": source.span("    def transfer(self, *,", "    def verify_total_balance(self)", before=True),
        "Properties": source.span("    def verify_total_balance(self)", "class Machine(", before=True),
        "Rules and invariants": source.span("class Machine(", "def run(", before=True),
        "Running the workload": "import sys\n\n" + substitute(run, "steps=workload.steps", "steps=sys.maxsize"),
    }


def rust():
    source = Source("rust/examples/sqlite/src/lib.rs", "rust")
    main = Source("rust/examples/sqlite/src/main.rs", "rust")
    return {
        "Bank state": "\n\n".join((
            source.span("const BUSY_TIMEOUT:", "impl WorkloadConfig", before=True),
            source.span("#[derive(Debug, Clone, Copy, PartialEq, Eq)]", "impl Bank", before=True),
        )),
        "Database helpers": "\n\n".join((
            source.span("    fn with_conn", "    }"),
            source.span("fn open(", "}"),
        )),
        "Setup": source.span("    pub fn init(", "    }"),
        "Transfers": source.span("    pub fn transfer(", "    }"),
        "Properties": source.span("    pub fn verify_total_balance(", "}", before=True),
        "Rules and invariants": source.span("#[hegel::concurrent_state_machine]", "}"),
        "Running the workload": "\n\n".join((
            substitute(source.span("pub fn bank_machine(", "}"), ".steps(config.steps)", ".steps(i64::MAX)"),
            main.span("#[hegel::main]", "}"),
        )),
    }


def render_page(page, language, excerpts):
    heading = re.compile(r"^## ([^\n]+)\n", re.MULTILINE)
    fence = re.compile(rf"^(```{language}\n).*?^(```)$", re.MULTILINE | re.DOTALL)
    intro, *sections = heading.split(page)
    remaining = excerpts.copy()
    result = [intro]
    for title, body in zip(sections[::2], sections[1::2]):
        if title in remaining:
            snippets = remaining.pop(title)
            if isinstance(snippets, str):
                snippets = (snippets,)
            if len(fence.findall(body)) != len(snippets):
                raise ValueError(f"{title}: expected {len(snippets)} {language} code block(s)")
            replacements = iter(snippets)
            body = fence.sub(lambda match: match[1] + next(replacements) + "\n" + match[2], body)
        elif fence.search(body):
            raise ValueError(f"{title}: no excerpts configured for {language} code blocks")
        result.extend((f"## {title}\n", body))
    if remaining:
        raise ValueError(f"missing sections: {', '.join(remaining)}")
    return "".join(result)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="report stale excerpts without writing")
    args = parser.parse_args()

    updates = {}
    for generate in (cpp, go, java, ocaml, python, rust):
        language = generate.__name__
        path = DOCS / f"{language}.md"
        try:
            original = path.read_text(encoding="utf-8")
            updated = render_page(original, language, generate())
        except (OSError, SyntaxError, ValueError) as error:
            parser.exit(1, f"{path.relative_to(ROOT)}: {error}\n")
        if original != updated:
            updates[path] = updated

    if args.check and updates:
        for path in updates:
            print(f"Stale workload excerpts: {path.relative_to(ROOT)}", file=sys.stderr)
        parser.exit(1, "Regenerate with just website::generate-workload-snippets\n")

    for path, updated in updates.items():
        path.write_text(updated, encoding="utf-8")
        print(f"Updated {path.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
