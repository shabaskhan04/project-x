import { useState, useEffect } from "react";
import { derive, openBox } from "./crypto";

class Secret<T> {
  #value: T;
  constructor(value: T) {
    this.#value = value;
  }
  toString() {
    return "***";
  }
  toJSON() {
    return "***";
  }
  read() {
    return this.#value;
  }
}
export default function Vault({ device }: { device: string }) {
  const [items, set] = useState<Map<string, string>>(new Map());
  const [value, show] = useState<Secret<string>>();
  const [error, fail] = useState(false);
  const [busy, wait] = useState(false);
  useEffect(() => {
    if (!value) return;
    const hide = () => show(undefined);
    const timer = setTimeout(hide, 15000);
    document.addEventListener("visibilitychange", hide);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", hide);
    };
  }, [value]);
  return (
    <>
      <p>
        Open a private vault file from this device. Values hide after 15
        seconds.
      </p>
      <label>
        Local vault file
        <input
          type="file"
          disabled={busy}
          onChange={async (e) => {
            set(new Map());
            show(undefined);
            fail(false);
            const file = e.target.files?.[0];
            if (!file) return;
            wait(true);
            try {
              if (file.size > 1000000) throw Error();
              const entries = Object.entries(JSON.parse(await file.text()));
              if (
                !entries.every(
                  ([label, box]) => label && typeof box === "string",
                )
              )
                throw Error();
              set(new Map(entries as [string, string][]));
            } catch {
              fail(true);
            } finally {
              wait(false);
            }
          }}
        />
      </label>
      {items.size > 0 && (
        <form
          onSubmit={async (e) => {
            e.preventDefault();
            const data = new FormData(e.currentTarget);
            e.currentTarget.reset();
            show(undefined);
            fail(false);
            wait(true);
            const label = String(data.get("label"));
            try {
              const key = await derive(
                JSON.stringify([data.get("pass"), data.get("pin")]),
                "vault/" + device + "/" + label,
              );
              try {
                show(
                  new Secret(openBox(key, "vault/" + label, items.get(label)!)),
                );
              } finally {
                key.fill(0);
              }
            } catch {
              fail(true);
            } finally {
              wait(false);
            }
          }}
        >
          <label>
            Label
            <select name="label">
              {[...items.keys()].map((l) => (
                <option key={l} value={l}>
                  {l}
                </option>
              ))}
            </select>
          </label>
          <label>
            Vault passphrase
            <input type="password" name="pass" required autoComplete="off" />
          </label>
          <label>
            Owner PIN
            <input
              type="password"
              name="pin"
              required
              pattern="[0-9]+"
              autoComplete="off"
            />
          </label>
          <button disabled={busy}>Reveal</button>
        </form>
      )}
      {error && <output>Cannot open this item</output>}
      {value && (
        <section>
          {value.read()} <button onClick={() => show(undefined)}>Hide</button>
        </section>
      )}
    </>
  );
}
