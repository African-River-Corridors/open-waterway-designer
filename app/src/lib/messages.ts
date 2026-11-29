// The one message bar (spec 0020): every error, warning and note the app shows, in one list, newest
// first. Display only: the messages come from the session's snapshot and the app's own lines.

export type MessageKind = "error" | "warning" | "note";

export interface Message {
  /** Stays the same while the message is in the list; a new key is a new message. */
  key: string;
  kind: MessageKind;
  text: string;
  /** The message's own test id, as its bar had before the one bar. */
  testid: string;
  /** More lines, shown when the message is opened in full. */
  details?: string[];
}

/** The order of the list, newest first: keys seen before keep their place, keys that are new go to the
 * front in the order given, and keys no longer present leave. */
export function arrivalOrder(previous: string[], present: string[]): string[] {
  const fresh = [...new Set(present)].filter((k) => !previous.includes(k));
  return [...fresh, ...previous.filter((k) => present.includes(k))];
}

/** The messages in the given order of keys. */
export function ordered(order: string[], messages: Message[]): Message[] {
  return order.flatMap((k) => messages.find((m) => m.key === k) ?? []);
}

const RANK: Record<MessageKind, number> = { error: 3, warning: 2, note: 1 };

/** The worst kind in the list, which colours the bar; null when the list is empty. */
export function worstKind(messages: Message[]): MessageKind | null {
  return messages.reduce<MessageKind | null>((worst, m) => (worst && RANK[worst] >= RANK[m.kind] ? worst : m.kind), null);
}
