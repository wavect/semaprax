/** What the command reads. An absent option is empty. */
export interface CommandOptions {
  /** At most 16 arguments without NUL, together at most 65536 bytes. */
  readonly args?: readonly string[];
  /** The contents of each file that `file_read_text` finds, by its path. */
  readonly files?: Readonly<Record<string, string | Uint8Array>>;
}
export interface CommandInstance {
  readonly instance: {
    readonly exports: {
      /** Runs the command. Throws if the command fails. */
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
