#!/usr/bin/env python3
"""Read/search tools for an unattended Codex analyst, over MCP stdio."""
import itertools
import json
from pathlib import Path
import subprocess
import sys


def schema(description, properties, required):
    return {"description": description, "annotations": {"readOnlyHint": True, "openWorldHint": False},
            "inputSchema": {"type": "object", "properties": properties,
            "required": required, "additionalProperties": False}}


STRING = {"type": "string"}
TOOLS = {
    "list_files": schema("List material and committed source paths containing this fragment.",
                         {"fragment": STRING}, ["fragment"]),
    "read_file": schema("Read up to 160 lines. Paths come from list_files. First line is 1.",
                        {"path": STRING, "line": {"type": "integer", "minimum": 1}}, ["path"]),
    "search_code": schema("Find a literal string in the committed source. Optional directory prefix.",
                          {"text": STRING, "directory": STRING}, ["text"]),
}


class Evidence:
    def __init__(self, repo, run):
        self.repo = repo
        self.rev = subprocess.check_output(["git", "rev-parse", "--verify", "HEAD^{commit}"], cwd=repo, text=True).strip()
        names = subprocess.check_output(["git", "ls-tree", "-rz", "--name-only", self.rev], cwd=repo)
        self.paths = set(names.decode("utf-8", "replace").split("\0")) - {""}
        self.inputs = {}
        for file in [run / "status.json", *(run / "material").glob("*.md")]:
            if file.is_file() and file.resolve().is_relative_to(run):
                self.inputs[file.relative_to(run).as_posix()] = file

    def git_lines(self, command, start, count):
        with subprocess.Popen(["git", *command], cwd=self.repo, stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL, text=True, errors="replace") as child:
            try:
                return "".join(line[:2000] for line in itertools.islice(child.stdout, start, start + count))
            finally:
                child.stdout.close()
                if child.poll() is None:
                    child.terminate()

    def call(self, name, args):
        if name == "list_files":
            fragment = args["fragment"]
            return "\n".join(itertools.islice((p for p in sorted(self.paths | self.inputs.keys()) if fragment in p), 200))
        if name == "read_file":
            path = args["path"]
            start = args.get("line", 1) - 1
            if start < 0:
                raise ValueError("first line is 1")
            if path in self.inputs:
                with self.inputs[path].open(errors="replace") as stream:
                    return "".join(line[:2000] for line in itertools.islice(stream, start, start + 160))
            if path not in self.paths:
                raise ValueError("unknown source path")
            # An indexed symlink is a blob containing its link text. Git never follows it.
            return self.git_lines(["cat-file", "blob", f"{self.rev}:{path}"], start, 160)
        if name == "search_code":
            query = args["text"]
            prefix = args.get("directory", "")
            if not query or "\n" in query or len(query) > 400:
                raise ValueError("use a non-empty single-line search")
            command = ["--literal-pathspecs", "grep", "--no-textconv", "-IFn", "-e", query, self.rev, "--"]
            if prefix:
                command.append(prefix)
            return self.git_lines(command, 0, 100)
        raise ValueError("unknown tool")


def main():
    evidence = Evidence(Path(sys.argv[1]), Path(sys.argv[2]).resolve())
    for line in sys.stdin:
        request = json.loads(line)
        if "id" not in request:
            continue
        reply = {"jsonrpc": "2.0", "id": request["id"]}
        method = request.get("method")
        if method == "initialize":
            reply["result"] = {"protocolVersion": request["params"]["protocolVersion"],
                               "capabilities": {"tools": {}}, "serverInfo": {"name": "watch-evidence", "version": "1"}}
        elif method == "tools/list":
            reply["result"] = {"tools": [{"name": name, **spec} for name, spec in TOOLS.items()]}
        elif method == "tools/call":
            try:
                result = evidence.call(request["params"]["name"], request["params"].get("arguments", {}))
                reply["result"] = {"content": [{"type": "text", "text": result[:30000]}]}
            except (KeyError, ValueError, TypeError, OSError) as exc:
                reply["result"] = {"isError": True, "content": [{"type": "text", "text": str(exc)}]}
        elif method == "ping":
            reply["result"] = {}
        else:
            reply["error"] = {"code": -32601, "message": "Method not found"}
        print(json.dumps(reply), flush=True)


if __name__ == "__main__":
    main()
