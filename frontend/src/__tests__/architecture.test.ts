import { describe, expect, test } from "bun:test";
import { Glob } from "bun";
import { dirname, join, relative, resolve } from "node:path";

// Layering rules. A failure here means code landed in the wrong place: see docs/ARCHITECTURE.md.
const SRC = resolve(import.meta.dir, "..");

/** "features/queue" for feature files, else the top folder ("app", "shared"). */
function area(path: string): string {
  const parts = path.split("/");
  return parts[0] === "features" ? `${parts[0]}/${parts[1]}` : parts[0];
}

async function imports(): Promise<{ file: string; target: string }[]> {
  const found: { file: string; target: string }[] = [];
  for await (const raw of new Glob("**/*.{ts,tsx}").scan(SRC)) {
    const file = raw.replaceAll("\\", "/");
    if (file.includes("__tests__/")) continue;
    const text = await Bun.file(join(SRC, file)).text();
    for (const [, spec] of text.matchAll(/(?:from|import\()\s*"((?:@\/|\.)[^"]*)"/g)) {
      const target = spec.startsWith("@/")
        ? spec.slice(2)
        : relative(SRC, resolve(SRC, dirname(file), spec)).replaceAll("\\", "/");
      found.push({ file, target });
    }
  }
  return found;
}

describe("layering", () => {
  test("shared code knows nothing about app or features", async () => {
    const broken = (await imports()).filter(
      ({ file, target }) => area(file) === "shared" && /^(app|features)\//.test(target),
    );
    expect(broken).toEqual([]);
  });

  test("a feature never imports another feature or the app shell", async () => {
    const all = await imports();
    expect(all.length).toBeGreaterThan(100);
    const broken = all.filter(
      ({ file, target }) =>
        file.startsWith("features/") &&
        /^(app|features)\//.test(target) &&
        area(file) !== area(target),
    );
    expect(broken).toEqual([]);
  });
});
