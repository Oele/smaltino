/*
 * The address a new room is made with: the part before the colon of `#pottery:example.org`.
 * The same rules as the core's (crates/smaltino-core/src/room_address.rs, which Android and
 * iOS call as one types): kept here as well, as the page cannot ask the core, in its worker,
 * between two keys. Small letters `a-z`, digits and `. _ = - +`; capitals made small, a
 * letter with an accent its letter alone, white space a `-`, whatever else left out. The
 * core checks what it is given all the same.
 */

/** How long a proposed address is at most. */
const PROPOSAL_CHARS = 64;

/** What is typed as a room's address, made into one as it is typed: nothing is taken off its ends. */
export function roomAddressPart(typed: string): string {
  return typed
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/\s/gu, "-")
    .replace(/[^a-z0-9._=+-]/g, "");
}

/** The address proposed for a room of this name: one `-` for a run of them, none at its ends, 64 characters at most. */
export function roomAddressProposal(name: string): string {
  return roomAddressPart(name).replace(/-+/g, "-").replace(/^-/, "").slice(0, PROPOSAL_CHARS).replace(/-+$/, "");
}

/** The names of the core's errors about a new room's address (`createRoom`). */
export const ADDRESS_TAKEN = "AddressTaken";
export const ADDRESS_INVALID = "AddressInvalid";
