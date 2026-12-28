/** What the command reads. An absent option is empty. */
export interface CommandOptions {
  /** At most 16 arguments without NUL, together at most 65536 bytes. */
  readonly args?: readonly string[];
  /**
   * The whole input, which every call of `semaprax_main` reads again, or a
   * function that fills the given buffer and returns the number of bytes, 0 at the
   * end. Without a size limit. An exception of the function is a failed read.
   */
  readonly stdin?: string | Uint8Array | ((buffer: Uint8Array) => number);
}
export interface CommandInstance {
  readonly instance: {
    readonly exports: {
      /** Runs the command. A `bool` is 1n or 0n. Throws if the command fails. */
      semaprax_main(): bigint;
    };
  };
  /** What the last call wrote; empty after a failed call. */
  output(): { readonly stdout: Uint8Array; readonly stderr: Uint8Array };
}
export declare function instantiateBytes(bytes: Uint8Array | ArrayBuffer, options?: CommandOptions): Promise<CommandInstance>;
export declare function instantiate(url?: string | URL, options?: CommandOptions): Promise<CommandInstance>;
/** The status of a failed call, or null for any other error. */
export declare function semanticStatus(error: unknown): { readonly schema: string; readonly domain_id: string; readonly code: number } | null;
