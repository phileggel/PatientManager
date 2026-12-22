import { invoke } from "@tauri-apps/api/core";

type LogLevel = "trace" | "debug" | "info" | "warn" | "error";

const REDACTED = "[redacted]";
const MAX_DEPTH = 3;

/**
 * The keys whose text may be written: an identifier, a code, a kind. Any other
 * text held by a logged object may be a person's name, an SSN or an IBAN, and
 * the backend writes every line it receives to the log file (B44).
 */
const WRITABLE_TEXT_KEY = /^(id|.*(Id|_id)|code|kind|type|status|mode|version)$/;

/**
 * The keys whose number may be written: an identifier, or a count under its own name or a
 * plural. Any other number may be an amount (DGR-033).
 */
const WRITABLE_NUMBER_KEY =
  /^(id|.*(Id|_id)|count|.*(Count|_count|_created|_reused|_skipped|_rows|_sheets|Created|Corrections|Types)|candidates|characters|entries|funds|groups|issues|matches|patients|procedures|reloadKey)$/;

/**
 * What a fault of the code may say, by the kind of its error: the parts of a message that
 * name code, never a value (DGR-033). A list of what is known, not of what is refused: each
 * browser quotes a value its own way, or not at all (`Nom is not a function`).
 */
const CODE_FAULTS: Record<string, RegExp[]> = {
  TypeError: [
    // Safari's engine (Linux) quotes the source line.
    /^(undefined|null) is not an object \(evaluating '.*'\)$/s,
    /is not a (function|constructor)\. \(In '.*', '.*' is (undefined|null)\)$/s,
    // Chromium's (Windows); what it was reading may be a value, and is left out.
    /^Cannot (read|set) properties of (undefined|null)/,
    /^Assignment to constant variable\.$/,
  ],
  ReferenceError: [
    /^Can't find variable: [\w$]+$/,
    /^[\w$]+ is not defined$/,
    /^Cannot access '[\w$]+' before initialization$/,
  ],
};

/** An error as a log may write it: its kind, and what a fault of the code names (DGR-033). */
function describeError(error: Error): string {
  const faults = CODE_FAULTS[error.name];
  const named = faults?.map((fault) => error.message.match(fault)?.[0]).find(Boolean);
  return named ? `${error.name}: ${named}` : error.name;
}

/** A logged object with every text and number it holds redacted, except under a writable key. */
function redact(value: unknown, key: string, depth: number): unknown {
  if (value === null || typeof value === "boolean") {
    return value;
  }
  if (typeof value === "number") {
    return WRITABLE_NUMBER_KEY.test(key) ? value : REDACTED;
  }
  if (typeof value === "string") {
    return WRITABLE_TEXT_KEY.test(key) ? value : REDACTED;
  }
  if (value instanceof Error) {
    return describeError(value);
  }
  if (Array.isArray(value)) {
    return `[${value.length} items]`;
  }
  if (typeof value === "object") {
    if (depth >= MAX_DEPTH) {
      return REDACTED;
    }
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, redact(v, k, depth + 1)]));
  }
  return value === undefined ? undefined : REDACTED;
}

/**
 * One line of text for a log call. A string argument is the message the
 * caller wrote; an object argument is data, written with its values redacted.
 *
 * Two things this cannot see, and that a caller must therefore never do: put a
 * value into the message itself (a second string argument, a template literal),
 * or log an object whose keys are values (a dictionary keyed by a name).
 */
function format(...args: unknown[]): string {
  return args
    .map((arg) => {
      if (arg instanceof Error) {
        return describeError(arg);
      }
      if (typeof arg === "object" && arg !== null) {
        try {
          return JSON.stringify(redact(arg, "", 0));
        } catch {
          return "[Circular or Non-Serializable Object]";
        }
      }
      return typeof arg === "number" ? REDACTED : String(arg);
    })
    .join(" ");
}

/**
 * A log call's arguments as the compiler accepts them: a text must be a literal
 * the caller wrote (a constant tag, a message), never a value computed at run
 * time, which could carry what the user typed (B44, #465). Data goes in an
 * object, whose texts `redact` hides.
 */
type LogArgs<T extends unknown[]> = {
  // `{}` fits a record keyed by `string` or by a template such as `id ${string}`,
  // never one keyed by literals only
  [K in keyof T]: T[K] extends string ? ({} extends Record<T[K], 1> ? never : T[K]) : T[K];
};

function createLogger(level: LogLevel) {
  return <const T extends unknown[]>(...args: LogArgs<T>): void => {
    const message = format(...args);
    const consoleMethod = level === "trace" ? "log" : level;
    // biome-ignore lint/suspicious/noConsole: the logger is the one place that writes to it
    console[consoleMethod](message);
    invoke("log_frontend", { level, message }).catch(() => {});
  };
}

export const logger = {
  trace: createLogger("trace"),
  debug: createLogger("debug"),
  info: createLogger("info"),
  warn: createLogger("warn"),
  error: createLogger("error"),
};
