// What Open Space (the hub) and the agent of a remote machine say to each other: one JSON object per line, over the
// stdin/stdout of `ssh <machine> attach`, which the agent's gate pipes to its daemon (agent/). The daemon owns the
// `claude` processes of the machine's sessions and keeps what they write until the hub has read it, so a session keeps
// working, or keeps waiting for an answer, while Open Space is off (see docs/ARCHITECTURE.md, « Machines distantes »).
// Everything here is plain data: no Node, so the agent, the server and the page share it.

/** Bumped only when a frame changes meaning; the hub refuses a daemon of another version (it says so, sessions untouched). */
export const AGENT_PROTOCOL = 1;

/** A line longer than this is refused by both ends: above MAX_REMOTE_FILE_BYTES once in base64, with room for the frame around it. */
export const MAX_FRAME_BYTES = 40 * 1024 * 1024;

/** The oldest Node major the agent runs on (TypeScript type stripping without a flag, a supported release line). */
export const MIN_AGENT_NODE_MAJOR = 24;

/** A file the hub reads through the agent (a file a remote session sends, `SendUserFile`), at most this. */
export const MAX_REMOTE_FILE_BYTES = 25 * 1024 * 1024;

/** Settings files the hub reads through the agent to see whether a folder runs code (server/trust.ts), each at most this. */
export const MAX_TRUST_FILE_BYTES = 256 * 1024;

/** Streams the daemon relays at once from its local port to the hub (the open-space MCP server of its sessions). */
export const MAX_RELAY_STREAMS = 64;

/**
 * The agent's files, shipped by the hub with `install` in this layout under ~/.open-space-agent/ (relative imports
 * between them work as in the repository). Each one imports only node: modules and files of this list
 * (agent/agent.test.ts checks it).
 */
export const AGENT_FILES = [
  'agent/agent.ts',
  'agent/daemon.ts',
  'agent/journal.ts',
  'agent/relay.ts',
  'agent/rpc.ts',
  'agent/version.ts',
  'shared/agent-protocol.ts',
  'shared/paths.ts',
  'server/environment.ts',
  'server/process-tree.ts',
] as const;

/**
 * A session of the daemon, as it says in `welcome`. `lastSeq`: the last journaled line it has for it; `written`: the `n`
 * of the last write its process took (0 since its last spawn), so the hub sends again only the writes after it.
 */
export interface DaemonSession { sid: string; alive: boolean; lastSeq: number; written: number }

/** What a remote machine runs, read at each connection. */
export interface MachineFacts {
  protocol: number;
  /** a hash of the agent's files: the hub installs its own when they differ */
  agentVersion: string;
  node: string;
  platform: string;
  arch: string;
  home: string;
  claude: { path: string; version: string } | null;
  /** 127.0.0.1:<relayPort> on the machine reaches the hub's own port while it is connected */
  relayPort: number;
}

/** The file contents the hub needs to decide whether a remote folder runs code (server/trust.ts folderCodeFrom). */
export interface TrustFiles {
  settings: string | null;
  localSettings: string | null;
  mcp: string | null;
  instructions: boolean;
  /** Claude Code's own trust dialog accepted for this very folder on the machine (~/.claude.json) */
  trustedInClaudeCode: boolean;
}

/** The calls the hub makes; each answers with `rpcResult`. Paths are the machine's own, absolute. */
export interface RpcCalls {
  /** realpath of `path`, null unless it is a directory inside one of `roots` (realpath too) */
  resolveDir: { params: { path: string; roots: string[] }; result: string | null };
  /** the subdirectories of `path` (resolved inside `roots` first), names only, sorted, hidden ones left out */
  listDirs: { params: { path: string; roots: string[] }; result: string[] };
  trustFiles: { params: { cwd: string }; result: TrustFiles };
  /** a file a session sent, base64, refused above MAX_REMOTE_FILE_BYTES */
  readFile: { params: { path: string }; result: { data: string; size: number } };
  /** `claude auth status --json` on the machine, as printed (parsed by the hub's parseAccount) */
  claudeAccount: { params: Record<string, never>; result: unknown };
}
export type RpcMethod = keyof RpcCalls;

/** Hub → daemon. */
export type HubFrame =
  | { t: 'hello'; protocol: number }
  /** starts `claude` with these arguments (built by the hub's buildClaudeArgs) in `cwd`; `env` is added to the agent's
   * allow-listed environment; `idleMs`: released after this long at rest while no hub is attached (0 = never) */
  | { t: 'spawn'; sid: string; args: string[]; cwd: string; env: Record<string, string>; idleMs: number }
  /** one stream-json line for the session's stdin (a user message, a control_response, a control_request of ours).
   * `n` counts the writes to a process from 1 up: the daemon takes only one above the last it took (welcome's `written`),
   * so the hub may send again, after a welcome, what a dead link may have lost */
  | { t: 'write'; sid: string; line: string; n: number }
  /** ends stdin, then SIGTERM to the process group after graceMs, SIGKILL 3 s later */
  | { t: 'stop'; sid: string; graceMs: number }
  /** sends the journaled lines after `after`, then the control requests still waiting for an answer (`again`).
   * A connection gets a session's live lines (seq 0 ones included) only once it spawned it or resumed it this way:
   * before, they are journaled only, so nothing comes twice nor out of order */
  | { t: 'resume'; sid: string; after: number }
  /** the hub has kept everything up to `seq`: the daemon may drop it */
  | { t: 'ack'; sid: string; seq: number }
  /** the hub forgot the session: its journal goes */
  | { t: 'forget'; sid: string }
  | { t: 'rpc'; id: number; method: RpcMethod; params: unknown }
  | { t: 'relayData'; cid: number; data: string }
  | { t: 'relayEnd'; cid: number };

/** Daemon → hub. */
export type DaemonFrame =
  | { t: 'welcome'; facts: MachineFacts; sessions: DaemonSession[] }
  /** a line `claude` wrote. seq 0: not journaled (stream_event, sent only while attached, never replayed) */
  | { t: 'msg'; sid: string; seq: number; line: string; again?: boolean }
  /** the process ended; `released`: the daemon stopped it at rest while no hub was attached (as an idle release);
   * `lost`: it was gone when the daemon started again (the machine restarted) */
  | { t: 'exit'; sid: string; seq: number; code: number | null; signal: string | null; stderr: string; released?: boolean; lost?: boolean }
  | { t: 'rpcResult'; id: number; ok: true; value: unknown }
  | { t: 'rpcResult'; id: number; ok: false; error: string }
  /** a connection to the daemon's relay port: the hub opens one to its own port and pipes both ways */
  | { t: 'relayOpen'; cid: number }
  | { t: 'relayData'; cid: number; data: string }
  | { t: 'relayEnd'; cid: number }
  /** a frame it could not take (bad JSON, unknown session…): said, never fatal */
  | { t: 'problem'; message: string };

/** Whether a stream-json message is only a partial text delta (sent live, never journaled). */
export const isPartialMessage = (message: { type?: unknown }) => message.type === 'stream_event';
