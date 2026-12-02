import { afterEach, describe, expect, it, vi } from 'vitest';
import { copyOnSelect } from './copyOnSelect';

const terminalWith = (selected: string) => ({
  hasSelection: () => selected !== '',
  getSelection: () => selected,
});

describe('copy on select', () => {
  let stop = () => {};
  afterEach(() => {
    stop();
    vi.unstubAllGlobals();
  });

  const setUp = (selected: string) => {
    const element = document.createElement('div');
    const copy = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal('navigator', { clipboard: { writeText: copy } });
    stop = copyOnSelect(terminalWith(selected), element);
    return { element, copy };
  };

  it('copies the selection when a drag in the terminal is let go', () => {
    const { element, copy } = setUp('npm test');
    element.dispatchEvent(new MouseEvent('mousedown'));
    document.dispatchEvent(new MouseEvent('mouseup'));
    expect(copy).toHaveBeenCalledExactlyOnceWith('npm test');
  });

  it('copies nothing when nothing is selected', () => {
    const { element, copy } = setUp('');
    element.dispatchEvent(new MouseEvent('mousedown'));
    document.dispatchEvent(new MouseEvent('mouseup'));
    expect(copy).not.toHaveBeenCalled();
  });

  it('ignores a release that did not start in the terminal', () => {
    const { copy } = setUp('npm test');
    document.dispatchEvent(new MouseEvent('mouseup'));
    expect(copy).not.toHaveBeenCalled();
  });

  it('stops copying once stopped', () => {
    const { element, copy } = setUp('npm test');
    stop();
    element.dispatchEvent(new MouseEvent('mousedown'));
    document.dispatchEvent(new MouseEvent('mouseup'));
    expect(copy).not.toHaveBeenCalled();
  });
});
