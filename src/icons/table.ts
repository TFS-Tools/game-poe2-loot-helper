/** Reader for the two column types needed from the game's data tables (.datc64). */
export class GameTable {
  readonly rows: number;
  private rowLength: number;
  private data: Buffer;
  /** Start of the text section; text offsets count from here. */
  private texts: number;

  constructor(file: Uint8Array) {
    this.data = Buffer.from(file.buffer, file.byteOffset, file.byteLength);
    this.rows = this.data.readUInt32LE(0);
    // The rows end where the marker stands at a multiple of the row count (the bytes can also occur inside a row).
    const marker = Buffer.alloc(8, 0xbb);
    let at = this.data.indexOf(marker, 4);
    while (at >= 0 && (at - 4) % this.rows) at = this.data.indexOf(marker, at + 1);
    if (at < 0) throw new Error('unknown table format');
    this.texts = at;
    this.rowLength = (at - 4) / this.rows;
  }

  private column<T>(offset: number, read: (at: number) => T): T[] {
    if (offset + 8 > this.rowLength) throw new Error('unknown table layout');
    return Array.from({ length: this.rows }, (_, i) => read(4 + i * this.rowLength + offset));
  }

  /** UTF-16 texts, ended by four zero bytes. */
  text(offset: number): string[] {
    return this.column(offset, (at) => {
      const start = this.texts + this.data.readUInt32LE(at);
      let end = start;
      while (end + 4 <= this.data.length && this.data.readUInt32LE(end) !== 0) end += 2;
      return this.data.toString('utf16le', start, end);
    });
  }

  /** Row numbers in another table; null = none. */
  ref(offset: number): (number | null)[] {
    return this.column(offset, (at) => {
      const row = this.data.readUInt32LE(at);
      return row === 0xfefefefe ? null : row;
    });
  }
}
