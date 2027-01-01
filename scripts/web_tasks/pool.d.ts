/** Limits granted to one call. Concurrent calls each use their own grant. */
export interface RunTasksOptions {
  /** Maximum workers, 1 through 16. At most one starts per declared task. */
  workers: number;
  /** Reserved task slots. Must be at least the number of declared tasks. */
  queueCapacity: number;
  /**
   * One module's encoded byte length per worker. Linear memory is prohibited.
   * Excludes JavaScript, JIT code, browser stacks and engine overhead.
   */
  memoryBytes: number;
  /**
   * Total message grant in bytes, both directions, as UTF-8 JSON. Must cover
   * the worst case for the plan. This is not the structured-clone size.
   */
  transferBytes: number;
  /**
   * Aborting terminates every worker, including one inside a running task.
   * There is no built-in timeout.
   */
  signal?: AbortSignal;
}

export interface TaskMetrics {
  workers: number;
  tasksDispatched: number;
  tasksCompleted: number;
  /** Plan limit times started workers. This is not measured peak memory. */
  reservedMemoryBytes: number;
  sentBytes: number;
  receivedBytes: number;
  transferredBytes: number;
  /** Time until all workers were ready, or null if that never happened. */
  startupMs: number | null;
  totalMs: number;
  /**
   * Whether execution spans reported by workers overlapped. Spans shorter
   * than the browser's timer resolution may go unseen. Interrupted tasks
   * report no span.
   */
  overlapped: boolean;
  /** Time during which at least two reported spans were active. */
  overlapMs: number;
  maxConcurrency: number;
}

export interface TaskResult {
  value: bigint;
  metrics: TaskMetrics;
}

export type WebTaskPoolCode =
  | "web_tasks.invalid_options"
  | "web_tasks.invalid_plan"
  | "web_tasks.queue_limit"
  | "web_tasks.memory_limit"
  | "web_tasks.transfer_limit"
  | "web_tasks.unsupported"
  | "web_tasks.cancelled"
  | "web_tasks.navigated"
  | "web_tasks.startup_failed"
  | "web_tasks.worker_failed"
  | "web_tasks.protocol"
  | "web_tasks.revision_mismatch";

export class WebTaskError extends Error {
  constructor(
    code: string,
    taskIndex?: number | null,
    metrics?: TaskMetrics | null,
  );
  readonly name: "WebTaskError";
  /** A WebTaskPoolCode, or the code reported by the failing task. */
  readonly code: string;
  /** Zero-based source slot, or null if no single task is responsible. */
  readonly taskIndex: number | null;
  /** Null when the call was refused before any worker was created. */
  readonly metrics: TaskMetrics | null;
}

/**
 * Runs every task in the generated plan once and returns the joined value.
 *
 * Invalid or insufficient limits are refused before a worker is created.
 * Without Worker support the call rejects with "web_tasks.unsupported"; it
 * never falls back to running on the calling thread.
 *
 * If tasks fail, earlier declarations still run and the lowest failing source
 * slot is reported. A worker crash during a task counts as that task's
 * failure. Invalid messages, revision mismatches, cancellation and the
 * pagehide event end the call at once. All workers are told to terminate
 * before the promise settles. No partial result is returned.
 */
export function runTasks(options: RunTasksOptions): Promise<TaskResult>;
