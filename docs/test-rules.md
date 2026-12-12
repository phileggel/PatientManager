# Test Rules

What this project adds to daneel's common rules (`rules/tests.md` of `app@daneel`, TE-n), read first. A rule marked `except` departs from the one it names. E2E tests: [e2e-rules.md](e2e-rules.md).

Nothing is run by hand before a commit: the hooks run the fast checks, the tests are CI's
(`docs/workflow.md` § The harness); `just harness` runs them locally. One test while working takes the runner's filter, which no recipe has:
`npx vitest run <path>`, or `cargo test <filter>` in `src-tauri/`.

## Frontend

Vitest and React Testing Library.

### Mocking gateway modules

Except TE-3: a test also mocks the snackbar store, with the gateway. A rendered `ui/` component is never mocked (TE-14; owner, 2026-12-05, #820); `just arch-check` A10 sees a mock of its folder, which the common check does not.

```ts
// Before the hook under test is imported (TE-14); hoisted, because a test reads it.
const mockToastShow = vi.hoisted(() => vi.fn());

vi.mock("../gateway", () => ({ fetchItems: vi.fn() }));
vi.mock("@/ui/components/snackbar", () => ({
  toastService: { show: mockToastShow },
}));

import * as gateway from "../gateway";
import { useMyHook } from "./useMyHook";
```

### Seeding the cache

The shared cache is not mocked: `beforeEach` gives it its state.

```ts
beforeEach(() => {
  vi.clearAllMocks();
  useCacheStore.setState({ funds: [fund] });
});
```

### An answer that arrives late

The late answer TE-13 asks for is a promise the test resolves itself, after the user's action:

```ts
let resolve!: (v: { status: "ok"; data: string }) => void;
vi.mocked(gateway.fetchItems).mockReturnValue(
  new Promise((r) => (resolve = r)),
);

const { result } = renderHook(() => useMyForm());
act(() => result.current.handleTypeChange("OTHER"));
expect(result.current.selectedItem).toBe("");

await act(async () => resolve({ status: "ok", data: "default-item" }));
expect(result.current.selectedItem).toBe("default-item");
```

## Backend

- **Where a file's tests sit** — except TE-8: an inline `mod tests { … }` written before that rule stays until its file is split.
- **A mock** (TE-3) is `mockall`'s: `#[cfg_attr(test, mockall::automock)]` on the repository trait.
- **A database test** runs on an in-memory `SqlitePool` of one connection, with `sqlx::migrate!("./migrations")` applied: a second connection would open an empty database.
- **A flow test** (`src-tauri/tests/`) is a separate binary and sees the public API only: its context keeps its own `Arc` of each service it reads after the action.
