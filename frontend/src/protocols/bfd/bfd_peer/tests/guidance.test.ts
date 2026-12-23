import { test } from "node:test";
import assert from "node:assert/strict";
import { installGuidanceCatalog, guideText, lazyGuidanceLabels } from "../../../../framework/protocol-description.ts";
import { bfdCaseLabels } from "../bfd-config.ts";
import { catalog } from "../../../../../tests/setup-guidance.ts";

test("already imported labels follow backend edits; malformed catalogs cannot partially replace guidance", () => {
  const data = catalog(), entry=data.entries.find((e: {role_ids:string[],choice?:{group:string,value:string}}) => e.role_ids.includes("bfd_peer")&&e.choice?.group==="case_labels"&&e.choice.value==="ALL");
  const original=bfdCaseLabels.ALL;
  try {
    entry.text="服务端修改的说明"; installGuidanceCatalog(data);
    assert.equal(bfdCaseLabels.ALL,entry.text);
    const lazy=lazyGuidanceLabels(()=>({all:guideText(entry.id)}));assert.equal(JSON.parse(JSON.stringify(lazy)).all,entry.text);
    assert.throws(()=>installGuidanceCatalog({...data,entries:[...data.entries,data.entries[0]]}));
    assert.equal(bfdCaseLabels.ALL,entry.text);
  } finally { installGuidanceCatalog(catalog()); }
  assert.equal(bfdCaseLabels.ALL,original);
});
