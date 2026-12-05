# The send queue's copy of a sent event has no transaction ID, so a timeline can show it beside its local echo

A local echo appears while a message is being sent. When its server event arrives, the timeline needs to identify both as the same message. The vendored send queue retains the transaction ID on its copy of the event. See [SDK patches](../../vendor/README.md) for the corresponding change.
