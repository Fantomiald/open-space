// What the native app's Live Activity and Home Screen widget show (server/src/devices/push/glance.rs works it out, server/src/devices/push/glance_sender.rs
// sends it through Apple): the app draws it as is, so a change of these fields needs a new capability.
export type GlanceTone = 'permission' | 'work' | 'reply' | 'error';

/** One session: its name, what it asks or last said, and since when (or how long, at work). */
export interface GlanceLine { id: string; name: string; line: string; tone: GlanceTone; time: string }

/** The one session in front: the oldest that asks for an answer, else the one at work the longest. `what`: the tool, or "Question". */
export interface GlanceFocus { name: string; what: string; detail: string; tone: 'permission' | 'work' }

/** `waiting`: sessions that need the user, `asking` those that ask for an answer, `working` those at work. `focus` left out when nothing waits or works. */
export interface Glance { waiting: number; asking: number; working: number; lines: GlanceLine[]; focus?: GlanceFocus; at: number }
