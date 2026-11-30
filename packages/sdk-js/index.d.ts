export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

export interface RuntimeOptions {
  /** Path to the trusted CLI or an executable name on PATH. Defaults to timneh. */
  cli?: string;
  /** Absolute path to the CLI configuration directory. */
  configDir?: string;
}

export interface ConnectOptions extends RuntimeOptions {
  node: string;
}

export interface CreateOptions extends ConnectOptions {
  /** An explicit saved CLI session selector for a signed-in owner. */
  account: string;
  displayName?: string;
}

export interface Adapter {
  name: string;
  path: string;
  title: string;
  version: string;
  added: boolean;
  problem: string | null;
}

export interface Source {
  id: string;
  adapter: string;
  profile: string;
  status: string;
  retention_days: number | null;
}

export interface Enrollment {
  adapter: string;
  profile: string;
  settings: Record<string, Json>;
  keepDays?: number;
}

export interface EntryWrite {
  profiles: string[];
  type: string;
  category: string;
  text: string;
  data?: Json;
}

export interface EntryWriteResult {
  id: string;
  version: number;
  status: string;
}

export interface Entry extends EntryWriteResult {
  node: string;
  profiles: string[];
  type: string;
  category: string;
  text: string;
  data: Json;
  created_at: string;
  updated_at: string;
}

export interface EntryQuery {
  query?: string;
  profiles?: string[];
  types?: string[];
  categories?: string[];
  limit?: number;
  offset?: number;
}

export interface EntryPage {
  items: Entry[];
  total: number;
  limit: number;
  offset: number;
}

export class TimnehError extends Error {
  readonly operation: string;
  readonly code: string;
  readonly exitCode?: number;
}

export class TimnehNode {
  private constructor();
  static connect(options: ConnectOptions): Promise<TimnehNode>;
  static create(options: CreateOptions): Promise<TimnehNode>;
  readonly address: string;
  initCollector(name: string): Promise<{ id: string; name: string }>;
  listAdapters(): Promise<Adapter[]>;
  listSources(): Promise<Source[]>;
  enrollAdapter(input: Enrollment): Promise<Source>;
  disableSource(id: string): Promise<Source>;
  getEntry(id: string): Promise<{ entry: Entry; versions: Json[] }>;
  listEntries(query?: EntryQuery): Promise<EntryPage>;
  writeEntry(entry: EntryWrite): Promise<EntryWriteResult>;
}
