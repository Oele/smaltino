# Matrix development channel

The optional `smaltino-channel` program connects a development session to a Matrix
room using the same Rust client core as the apps. It has a separate Matrix
account and persists its session and encryption store in a local state directory.

## Starting it

Build the program with `cargo build -p smaltino-channel`. Its standard input and
output carry the MCP connection. Pass a path to a local JSON configuration when
launching it from an MCP host. A configuration for one room can look like this:

```json
{
  "homeserver": "https://matrix.example.org",
  "user": "@bridge:example.org",
  "password_file": "/path/to/bridge-password",
  "owners": ["@maintainer:example.org"],
  "room": "!example:example.org",
  "state": "/path/to/bridge-state"
}
```

Create the password file and state directory outside the checkout and restrict
access to the account running the bridge. With an existing room configured,
invite the bridge account. With the optional `room` field omitted, the bridge
creates a room and invites the configured owners.

## Sender roles

The bridge checks the sender's Matrix ID against its configuration. Owners can
request work and answer approval prompts. Optional guests can join a conversation.
Owners, guests and peers have distinct roles even if they choose similar display names.

## Two sessions in one room

Give each session a distinct bridge account and state directory. Set `room` to
the same room ID and list the other bridge in each configuration's `peers`.
The receiver distinguishes messages that mention it from messages sent for
context. Only an owner can grant permission for actions.

## Testing

`scripts/test-channel.py` exercises the bridge on a local test homeserver with
temporary accounts. It covers invitations, sender roles, mentions, attachments
and permission replies. See the [build instructions](../README.md) for lab setup.
