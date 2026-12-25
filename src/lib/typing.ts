/** Whether the keys go to a field the user writes in. */
export function isTyping(target: EventTarget | null): boolean {
  const { tagName, isContentEditable } = (target ?? {}) as Partial<HTMLElement>;
  return isContentEditable === true || (tagName !== undefined && ['INPUT', 'TEXTAREA', 'SELECT'].includes(tagName));
}
