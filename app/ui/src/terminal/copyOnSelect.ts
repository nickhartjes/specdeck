import type { Terminal } from '@xterm/xterm';

type Selection = Pick<Terminal, 'hasSelection' | 'getSelection'>;

/**
 * Copies the terminal's selection to the clipboard when a mouse drag that started in `element`
 * is let go, as Claude Code and most terminals on Linux do. The release is watched on the
 * document, so a drag let go outside the terminal still copies. Returns a function that stops it.
 */
export function copyOnSelect(term: Selection, element: HTMLElement): () => void {
  const copySelection = () => {
    if (term.hasSelection()) navigator.clipboard?.writeText(term.getSelection()).catch(() => {});
  };
  const watchRelease = () => document.addEventListener('mouseup', copySelection, { once: true });
  element.addEventListener('mousedown', watchRelease);
  return () => {
    element.removeEventListener('mousedown', watchRelease);
    document.removeEventListener('mouseup', copySelection);
  };
}
