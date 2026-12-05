#!/usr/bin/env python3
"""Condense an SDK debug log of the lab tests into a readable timeline.

usage: condense-log.py LOGFILE [START]

Prints one line per HTTP request and response (relative time, request number, path), the
tests' own step timings, warnings, errors and the crypto and send-queue messages. With START,
output begins at the first test step line containing that text. Request numbers count per
client, so two clients in one test are told apart by their number ranges.
"""
import re, sys
from datetime import datetime
path = sys.argv[1]; start_after = sys.argv[2] if len(sys.argv) > 2 else None
t0 = None; show = start_after is None
ts_re = re.compile(r'^(\d{4}-\d\d-\d\dT[\d:.]+)Z\s+(\w+)\s+(.*)$')
for line in open(path, errors='replace'):
    line = line.rstrip('\n')
    line = re.sub(r'^test \S+ \.\.\. ', '', line)
    m = ts_re.match(line)
    if not m:
        if re.match(r'^\s*\d+ ms  ', line) or 'panicked' in line or 'never learned' in line or line.startswith('test '):
            print('          ', '##', line.strip()[:150])
            if start_after and start_after in line: show = True
        continue
    if not show: continue
    t = datetime.fromisoformat(m.group(1)); t0 = t0 or t
    rel = (t - t0).total_seconds(); lvl, rest = m.group(2), m.group(3)
    if 'http_client' in rest:
        rid = re.search(r'request_id="(REQ-\d+)"', rest); meth = re.search(r'method=(\w+)', rest)
        uri = re.search(r'uri="http://[^/]+([^"]*)"', rest); status = re.search(r'status=(\d+)', rest)
        dur = re.search(r'request_duration=([\d.]+\S+?)[} ]', rest)
        u = uri.group(1) if uri else '?'
        u = re.sub(r'/_matrix/client/(unstable/org\.matrix\.simplified_msc3575|v3|v1|r0)', '', u)
        u = re.sub(r'%21[^/?]+', '!ROOM', u); u = re.sub(r'%40[^/?]+', '@USER', u); u = re.sub(r'\$[^/?]+', '$EV', u)
        if 'Sending request' in rest: print(f'{rel:8.3f}s  → {rid.group(1) if rid else "":8} {meth.group(1) if meth else "":4} {u[:90]}')
        elif 'Got response' in rest: print(f'{rel:8.3f}s  ← {rid.group(1) if rid else "":8} {status.group(1) if status else "":4} {u[:60]} ({dur.group(1) if dur else ""})')
        else: print(f'{rel:8.3f}s  {lvl} {rest[:200]}')
    elif lvl in ('WARN', 'ERROR') or 'matrix_sdk_crypto' in rest or 'send_queue' in rest or 'sending_task' in rest:
        rest = re.sub(r'^[a-z_]+\{[^}]*\}(:[a-z_]+\{[^}]*\})*: ', '', rest)
        print(f'{rel:8.3f}s  {lvl} {rest[:230]}')
