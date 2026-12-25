/**
 * What this server knows how to do, named and versioned, for the clients built apart from it (the mobile app), sent in
 * `hello.capabilities`. A name never changes meaning: a change an older client would misread takes the next number
 * (`protocol-2`), and the old name stays listed for as long as the server still serves it the old way.
 *
 * - `protocol-N`: the WebSocket messages of shared/protocol.ts, as a client of that version reads and sends them.
 * - `seen-1`: how far the user read each session, shared between screens (`SessionInfo.seenSeq`, `{ t: 'seen' }`).
 * - `apns-1`: the native app's notifications (`apnsRegister`, `apnsUnregister`, `POST /device/deny`, server/src/devices/push/apns.rs).
 * - `mobile-updates-1`: the native app's updates, served from this computer (server/src/web/http/mobile_updates.rs).
 * - `device-allow-1`: "Autoriser" from the native app's Live Activity (`POST /device/allow`, once, never always).
 * - `activity-push-1`: the native app's Live Activity and widget kept right once it is closed (`apnsActivity`, shared/glance.ts).
 * - `rewind-1`: going back before a message or on from it in a new session, and the versions of the last answer (`cut` and `uncut` events, server/shared/src/lists/cuts.rs; `rewind`, `undoRewind`, `retry`, `showVersion`, `fork`).
 * - `computer-1`: another computer linked here (server/src/devices/linked/computer_scope.rs): `unlinkMe`, `hello.version` and `hello.boot`.
 */
export const CAPABILITIES = ['protocol-1', 'seen-1', 'apns-1', 'mobile-updates-1', 'device-allow-1', 'activity-push-1', 'computer-1', 'rewind-1'] as const;

export type Capability = (typeof CAPABILITIES)[number];
