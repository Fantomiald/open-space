/** The time a tool call left the stand-in for claude, written in the call itself: what the bench reads back from the server. */
export const STAMP = /#at=(\d{13})\b/;
export const stamp = () => `#at=${Date.now()}`;
