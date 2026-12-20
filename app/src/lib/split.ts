export function scalarLength(text: string): number {
  let n = 0;
  for (const _ of text) n++;
  return n;
}

export function utf16ToScalarIndex(text: string, utf16Index: number): number {
  let n = 0;
  let i = 0;
  for (const ch of text) {
    if (i >= utf16Index) break;
    i += ch.length;
    n++;
  }
  return n;
}

export interface SplitPoint {
  atChar: number;
  valid: boolean;
}

export function splitPoint(text: string, utf16Cursor: number): SplitPoint {
  const atChar = utf16ToScalarIndex(text, utf16Cursor);
  const chars = Array.from(text);
  const valid =
    atChar > 0 &&
    atChar < chars.length &&
    chars.slice(0, atChar).join("").trim() !== "" &&
    chars.slice(atChar).join("").trim() !== "";
  return { atChar, valid };
}

export function splitText(text: string, atChar: number): [string, string] {
  const chars = Array.from(text);
  return [chars.slice(0, atChar).join(""), chars.slice(atChar).join("")];
}
