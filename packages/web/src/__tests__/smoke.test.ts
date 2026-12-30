import { describe, expect, it } from 'vitest';
import { readEmbeddedReport } from '../engine/wasmClient';

describe('PrefixLens web bootstrap helpers', () => {
  it('returns null when no embedded report script exists', () => {
    expect(readEmbeddedReport()).toBeNull();
  });
});
