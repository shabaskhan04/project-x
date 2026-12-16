"use client";

import { useState, useEffect } from "react";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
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

const inputClass = "h-10 rounded-xl bg-background/60";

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
    <div className="space-y-4">
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">Local vault file</CardTitle>
          <CardDescription>
            Open a private vault file from this device. Values hide after 15
            seconds.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-4 px-5">
          <div className="space-y-2">
            <Label htmlFor="vault-file" className="text-sm text-muted-foreground">
              Local vault file
            </Label>
            <Input
              id="vault-file"
              type="file"
              disabled={busy}
              className="h-auto rounded-xl bg-background/60 py-2 file:rounded-lg file:bg-accent file:px-3 file:py-1 file:text-xs"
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
          </div>
          {items.size > 0 && (
            <form
              className="grid gap-4 sm:grid-cols-2"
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
                      new Secret(
                        openBox(key, "vault/" + label, items.get(label)!),
                      ),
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
              <div className="space-y-2">
                <Label htmlFor="vault-label">Label</Label>
                <select
                  id="vault-label"
                  name="label"
                  className="h-10 w-full rounded-xl border border-input bg-background/60 px-3 text-sm outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50"
                >
                  {[...items.keys()].map((l) => (
                    <option key={l} value={l}>
                      {l}
                    </option>
                  ))}
                </select>
              </div>
              <div className="space-y-2">
                <Label htmlFor="vault-pass">Vault passphrase</Label>
                <Input
                  id="vault-pass"
                  type="password"
                  name="pass"
                  required
                  autoComplete="off"
                  className={inputClass}
                />
              </div>
              <div className="space-y-2">
                <Label htmlFor="vault-pin">Owner PIN</Label>
                <Input
                  id="vault-pin"
                  type="password"
                  name="pin"
                  required
                  pattern="[0-9]+"
                  autoComplete="off"
                  className={inputClass}
                />
              </div>
              <div className="flex items-end">
                <Button type="submit" disabled={busy} className="rounded-full px-5">
                  Reveal
                </Button>
              </div>
            </form>
          )}
          {error && (
            <output className="block rounded-xl border border-destructive/30 bg-destructive/10 px-4 py-2 text-sm text-red-200">
              Cannot open this item
            </output>
          )}
          {value && (
            <section className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-primary/30 bg-primary/10 px-4 py-3">
              <span className="break-all font-mono text-sm">{value.read()}</span>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="rounded-full"
                onClick={() => show(undefined)}
              >
                Hide
              </Button>
            </section>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
