import { readFileSync } from "node:fs";
import { installGuidanceCatalog } from "../src/framework/protocol-description.ts";
// Tests load the authoritative backend fixture; the production Web bundle does not import it.
function read(path: string) {
  return JSON.parse(readFileSync(new URL("../../" + path, import.meta.url), "utf8"));
}

export function catalog() {
  const shared = read("backend/descriptions/zh-CN.json");
  const { roles } = read("product.json");
  const role_ids: string[] = [];
  const seen = new Set<string>();
  for (const { protocol, role_id } of roles) {
    if (!seen.has(protocol)) {
      seen.add(protocol);
      const base = "protocols/" + protocol + "/";
      const { guidance } = read(base + "manifest.json");
      if (guidance) shared.entries.push(...read(base + guidance));
    }
    role_ids.push(role_id);
    const entries = read("protocols/" + protocol + "/" + role_id + "/descriptions/zh-CN.json");
    shared.entries.push(...entries.map((item: object) => ({ ...item, role_ids: [role_id] })));
  }
  return { ...shared, role_ids, manager_version: "test-fixture" };
}

installGuidanceCatalog(catalog());
