import { describe, expect, it } from 'vitest';
import { clipboardText } from './osc52';

const base64 = (text: string) => btoa(String.fromCharCode(...new TextEncoder().encode(text)));

describe('OSC 52 clipboard text', () => {
  it('decodes the text to copy', () => {
    expect(clipboardText(`c;${base64('npm test')}`)).toBe('npm test');
  });

  it('decodes UTF-8', () => {
    expect(clipboardText(`c;${base64('café ✓')}`)).toBe('café ✓');
  });

  it('takes any targets, or none', () => {
    expect(clipboardText(`;${base64('a')}`)).toBe('a');
    expect(clipboardText(`ps;${base64('a')}`)).toBe('a');
  });

  it('never answers a request to read the clipboard', () => {
    expect(clipboardText('c;?')).toBeNull();
  });

  it('ignores data that is not base64', () => {
    expect(clipboardText('c;not base64!')).toBeNull();
  });
});
