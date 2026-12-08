// Undo/redo over snapshots of the editor's sequence (unit-tested).
export class History {
  private stack: string[] = [];
  private at = -1;
  private limit: number;
  constructor(limit = 100) { this.limit = limit; }

  /** Record a state. Identical consecutive states are ignored; recording
   * after an undo drops the redo branch. */
  push(state: string): void {
    if (this.stack[this.at] === state) return;
    this.stack = this.stack.slice(0, this.at + 1);
    this.stack.push(state);
    if (this.stack.length > this.limit) this.stack.shift();
    this.at = this.stack.length - 1;
  }
  get canUndo(): boolean { return this.at > 0; }
  get canRedo(): boolean { return this.at < this.stack.length - 1; }
  undo(): string | null { return this.canUndo ? this.stack[--this.at] : null; }
  redo(): string | null { return this.canRedo ? this.stack[++this.at] : null; }
  /** Start over from `state` (after loading). */
  reset(state: string): void { this.stack = [state]; this.at = 0; }
}
