#!/usr/bin/env python3
"""Check both mobile lab selections without devices, listeners or a running lab."""
import re
import subprocess
import unittest
from pathlib import Path

scripts = Path(__file__).resolve().parent


def media_block(name, end):
    text = (scripts / name).read_text()
    start = text.index("    # Calls: the lab asaroton has an SFU inside it")
    return text[start:text.index(end, start)]


class MobileRoutes(unittest.TestCase):
    def test_port_override(self):
        # Only run argument selection, before device discovery and builds.
        android = (scripts / "test-android.sh").read_text()
        ios = (scripts / "ios.sh").read_text()
        android = android[android.index('if [ $# -gt 0 ]; then'):android.index("lock_of() {")]
        ios = ios[ios.index('if [ $# -gt 0 ]; then', ios.index("    test)\n")):ios.index("        iterations=()")]
        cases = [
            ([], "19444", "", 2, 2),
            (["next", "trial"], "19444", "", 2, 2),
            (["trial", "restarts"], "19444", "Example", 2, 2),
            (["asaroton"], "19444", "", 2, 0),  # Android also starts restarts.
            (["asaroton"], "19444", "Example", 0, 0),
            (["restarts"], "19444", "", 0, 0),
            (["next"], "19444", "", 0, 0),
            (["trial"], "19444", "", 0, 0),
            (["next", "trial"], "", "", 0, 0),
            ([], "", "", 0, 0),
        ]
        for servers, port, cls, a, i in cases:
            for name, selection, expected in (("android", android, a), ("ios", ios, i)):
                with self.subTest(client=name, servers=servers, port=port, cls=cls):
                    result = subprocess.run(
                        ["/bin/bash", "-euc", "simulators=(a b)\n" + selection, name, *servers],
                        env={"PATH": "/nonexistent", "LAB_PORT": port, "SMALTINO_ANDROID_CLASS": cls},
                        capture_output=True, text=True, timeout=5,
                    )
                    self.assertEqual(result.returncode, expected, result.stderr)
                    if expected:
                        self.assertIn("LAB_PORT", result.stderr)

    def test_sfu(self):
        lab = (scripts / "lab.sh").read_text()
        fixtures = re.findall(r'^    (\w+)\) KIND=(\w+); PORT="\$\{LAB_PORT:-(\d+)\}"', lab, re.M)
        self.assertEqual({name for name, _, _ in fixtures}, {"asaroton", "synapse", "next", "trial", "restarts"})
        ios = media_block("ios.sh", "    # The push gateway")
        android = media_block("test-android.sh", "    # The lab proxy")
        # Only the selected statements run, with forwarding recorded by shell functions.
        program = """
set -eu
server=$1 port=$2 sfu=
arguments=()
tunnel() { echo "ios $1"; }
reverse() { echo "android $1"; }
""" + ios + """
echo "ios=$sfu"
""" + android + """
echo "android=${arguments[*]}"
"""
        for name, kind, default in fixtures:
            for port in (int(default), 19444):
                with self.subTest(server=name, port=port):
                    expected = ["ios=", "android="]
                    if kind == "asaroton":
                        expected = [
                            f"ios {port + 880}", f"ios {port + 881}", f"ios={port + 880}",
                            f"android {port + 880}", f"android {port + 881}", f"android=-e smaltinoSfu {port + 880}",
                        ]
                    output = subprocess.check_output(
                        ["/bin/bash", "-c", program, "mobile", name, str(port)],
                        text=True, env={"PATH": "/nonexistent"}, timeout=5,
                    )
                    self.assertEqual(output.splitlines(), expected)


if __name__ == "__main__":
    unittest.main()
