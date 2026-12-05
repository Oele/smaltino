#!/usr/bin/env python3
"""Run the weekly read-only analysis with the backend selected for its project."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

import jsonschema


def selected_backend(session):
    try:
        selected = subprocess.check_output(["agents-sessions", "backend", session], text=True).strip()
    except FileNotFoundError:
        # Standalone installations predate the session manager.
        if (Path.home() / ".config/agents/sessions.json").exists():
            raise ValueError("the session roster exists but agents-sessions is missing from PATH")
        return "claude"
    if selected not in ("codex", "claude"):
        raise ValueError(f"unknown backend for {session}")
    return selected


def claude(args, prompt, schema):
    env = os.environ.copy()
    token = Path.home() / ".config/claude-oauth-token"
    if not env.get("CLAUDE_CODE_OAUTH_TOKEN") and token.is_file():
        env["CLAUDE_CODE_OAUTH_TOKEN"] = token.read_text().strip()
    command = ["claude", "-p", "--tools", "Read,Grep,Glob", "--allowedTools", "Read Grep Glob",
               "--strict-mcp-config", "--add-dir", str(args.run), "--output-format", "json",
               "--json-schema", json.dumps(schema), "--max-budget-usd", args.claude_budget]
    if args.claude_model:
        command.extend(["--model", args.claude_model])
    with (args.run / "analysis-raw.json").open("w") as out:
        subprocess.run(command, input=prompt, text=True, cwd=args.repo, env=env, stdout=out, check=True)
    raw = json.loads((args.run / "analysis-raw.json").read_text())
    if raw.get("is_error"):
        raise ValueError("Claude reported an analysis error")
    if "total_cost_usd" in raw:
        print(f"Claude cost: ${raw['total_cost_usd']:.2f} ({raw.get('num_turns')} turns)")
    return raw["structured_output"]


def codex(args, prompt, scratch):
    # The MCP process exposes only committed Git blobs and this run's collected material.
    # Start Codex outside either tree, with a private empty working directory. Credentials
    # are used by the CLI itself; the model has no shell, host tools, or connected apps.
    tool = Path(__file__).with_name("evidence.py").resolve()
    server_args = json.dumps(["-I", str(tool), str(args.repo), str(args.run)])
    command = ["codex", "exec", "--ephemeral", "--ignore-user-config", "--ignore-rules",
               "--skip-git-repo-check", "--strict-config", "--json",
               "-c", 'approval_policy="never"', "-c", 'web_search="disabled"',
               "-c", 'default_permissions="watch"',
               "-c", 'permissions.watch.filesystem={":workspace_roots"="read"}',
               "-c", "permissions.watch.network.enabled=false",
               "-c", "project_doc_max_bytes=0",
               "-c", f'mcp_servers.evidence={{command={json.dumps(sys.executable)},args={server_args},required=true}}',
               "-c", 'mcp_servers.evidence.enabled_tools=["list_files","read_file","search_code"]',
               "-c", 'mcp_servers.evidence.default_tools_approval_mode="approve"']
    for feature in ("shell_tool", "unified_exec", "apps", "plugins", "hooks", "multi_agent", "multi_agent_v2",
                    "browser_use", "browser_use_external", "computer_use", "view_image", "image_generation"):
        command.extend(["--disable", feature])
    if args.codex_model:
        command.extend(["--model", args.codex_model])
    final = scratch / "answer.json"
    # Responses requires a type even on string-valued enum fields.
    schema = json.loads(args.schema.read_text())
    for field in schema["properties"]["findings"]["items"]["properties"].values():
        if "enum" in field and "type" not in field:
            field["type"] = "string"
    schema_path = scratch / "schema.json"
    schema_path.write_text(json.dumps(schema))
    command.extend(["--output-schema", str(schema_path), "--output-last-message", str(final), "-"])
    prompt += ("\nUse the evidence tools to list/read material/*.md and status.json and to search/read "
               "the committed source. Give paths relative to the repository or run directory.")
    event_path = scratch / "events.jsonl"
    with event_path.open("w") as events:
        subprocess.run(command, cwd=scratch, input=prompt, text=True, stdout=events, check=True)
    with event_path.open() as events:
        for line in events:
            event = json.loads(line)
            item = event.get("item", {})
            if (event["type"] != "item.completed" or item.get("server") != "evidence"
                    or item.get("tool") != "read_file" or item.get("status") != "completed"):
                continue
            result = item.get("result") or {}
            path = item["arguments"]["path"]
            if (not item.get("error") and result.get("content") and not result.get("isError")
                    and (path.startswith("material/") or path == "status.json")):
                break
        else:
            raise ValueError("Codex did not read the collected material")
    return json.loads(final.read_text())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--session", required=True)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--run", type=Path, required=True)
    parser.add_argument("--schema", type=Path, required=True)
    parser.add_argument("--claude-budget", required=True)
    parser.add_argument("--claude-model", default="")
    parser.add_argument("--codex-model", default="")
    args = parser.parse_args()
    args.run, args.repo, args.schema = args.run.resolve(), args.repo.resolve(), args.schema.resolve()
    backend = selected_backend(args.session)
    print(f"analysis backend: {backend}", flush=True)
    schema = json.loads(args.schema.read_text())
    prompt = sys.stdin.read()
    with tempfile.TemporaryDirectory(prefix="weekly-watch-") as directory:
        if backend == "claude":
            result = claude(args, prompt, schema)
        else:
            result = codex(args, prompt, Path(directory))
    jsonschema.validate(result, schema)
    stage = args.run / "analysis.json.tmp"
    stage.write_text(json.dumps(result, indent=1, ensure_ascii=False))
    stage.replace(args.run / "analysis.json")
    print(f"analysis: {len(result['findings'])} findings")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError, jsonschema.ValidationError) as error:
        sys.exit(f"watch analysis failed: {error}")
