import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { installGuidanceCatalog, guideText, loadGuidance, guidanceState } from "../src/framework/protocol-description.ts";
import { catalog } from "./setup-guidance.ts";

test("every Web guidance key resolves to the authoritative backend catalog", () => {
  const data = catalog(), ids = new Set(data.entries.map((e: {id:string}) => e.id));
  for (const file of readdirSync(new URL("../src/",import.meta.url),{recursive:true,encoding:"utf8"}).filter((f) => /\.tsx?$/.test(f))) {
    const source = readFileSync(new URL("../src/"+file,import.meta.url),"utf8");
    for (const match of source.matchAll(/guideText\("([^"]+)"\)/g)) assert.ok(ids.has(match[1]),file+":"+match[1]);
  }
  for (const id of data.role_ids)
    for (const section of ["overview","configuration","connection","verification"])
      assert.ok(data.entries.some((e: {role_ids:string[],section:string}) => e.role_ids.includes(id)&&e.section===section),id+"/"+section);
});
test("manager upgrade rejects an old in-flight catalog and retries without a stale fallback", async () => {
  const previousFetch=globalThis.fetch;let finish!: (r:Response)=>void;
  try {
    globalThis.fetch=(()=>new Promise<Response>((resolve)=>{finish=resolve;})) as typeof fetch;
    const pending=loadGuidance("upgrade-1");const newer=loadGuidance("upgrade-2");
    assert.equal(guideText("nonexistent"),"说明暂不可用");
    finish(new Response(JSON.stringify({...catalog(),manager_version:"upgrade-1"}),{status:200}));
    await assert.rejects(pending);await assert.rejects(newer);
    assert.equal(guidanceState().ready,false);
    globalThis.fetch=(async()=>new Response(JSON.stringify({...catalog(),manager_version:"upgrade-2"}),{status:200})) as typeof fetch;
    await loadGuidance("upgrade-2");assert.equal(guidanceState().version,"upgrade-2");
  } finally { globalThis.fetch=previousFetch;installGuidanceCatalog(catalog()); }
});
