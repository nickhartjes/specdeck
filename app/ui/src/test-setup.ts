import '@testing-library/jest-dom/vitest';
import { cleanup } from '@testing-library/react';
import { afterEach } from 'vitest';
import { setDefaultSchedule } from './model/viewQueue';

afterEach(cleanup);

// jsdom does not lay out or scroll.
Element.prototype.scrollTo = function scrollTo() {};
Element.prototype.scrollIntoView = function scrollIntoView() {};

// jsdom 31.3 implements pointer capture, and throws for a pointer it has not seen go down; the
// pointer events tests fire with fireEvent never make one active.
Element.prototype.setPointerCapture = function setPointerCapture() {};
Element.prototype.releasePointerCapture = function releasePointerCapture() {};

// Events apply at once, so a test can assert right after emitting; tests of batching pass a
// schedule of their own (`replay-batching` design decision 5).
setDefaultSchedule((flush) => {
  flush();
  return () => {};
});
