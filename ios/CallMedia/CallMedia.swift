// The media of calls: what goes to and comes from an SFU, through LiveKit's Swift SDK
// (Apache-2.0, pinned to one version in the project). The Matrix side of a call is the
// core's (`Client.joinCall`); this folder is what the app adds to it, as Android's Calls.kt
// does with LiveKit's Android library.
//
// The folder is built into the app and into the UI tests both: a test plays the other side
// of a call with the very code the app runs, as Android's tests do.
