import { readFileSync } from "node:fs";
import { installGuidanceCatalog } from "../src/framework/protocol-description.ts";
// Tests load the authoritative backend fixture; the production Web bundle does not import it.
function read(path: string) {
  return JSON.parse(readFileSync(new URL("../../" + path, import.meta.url), "utf8"));
}

export function catalog() {
  const shared = read("backend/descriptions/zh-CN.json");
  const { role_ids } = read("roles/product.json");
  for (const role_id of role_ids) {
    const entries = read("roles/" + role_id + "/descriptions/zh-CN.json");
    shared.entries.push(...entries.map((item: object) => ({ ...item, role_ids: [role_id] })));
  }
  return { ...shared, role_ids, manager_version: "test-fixture" };
}

installGuidanceCatalog(catalog());
