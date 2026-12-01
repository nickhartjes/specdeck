// OSC 52: how a program in the terminal sets the clipboard. Claude Code sends it when you select
// text in it, since it handles the mouse itself and the terminal makes no selection of its own.

/**
 * The text an OSC 52 sequence asks to copy, from its data (`<targets>;<base64>`), or null for a
 * request to read the clipboard (`?`), which is never answered, or for data that is not base64.
 */
export function clipboardText(data: string): string | null {
  const payload = data.slice(data.indexOf(';') + 1);
  if (payload === '?') return null;
  try {
    const bytes = Uint8Array.from(atob(payload), (char) => char.charCodeAt(0));
    return new TextDecoder().decode(bytes);
  } catch {
    return null;
  }
}
