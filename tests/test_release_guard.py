"""The release guard can fail: it finds a planted term, honours the allowlist, and treats irr as a word."""
import importlib.util
import subprocess
from pathlib import Path

GUARD = Path(__file__).resolve().parents[1] / "tools" / "release_guard.py"
spec = importlib.util.spec_from_file_location("release_guard", GUARD)
rg = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rg)


def _repo(tmp_path, files, allow=""):
    subprocess.run(["git", "init", "-q", str(tmp_path)], check=True)
    for name, text in files.items():
        (tmp_path / name).parent.mkdir(parents=True, exist_ok=True)
        (tmp_path / name).write_text(text)
    if allow:
        (tmp_path / rg.ALLOW_FILE).write_text(allow)
    subprocess.run(["git", "-C", str(tmp_path), "add", "."], check=True)
    return tmp_path


def test_finds_planted_terms(tmp_path):
    root = _repo(tmp_path, {"a.py": "x = 1\n# CAPEX here\npath = '/Users/me/x'\n"})
    hits, _ = rg.scan(root)
    assert hits == ["a.py:2:capex", "a.py:3:/Users/"]


def test_irr_is_a_whole_word(tmp_path):
    root = _repo(tmp_path, {"a.md": "irregular mirror\nthe IRR is 12%\n"})
    hits, _ = rg.scan(root)
    assert hits == ["a.md:2:irr"]


def test_allowlist_by_glob_and_term(tmp_path):
    root = _repo(tmp_path, {"docs/a.md": "tariff\n", "b.md": "tariff\n"},
                 allow="docs/*  tariff  # reason\n")
    hits, ok = rg.scan(root)
    assert hits == ["b.md:1:tariff"] and ok == ["docs/a.md:1:tariff"]


def test_untracked_files_are_not_scanned(tmp_path):
    root = _repo(tmp_path, {"a.md": "clean\n"})
    (root / "new.md").write_text("genser\n")
    assert rg.scan(root)[0] == []


def _commit(root, message="work", author="Dev <dev@example.org>"):
    env = {"GIT_AUTHOR_NAME": author.split(" <")[0], "GIT_AUTHOR_EMAIL": author.split("<")[1][:-1],
           "GIT_COMMITTER_NAME": "Dev", "GIT_COMMITTER_EMAIL": "dev@example.org",
           "PATH": __import__("os").environ["PATH"], "HOME": str(root)}
    subprocess.run(["git", "-C", str(root), "commit", "-q", "-m", message], check=True, env=env)


def test_history_finds_a_term_that_a_later_commit_removed(tmp_path):
    root = _repo(tmp_path, {"a.md": "the capex is 3\n"})
    _commit(root)
    (root / "a.md").write_text("clean\n")
    subprocess.run(["git", "-C", str(root), "add", "."], check=True)
    _commit(root, "scrub")
    assert rg.scan(root)[0] == []                        # the tree is clean
    hits, _ = rg.scan_history(root)
    assert len(hits) == 1 and hits[0].endswith(":a.md:1:capex")


def test_history_finds_a_term_in_a_commit_message(tmp_path):
    root = _repo(tmp_path, {"a.md": "clean\n"})
    _commit(root, "note about the genser deal")
    hits, _ = rg.scan_history(root)
    assert len(hits) == 1 and hits[0].endswith(":(commit):3:genser")


def test_history_allowlist_can_name_one_commit(tmp_path):
    root = _repo(tmp_path, {"a.md": "capex\n"})
    _commit(root)
    sha = subprocess.run(["git", "-C", str(root), "rev-parse", "HEAD"], check=True,
                         capture_output=True, text=True).stdout.strip()[:12]
    (root / rg.ALLOW_FILE).write_text(f"{sha}:a.md  capex  # already published\n")
    hits, ok = rg.scan_history(root)
    assert hits == [] and len(ok) == 1


def test_finds_a_tracker_id(tmp_path):
    root = _repo(tmp_path, {"a.rs": "// clean\n// The fix (T-123456): more\n",
                            "b.md": "- **New (DL-000001).**\n", "c.ts": "// LANE-654321 REV-111111 PJ-222222\n"})
    hits, _ = rg.scan(root)
    assert hits == ["a.rs:2:tracker id", "b.md:1:tracker id", "c.ts:1:tracker id"]


def test_tracker_id_pattern_is_exact(tmp_path):
    root = _repo(tmp_path, {"a.md": "\n".join([
        "grid T-1234567",            # seven digits: a longer number, not an id
        "short T-12345",             # five digits
        "lower t-123456",            # lower case
        "code ST-123456 and OVD-T-123456 and x_T-123456",  # part of a longer code
        "hash 9f2T-123456ab",        # inside a hash-like run
        "issue #123456 and ADR-123456",
    ]) + "\n"})
    assert rg.scan(root)[0] == []


def test_tracker_ids_are_a_tree_rule_only(tmp_path):
    root = _repo(tmp_path, {"a.md": "clean\n"})
    _commit(root, "an old message that names T-123456")
    assert rg.scan_history(root)[0] == []


def test_tracker_id_can_be_allowlisted(tmp_path):
    root = _repo(tmp_path, {"a.md": "T-123456\n"}, allow="a.md  tracker id  # reason\n")
    hits, ok = rg.scan(root)
    assert hits == [] and ok == ["a.md:1:tracker id"]


def test_the_tree_is_clean():
    hits, _ = rg.scan(GUARD.parents[1])
    assert hits == []
