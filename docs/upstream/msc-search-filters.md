# Experimental server-side search filters

**Status 2026-12-08** (checked against matrix-rust-sdk `main` 7e06889 and its issues): No MSC yet. Related: matrix-org/matrix-spec#759 (open, 2021) and #251 (open, 2017, filter messages by date and author); Sander's element-hq/synapse#20092 (substring search, open) is adjacent. Sander opens the MSC pull request himself. Priority: medium.

Smaltino and Asaroton implement an experimental Matrix extension for filtering
message searches by date, type and links. The client checks the homeserver's
advertised capabilities before using the extension. The proposal below describes
its wire format. See [the search implementation](../../crates/smaltino-core/src/search.rs).

### Introduction

`POST /_matrix/client/v3/search` takes a `RoomEventFilter` for its `room_events`
category. That filter can narrow results by room, sender, event type and `contains_url`,
but not by when an event was sent, by the `msgtype` of an `m.room.message`, or by whether
it contains a link. These are among the filters people know from other messengers ("from
last year", "photos", "links").

A client cannot add them by itself without cost. It can only ask for results newest first
(`order_by: recent`) and drop what falls outside the period, kind or link rule. For a
period far in the past, or a common word, that means paging through thousands of results
to show a few, and the `count` the server returns says nothing about what the user asked.

### Proposal

Four new optional fields in the `RoomEventFilter` used by `/search`
(`search_categories.room_events.filter`):

| Field | Type | Description |
| --- | --- | --- |
| `after` | integer | Only events whose `origin_server_ts` is at or after this time (milliseconds since the Unix epoch). |
| `before` | integer | Only events whose `origin_server_ts` is before this time. |
| `msgtypes` | [string] | Only `m.room.message` events whose `content.msgtype` is one of these. |
| `contains_link` | boolean | If `true`, only events whose `content.body` contains a web address (see below); if `false`, only events without one. If omitted, links are not considered. |

Servers MUST apply these, like the existing `senders`, `types` and `contains_url`, as
part of the search, before ordering and pagination: `count`, the results and
`next_batch` describe the filtered set, and a page is not shortened by filtering after the
fact.

For an edit (`m.replace`), servers that index edits by their `m.new_content` apply
`msgtypes` and `contains_link` to `m.new_content` and the time filters to the edit's own
`origin_server_ts`.

Example:

```json
{
  "search_categories": {
    "room_events": {
      "search_term": "kiln",
      "order_by": "recent",
      "filter": {
        "rooms": ["!room:example.org"],
        "after": 1735689600000,
        "before": 1767225600000,
        "msgtypes": ["m.image", "m.video"]
      }
    }
  }
}
```

**Searching by filter alone.** A server that implements this proposal also accepts an
empty (or whitespace-only) `search_term`: it then places no condition on the words, and
returns every event indexed under the requested `keys` that passes the filter, as above
(for `order_by: rank` there is nothing to rank by; servers order such results as for
`recent`). This lets a client ask for "all images in this room" or "everything @alice
sent in March" without words. A server MAY refuse an empty `search_term` with no filter
at all (`400`, `M_INVALID_PARAM`): that would be `/messages` by another name.

The fields only apply to `/search`. Whether `after`/`before` should also apply to other
uses of `RoomEventFilter` (`/messages`, sync) is left to a later proposal; `/messages`
already has `/timestamp_to_event` for jumping to a time.

### Potential issues

- Servers whose search backend cannot filter by these fields efficiently need an index on
  `origin_server_ts` (and `msgtype`, link presence) alongside their full-text index.
- "Contains a link" needs one definition across servers. This proposal counts an
  `http://` or `https://` URL in `body`, and an address written from `www.` on with a dot
  after it (`www.example.org`), which clients show as links too; `formatted_body` anchors
  without such text are not counted. Bare domain names (`example.org`) are not counted:
  telling them from other words needs a list of top-level domains.
- Encrypted rooms are not searched by the server at all; clients filter what they have
  locally, as they already search it locally.

### Alternatives

- Filtering on the client (what clients do today): does not scale, as above.
- A new search category with its own query language: much larger, and the existing
  `RoomEventFilter` already carries the other filters.

### Security considerations

None beyond the existing search: the filters only narrow results the user could already
get.

### Unstable prefix

Until this MSC is accepted, servers advertise `"net.oele.search_filters": true` in
`unstable_features` of `GET /_matrix/client/versions`, and the fields are named
`net.oele.after`, `net.oele.before`, `net.oele.msgtypes` and `net.oele.contains_link`.
The empty `search_term` is advertised separately, as `"net.oele.search_without_words":
true`. Clients send them only to a server that advertises the feature.

### Dependencies

None.
