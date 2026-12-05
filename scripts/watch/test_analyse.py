#!/usr/bin/env python3
"""Exercise the same weekly job with both CLIs, without using an account or running cron."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from evidence import Evidence

HERE = Path(__file__).resolve().parent


class WatchTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.repo = self.root / "source"
        self.run_dir = self.root / "run"
        subprocess.run(["git", "init", "-q", self.repo], check=True)
        (self.repo / "tracked").write_text("committed evidence\n")
        (self.repo / "link").symlink_to(self.root / "private")
        subprocess.run(["git", "add", "tracked", "link"], cwd=self.repo, check=True)
        subprocess.run(["git", "-c", "user.name=Analyst", "-c", "user.email=analyst@example.invalid",
                        "commit", "-qm", "example"], cwd=self.repo, check=True)
        material = self.run_dir / "material"
        material.mkdir(parents=True)
        (self.root / "private").write_text("unrelated content")
        (material / "outside.md").symlink_to(self.root / "private")
        (material / "sample.md").write_text("article\n")
        (self.run_dir / "status.json").write_text("{}")
        self.answer = {"headline": "week", "digest": "test", "findings": [], "watching": []}

    def test_scoped_evidence(self):
        evidence = Evidence(self.repo, self.run_dir)
        self.assertIn("tracked", evidence.call("list_files", {"fragment": "track"}))
        self.assertIn("committed evidence", evidence.call("search_code", {"text": "committed"}))
        self.assertEqual(evidence.call("read_file", {"path": "material/sample.md"}), "article\n")
        self.assertNotIn("unrelated content", evidence.call("read_file", {"path": "link"}))
        for path in ("../private", "material/outside.md"):
            with self.assertRaises(ValueError):
                evidence.call("read_file", {"path": path})

    def test_switch_and_failed_retry(self):
        bin_dir = self.root / "bin"
        bin_dir.mkdir()
        programs = {
            "agents-sessions": 'assert sys.argv[1:]==["backend","sample"]; print(os.environ["BACKEND"])',
            "claude": '''assert "--allowedTools" in sys.argv and os.environ["CLAUDE_CODE_OAUTH_TOKEN"] == "fixture"
print(json.dumps({"structured_output": answer}))''',
            "codex": '''assert "--ephemeral" in sys.argv and "shell_tool" in sys.argv
Path(sys.argv[sys.argv.index("--output-last-message")+1]).write_text(json.dumps(answer))
print(json.dumps({"type":"item.completed","item":{"server":"evidence","tool":"read_file","status":"completed",
                  "arguments":{"path":"material/sample.md"}, "result":{"content":[{"type":"text","text":"article"}]}}}))''',
        }
        for name, body in programs.items():
            path = bin_dir / name
            path.write_text(f"#!{sys.executable}\nimport json, os, sys\nfrom pathlib import Path\n"
                            "answer = json.loads(os.environ['ANSWER'])\n" + body)
            path.chmod(0o755)
        env = dict(os.environ, PATH=f"{bin_dir}:{os.environ['PATH']}", CLAUDE_CODE_OAUTH_TOKEN="fixture")
        command = [sys.executable, HERE / "analyse.py", "--session", "sample", "--repo", self.repo,
                   "--run", self.run_dir, "--schema", HERE / "findings.schema.json", "--claude-budget", "2"]
        for backend in ("codex", "claude", "codex"):
            answer = dict(self.answer, headline=backend)
            result = subprocess.run(command, input="fixture", text=True, capture_output=True,
                                    env=dict(env, BACKEND=backend, ANSWER=json.dumps(answer)))
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(json.loads((self.run_dir / "analysis.json").read_text()), answer)
        for backend, answer in [("claude", {}), ("unknown", self.answer)]:
            result = subprocess.run(command, input="fixture", text=True, capture_output=True,
                                    env=dict(env, BACKEND=backend, ANSWER=json.dumps(answer)))
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(json.loads((self.run_dir / "analysis.json").read_text())["headline"], "codex")


if __name__ == "__main__":
    unittest.main()
