// A small store that forgets what was used longest ago.

export class Lru<K, V> {
  private readonly items = new Map<K, V>();

  constructor(private readonly capacity: number) {}

  get size(): number {
    return this.items.size;
  }

  /** The value kept under a key; reading it makes it the most recent one. */
  get(key: K): V | undefined {
    if (!this.items.has(key)) {
      return undefined;
    }
    const value = this.items.get(key) as V;
    this.items.delete(key);
    this.items.set(key, value);
    return value;
  }

  set(key: K, value: V): void {
    this.items.delete(key);
    this.items.set(key, value);
    while (this.items.size > this.capacity) {
      const oldest = this.items.keys().next();
      if (oldest.done) {
        break;
      }
      this.items.delete(oldest.value);
    }
  }

  clear(): void {
    this.items.clear();
  }
}
