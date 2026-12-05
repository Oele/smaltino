#!/usr/bin/env python3
"""The lab Synapse's door: joins each connection to the lab's port to one with Synapse.

usage: python3 -c "$(cat scripts/lab-synapse-door.py)" HOST PORT LISTEN_PORT [HOST PORT LISTEN_PORT ...]
       (scripts/lab.sh runs it in a container of Synapse's own image, beside Synapse;
       scripts/lab-mas.sh too, with a port for each of its three servers)

The lab Synapse is on a Docker network that leads nowhere (an internal one, with no route
off it), so that it pushes to nothing off this machine, whatever gateway a pusher names. Docker
publishes no port of a container on such a network, so this runs in a container on that
network and on one whose port Docker does publish: every connection that comes in on
LISTEN_PORT goes on to Synapse (HOST, PORT), byte for byte, and that is all it does. It goes
nowhere else, so Synapse cannot go anywhere through it. Given more than one HOST PORT
LISTEN_PORT, it does the same for each, each on its own LISTEN_PORT.
"""

import asyncio
import sys

if not sys.argv[1:] or len(sys.argv[1:]) % 3:
    sys.exit(__doc__.split("\n\n")[1])
DOORS = [(sys.argv[at], int(sys.argv[at + 1]), int(sys.argv[at + 2])) for at in range(1, len(sys.argv), 3)]
# The connections being joined, held here: asyncio holds a task only weakly, and a stream's
# protocol its reader too. Once a client had half-closed, nothing else held the task that
# waits for Synapse's answer, and a garbage collection ended it there ("Task was destroyed
# but it is pending!" in the door's log, 31 times in its first twenty minutes).
joining = set()


async def carry(reader, writer, other):
    """What comes from one side goes to the other, until it ends. An end is passed on as a
    half-close (an HTTP client may say it has said all it will before its answer comes); a
    connection that breaks takes both down."""
    try:
        while data := await reader.read(1 << 16):
            writer.write(data)
            await writer.drain()
        if writer.can_write_eof():
            writer.write_eof()
    except (ConnectionError, OSError):
        writer.close()
        other.close()


async def join(host, port, client_reader, client_writer):
    task = asyncio.current_task()
    joining.add(task)
    task.add_done_callback(joining.discard)
    try:
        synapse_reader, synapse_writer = await asyncio.open_connection(host, port)
    except OSError as failure:
        print(f"door: no connection to {host}:{port}: {failure}", file=sys.stderr, flush=True)
        client_writer.close()
        return
    try:
        await asyncio.gather(carry(client_reader, synapse_writer, client_writer),
                             carry(synapse_reader, client_writer, synapse_writer))
    finally:
        client_writer.close()
        synapse_writer.close()


async def main():
    servers = []
    for host, port, listen_port in DOORS:
        joins = lambda reader, writer, host=host, port=port: join(host, port, reader, writer)
        servers.append(await asyncio.start_server(joins, "0.0.0.0", listen_port, backlog=1024))
        print(f"door: port {listen_port} goes to {host}:{port}", flush=True)
    await asyncio.gather(*(server.serve_forever() for server in servers))


asyncio.run(main())
