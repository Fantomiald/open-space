const TOWARD_CARD_PX = 6;
const TOWARD_CARD_MS = 400;
const SWITCH_MS = 80;

export const switchDelay = (enteredAt: number, x: number) => (x - enteredAt >= TOWARD_CARD_PX ? TOWARD_CARD_MS : SWITCH_MS);
