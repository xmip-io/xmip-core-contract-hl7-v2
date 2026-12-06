# xmip-core-contract-hl7-v2

The HL7 v2 (Health Level Seven version 2) content contract: a sound message in ER7, its pipe-delimited encoding, always, of a bound message type and version when a Location names one, and the acknowledgment composed from the message it answers. Every HL7 v2 version lives here. A technology of [xmip-core-contract](https://github.com/xmip-io/xmip-core-contract).

A message is read by the Foundation's one segment walk
([xmip-core-message](https://github.com/xmip-io/xmip-core-message)'s
`segment`, which the ER7 shape sections by too): `er7::Message::walk` reads
the encoding characters `MSH` declares by the ER7 shape's one reader
([xmip-core-message-hl7-er7](https://github.com/xmip-io/xmip-core-message-hl7-er7)'s
`encoding`, the shape of the same standard and the one technology this
contract depends on, ADR-0044, amendment 2026-11-15) and hands the walk its
separators,
every line break ending a segment and the last ending with the text, and
holds each identifier to three letters or digits. The contract cuts every
segment into its fields (`er7::Message::parse`), and the `hl7-v2` path
technology ([xmip-core-path-hl7-v2](https://github.com/xmip-io/xmip-core-path-hl7-v2))
cuts only the field it reads and walks the rest uncut, so a malformed
message is refused in the same words, at the same segment, by both.

## The declaration

`src/declaration.rs`: `SETTINGS`, `reference`, the message type a message
carries, and `NAME`, `hl7-v2`, the word a Validate step's `format` names it
by ([Adding a contract](../doc/adding-a-contract.md#the-declaration)).

## Verification

The included workflow is manual-only and calls the versioned shared workflow at
`xmip-io/.github@v1`.
